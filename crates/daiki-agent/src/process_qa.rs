//! Compile-gated local process QA only. Not reachable through service or relay.
use std::{fs::{self,File},io::{self,Read,Write},path::PathBuf,process::{Child,Command,ExitStatus,Stdio},sync::{Arc,Mutex},thread,time::{Duration,Instant}};
const OUTPUT_CAP:usize=16*1024*1024;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Lane{Normal,Recovery}
#[derive(Default)]
struct Counts{normal:usize,recovery:usize}
#[derive(Clone)]
struct Pool{counts:Arc<Mutex<Counts>>}
struct Permit{pool:Pool,lane:Lane}
impl Drop for Permit{
    fn drop(&mut self){let mut c=self.pool.counts.lock().unwrap();match self.lane{Lane::Normal=>c.normal-=1,Lane::Recovery=>c.recovery-=1}}
}
impl Pool{
    fn new()->Self{Self{counts:Arc::new(Mutex::new(Counts::default()))}}
    fn counts(&self)->(usize,usize){let c=self.counts.lock().unwrap();(c.normal,c.recovery)}
    fn reserve(&self,lane:Lane)->Result<Permit,&'static str>{
        let mut c=self.counts.lock().unwrap();
        let (n,cap)=match lane{Lane::Normal=>(&mut c.normal,4),Lane::Recovery=>(&mut c.recovery,2)};
        if *n>=cap{return Err("capacity_busy")}
        *n+=1;Ok(Permit{pool:self.clone(),lane})
    }
    // Only fixed synthetic QA commands. The MCP operation gate remains closed.
    fn start(&self,lane:Lane,mut command:Command)->Result<Job,String>{
        let permit=self.reserve(lane).map_err(str::to_owned)?;
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        let dir=std::env::temp_dir().join(format!("daiki-rust-spool-{}-{}",std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        fs::create_dir(&dir).map_err(|e|e.to_string())?;
        let spool=Spool(dir);
        let stdout_file=File::create(spool.0.join("stdout")).map_err(|e|e.to_string())?;
        let stderr_file=File::create(spool.0.join("stderr")).map_err(|e|e.to_string())?;
        let mut child=command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e|e.to_string())?;
        let out=child.stdout.take().unwrap();let err=child.stderr.take().unwrap();
        let stdout=thread::spawn(move||drain(out,stdout_file,OUTPUT_CAP));
        let stderr=thread::spawn(move||drain(err,stderr_file,OUTPUT_CAP));
        let state=Arc::new(Mutex::new(State{child:Some(child),exit:None}));
        let watcher=state.clone();
        let tracker=thread::spawn(move||{
            let _permit=permit;
            loop{
                let mut state=watcher.lock().unwrap();
                let result=state.child.as_mut().unwrap().try_wait();
                match result{
                    Ok(Some(exit))=>{state.exit=Some(exit);state.child.take();break},
                    Ok(None)=>{},
                    Err(_)=>{}, // retain capacity until a definitive exit is observed
                }
                drop(state);thread::sleep(Duration::from_millis(10));
            }
        });
        Ok(Job{state,tracker:Some(tracker),stdout:Some(stdout),stderr:Some(stderr),spool})
    }
}
struct Spool(PathBuf);
impl Drop for Spool{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
struct State{child:Option<Child>,exit:Option<ExitStatus>}
struct Job{state:Arc<Mutex<State>>,tracker:Option<thread::JoinHandle<()>>,stdout:Option<thread::JoinHandle<io::Result<Capture>>>,stderr:Option<thread::JoinHandle<io::Result<Capture>>>,spool:Spool}
struct Capture{stored:usize,total:u64,write_failed:bool}
fn drain(mut reader:impl Read,mut writer:impl Write,cap:usize)->io::Result<Capture>{
    let mut stored=0usize;let mut total=0u64;let mut failed=false;let mut buf=[0u8;8192];
    loop{let n=match reader.read(&mut buf){Ok(0)=>break,Ok(n)=>n,Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,Err(e)=>return Err(e)};
        total=total.saturating_add(n as u64);
        let keep=n.min(cap.saturating_sub(stored));
        if !failed&&keep!=0{match writer.write_all(&buf[..keep]){Ok(())=>stored+=keep,Err(_)=>failed=true}}
    }
    Ok(Capture{stored,total,write_failed:failed})
}
impl Job{
    fn terminate_owned(&self)->io::Result<()>{
        let mut state=self.state.lock().unwrap();
        if let Some(child)=state.child.as_mut(){match child.try_wait()?{Some(_)=>Ok(()),None=>child.kill()}}else{Ok(())}
    }
    fn wait(&mut self,timeout:Duration)->Result<ExitStatus,String>{
        let deadline=Instant::now()+timeout;
        loop{
            let exit=self.state.lock().unwrap().exit;
            if let Some(exit)=exit{if let Some(t)=self.tracker.take(){t.join().map_err(|_|"tracker panic")?;}return Ok(exit)}
            if Instant::now()>=deadline{return Err("wait_timeout".into())}
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn output(&mut self)->Result<(Capture,Capture),String>{
        let a=self.stdout.take().ok_or("output_already_collected")?.join().map_err(|_|"stdout_thread")?.map_err(|_|"stdout_read")?;
        let b=self.stderr.take().ok_or("output_already_collected")?.join().map_err(|_|"stderr_thread")?.map_err(|_|"stderr_read")?;
        Ok((a,b))
    }
}
impl Drop for Job{
    fn drop(&mut self){
        if self.tracker.is_some(){
            let _=self.terminate_owned();
            if let Some(tracker)=self.tracker.take(){let _=tracker.join();}
        }
        // Dropping a join handle does not block waiting for inherited pipe handles.
    }
}

use daiki_agent::{parse_invoke,reply,MAX_INBOUND_BYTES};
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::Value;
use std::{collections::BTreeMap,io::{BufRead,Seek,SeekFrom},path::Path};

struct Session{pool:Pool,jobs:BTreeMap<String,Job>,next:u64,system:PathBuf}
impl Session{
    fn new()->Result<Self,String>{
        let system=PathBuf::from(std::env::var_os("SystemRoot").ok_or("system_root_missing")?).join("System32");
        if !system.is_absolute(){return Err("system_root_invalid".into())}
        Ok(Self{pool:Pool::new(),jobs:BTreeMap::new(),next:0,system})
    }
    fn run(&mut self,op:&str,args:&Value)->Result<String,String>{
        match op{
            "qa_counts"=>{let(n,r)=self.pool.counts();Ok(format!("normal={n};recovery={r}"))},
            "qa_start"=>{
                if args.as_object().map(|v|v.len())!=Some(1){return Err("qa_fixture_only".into())}
                if self.jobs.len()>=128{return Err("qa_session_job_limit".into())}
                let fixture=args.get("fixture").and_then(Value::as_str).ok_or("qa_fixture_only")?;
                // No supplied command line, executable, PID, path, lane or script.
                let (lane,mut cmd)=match fixture{
                    "short"|"recovery_short"=>{
                        let mut c=Command::new(self.system.join("cmd.exe"));c.args(["/d","/c","exit /b 0"]);
                        (if fixture=="short"{Lane::Normal}else{Lane::Recovery},c)
                    },
                    "sleep"|"recovery_sleep"|"large_output"=>{
                        let mut c=Command::new(self.system.join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
                        let script=if fixture=="large_output"{"[Console]::Out.Write(('X'*17825792)); [Console]::Error.Write('done')"}else{"Start-Sleep -Seconds 30"};
                        c.args(["-NoProfile","-NonInteractive","-Command",script]);
                        (if fixture=="recovery_sleep"{Lane::Recovery}else{Lane::Normal},c)
                    },
                    _=>return Err("qa_fixture_only".into())
                };
                cmd.current_dir(&self.system);
                let j=self.pool.start(lane,cmd)?;
                self.next+=1;let id=format!("{:032x}",self.next);
                self.jobs.insert(id.clone(),j);
                Ok(format!("job_id={id};status=running"))
            },
            "qa_status"|"qa_terminate"|"qa_wait"|"qa_output"=>{
                let id=args.get("job_id").and_then(Value::as_str).ok_or("invalid_job_id")?;
                let job=self.jobs.get_mut(id).ok_or("job_not_found")?;
                match op{
                    "qa_terminate"=>{job.terminate_owned().map_err(|e|e.to_string())?;Ok("termination_requested".into())},
                    "qa_status"=>{let state=job.state.lock().unwrap();Ok(match state.exit{Some(e)=>format!("finished;exit_code={}",e.code().unwrap_or(-1)),None=>"running".into()})},
                    "qa_wait"=>{let e=job.wait(Duration::from_secs(65))?;Ok(format!("finished;exit_code={}",e.code().unwrap_or(-1)))},
                    _=>{
                        let state=job.state.lock().unwrap();if state.exit.is_none(){return Err("job_still_running".into())}drop(state);
                        let stream=match args.get("stream").and_then(Value::as_str).unwrap_or("stdout"){
                            "stdout"=>"stdout","stderr"=>"stderr",_=>return Err("invalid_stream".into())};
                        let offset=args.get("offset").and_then(Value::as_u64).unwrap_or(0);
                        let limit=args.get("length").and_then(Value::as_u64).unwrap_or(1000).clamp(1,60000);
                        // The fixtures never leave descendants holding the output pipes.
                        if job.stdout.is_some(){let(a,b)=job.output()?;if a.write_failed||b.write_failed{return Err("spool_write_failed".into())}
                            if a.total<a.stored as u64||b.total<b.stored as u64{return Err("spool_accounting_failed".into())}}
                        let mut f=File::open(job.spool.0.join(stream)).map_err(|_|"spool_open_failed")?;
                        let size=f.metadata().map_err(|_|"spool_stat_failed")?.len();
                        if offset>size{return Err("invalid_offset".into())}
                        f.seek(SeekFrom::Start(offset)).map_err(|_|"spool_seek_failed")?;
                        let mut bytes=Vec::new();f.take(limit).read_to_end(&mut bytes).map_err(|_|"spool_read_failed")?;
                        Ok(format!("bytes={size};next_offset={};content:\n{}",offset+bytes.len() as u64,String::from_utf8_lossy(&bytes)))
                    }
                }
            },
            _=>Err("unknown_or_disabled_operation".into())
        }
    }
}
pub(crate) fn session(config:&AgentConfig,guard:&AllowedRoots)->Result<(),String>{
    // Local test config only. No live identity, tokens or production config.
    if config.device_id!="rust-640-local-qa"||config.server!="https://example.test"||
        config.file_access_mode!="workdir_only"||!config.allowed_executables.is_empty()||guard.roots().len()!=1{
        return Err("synthetic_config_required".into())
    }
    let root=guard.check_existing(&config.job_root)?;
    if !root.starts_with(std::fs::canonicalize(std::env::temp_dir()).map_err(|_|"temp_root")?){
        return Err("synthetic_temp_root_required".into())
    }
    let mut session=Session::new()?;
    let stdin=io::stdin();let mut input=stdin.lock();let stdout=io::stdout();let mut output=stdout.lock();
    for _ in 0..1024{
        let mut line=Vec::new();
        let n=(&mut input).take((MAX_INBOUND_BYTES+1) as u64).read_until(b'\n',&mut line).map_err(|_|"stdin_read_failed")?;
        if n==0{return Ok(())}
        if n>MAX_INBOUND_BYTES||line.last()!=Some(&b'\n'){return Err("qa_frame_limit".into())}
        let inv=parse_invoke(&line).map_err(str::to_owned)?.ok_or("not_invoke")?;
        let result=session.run(&inv.operation,&inv.arguments);
        let bytes=match result{Ok(s)=>reply(&inv.request_id,Some(&s),None),Err(e)=>reply(&inv.request_id,None,Some(&e))}.map_err(str::to_owned)?;
        output.write_all(&bytes).and_then(|_|output.write_all(b"\n")).and_then(|_|output.flush()).map_err(|_|"stdout_failed")?;
    }
    Err("qa_request_limit".into())
}
