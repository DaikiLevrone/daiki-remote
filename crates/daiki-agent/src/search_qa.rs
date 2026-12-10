//! Bounded search QA for the synthetic native session.
use daiki_contract::{AgentConfig,AllowedRoots};
use regex::{Regex,RegexBuilder};
use serde_json::Value;
use std::{collections::{BTreeMap,VecDeque},fs::{self,File,OpenOptions},io::{BufRead,BufReader,Read,Write},path::{Path,PathBuf},time::{Duration,Instant},os::windows::fs::MetadataExt};
const MAX_ENTRIES:usize=30000;
const MAX_FILE:u64=2*1024*1024;
const MAX_RESULT:usize=2*1024*1024;
const MAX_SESSIONS:usize=16;
pub(crate) struct Searches{root:PathBuf,owned:BTreeMap<String,PathBuf>}
fn human(p:&Path)->String{let s=p.to_string_lossy();s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()}
fn below(p:&Path,r:&Path)->bool{let a=human(p).to_lowercase();let b=human(r).to_lowercase();a==b||a.strip_prefix(&b).is_some_and(|x|x.starts_with('\\'))}
fn id(a:&Value)->Result<&str,String>{a.get("sessionId").or_else(||a.get("session_id")).and_then(Value::as_str).filter(|s|s.len()==32&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))).ok_or("invalid_search_id".into())}
fn number(a:&Value,k:&str,d:u64,min:u64,max:u64)->Result<u64,String>{a.get(k).map(|v|v.as_u64().filter(|n|(min..=max).contains(n)).ok_or_else(||format!("invalid_{k}"))).transpose().map(|v|v.unwrap_or(d))}
fn flag(a:&Value,k:&str,d:bool)->Result<bool,String>{a.get(k).map(|v|v.as_bool().ok_or_else(||format!("invalid_{k}"))).transpose().map(|v|v.unwrap_or(d))}
fn regex(p:&str,ignore:bool)->Result<Regex,String>{RegexBuilder::new(p).case_insensitive(ignore).size_limit(1024*1024).dfa_size_limit(1024*1024).build().map_err(|_|"invalid_search_regex".into())}
fn glob(p:&str,ignore:bool)->Result<Regex,String>{let mut s=String::from("^");for c in p.chars(){match c{'*'=>s.push_str(".*"),'?'=>s.push('.'),_=>s.push_str(&regex::escape(&c.to_string()))}}s.push('$');regex(&s,ignore)}
fn clip(s:&str,n:usize)->String{s.chars().take(n).collect::<String>().replace(['\r','\n']," ")}
fn add(output:&mut Vec<String>,bytes:&mut usize,line:String)->bool{
 if line.len()>60000||bytes.saturating_add(line.len()+1)>MAX_RESULT{return false;}
 *bytes+=line.len()+1;output.push(line);true
}
impl Searches{
 pub(crate) fn new(cfg:&AgentConfig,g:&AllowedRoots)->Result<Self,String>{let root=g.check_configured_job_root(&cfg.job_root)?;if !root.is_dir(){return Err("invalid_job_root".into());}Ok(Self{root,owned:BTreeMap::new()})}
 pub(crate) fn run(&mut self,g:&AllowedRoots,op:&str,a:&Value)->Result<String,String>{
  match op{
   "start_search"=>self.start(g,a),
   "list_searches"=>Ok(self.owned.keys().map(|s|format!("search_{s}")).collect::<Vec<_>>().join("\n")),
   "get_more_search_results"=>{
    let id=id(a)?;let Some(p)=self.owned.get(id)else{return Ok("session_not_found".into())};
    g.check_configured_job_root(&self.root)?;let p=p.clone();let file=File::open(p).map_err(|_|"search_open_failed")?;
    if file.metadata().map_err(|_|"search_metadata_failed")?.len()>MAX_RESULT as u64{return Err("search_size_limit".into());}
    let offset=a.get("offset").and_then(Value::as_i64).unwrap_or(0).clamp(0,100000) as usize;
    let len=number(a,"length",100,1,500)? as usize;
    let mut result=String::new();
    for line in BufReader::new(file.take(MAX_RESULT as u64+1)).lines().skip(offset).take(len){
     let line=line.map_err(|_|"search_read_failed")?;
     if result.len()+line.len()+1>60000{return Err("search_page_too_large".into());}
     if !result.is_empty(){result.push('\n');}result.push_str(&line);
    }
    Ok(result)
   },
   "stop_search"=>{
    let id=id(a)?;if let Some(p)=self.owned.get(id){
     g.check_configured_job_root(&self.root)?;let p=p.clone();fs::remove_file(p).map_err(|_|"search_remove_failed")?;
     self.owned.remove(id);
    }
    Ok("search_stopped".into())
   },
   _=>Err("unknown_or_disabled_operation".into())
  }
 }
 fn start(&mut self,g:&AllowedRoots,a:&Value)->Result<String,String>{
  if self.owned.len()>=MAX_SESSIONS{return Err("search_session_limit".into());}
  let input=a.get("path").and_then(Value::as_str).ok_or("missing_path")?;
  let root=g.check_existing(Path::new(input))?;
  if !root.is_dir()||below(&root,&self.root){return Err("invalid_search_root".into());}
  g.check_configured_job_root(&self.root)?;
  let pattern=a.get("pattern").and_then(Value::as_str).filter(|s|!s.is_empty()&&s.len()<=200).ok_or("invalid_search_pattern")?;
  let ty=a.get("searchType").and_then(Value::as_str).unwrap_or("files");
  if !matches!(ty,"files"|"content"){return Err("invalid_searchType".into());}
  let ignore=flag(a,"ignoreCase",true)?;let hidden=flag(a,"includeHidden",false)?;let literal=flag(a,"literalSearch",true)?;
  let early=flag(a,"earlyTermination",false)?;
  let fpat=a.get("filePattern").and_then(Value::as_str).unwrap_or("*");
  if fpat.len()>160{return Err("invalid_filePattern".into());}
  let matcher=regex(&if literal{regex::escape(pattern)}else{pattern.to_owned()},ignore)?;
  let filter=glob(fpat,ignore)?;
  let timeout=Duration::from_millis(number(a,"timeout_ms",8000,1000,12000)?);
  let context=number(a,"contextLines",5,0,5)? as usize;
  let configured=g.setting("searchMaxResults")?.map(|v|v.trim().parse::<u64>().map(|n|n.clamp(10,500)).map_err(|_|"invalid_searchMaxResults")).transpose()?.unwrap_or(500);
  let max=if early{1}else{number(a,"maxResults",100,1,500)?.min(configured)} as usize;
  let started=Instant::now();
  let mut scanned=0;let mut found=0;let mut output=Vec::new();let mut bytes=0;
  let mut pending=VecDeque::from([root]);
  'scan:while let Some(dir)=pending.pop_front(){
   if started.elapsed()>=timeout||scanned>=MAX_ENTRIES||found>=max{break;}
   if g.check_existing(&dir).is_err(){continue;}
   let Ok(entries)=fs::read_dir(dir)else{continue};
   for entry in entries{
    if started.elapsed()>=timeout||scanned>=MAX_ENTRIES||found>=max{break 'scan;}
    scanned+=1;let Ok(entry)=entry else{continue};let p=entry.path();
    let Ok(meta)=fs::symlink_metadata(&p)else{continue};
    if meta.file_attributes()&0x400!=0||(!hidden&&meta.file_attributes()&2!=0){continue;}
    let Ok(p)=g.check_existing(&p)else{continue};
    if below(&p,&self.root){continue;}
    if meta.is_dir(){if pending.len()<MAX_ENTRIES{pending.push_back(p);}continue;}
    if !meta.is_file(){continue;}
    let Some(name)=p.file_name().and_then(|x|x.to_str())else{continue};
    if !filter.is_match(name){continue;}
    let path=human(&p);
    if ty=="files"{
     if matcher.is_match(name){if !add(&mut output,&mut bytes,path){break 'scan;}found+=1;}
     continue;
    }
    if meta.len()>MAX_FILE{continue;}
    let Ok(file)=File::open(&p)else{continue};
    let mut b=Vec::new();if file.take(MAX_FILE+1).read_to_end(&mut b).is_err()||b.len() as u64>MAX_FILE||b.contains(&0){continue;}
    let Ok(text)=std::str::from_utf8(&b)else{continue};
    let lines=text.trim_start_matches('\u{feff}').lines().take(20000).collect::<Vec<_>>();
    for (i,line) in lines.iter().enumerate(){
     if started.elapsed()>=timeout||found>=max{break 'scan;}
     if !matcher.is_match(line){continue;}
     for j in i.saturating_sub(context)..=(i+context).min(lines.len()-1){
      let section=if i==j{format!("{path}:{}: {}",j+1,clip(lines[j],180))}
                  else{format!("{path}:{}: [context] {}",j+1,clip(lines[j],140))};
      if !add(&mut output,&mut bytes,section){break 'scan;}
     }
     found+=1;
    }
   }
  }
  let id=super::native_jobs::new_id();let p=self.root.join(format!("search_{id}.txt"));
  let mut file=OpenOptions::new().create_new(true).write(true).open(&p).map_err(|_|"search_create_failed")?;
  let result=(||->Result<(),String>{for line in &output{writeln!(file,"{line}").map_err(|_|"search_write_failed")?;}file.sync_all().map_err(|_|"search_sync_failed".into())})();
  drop(file);if let Err(e)=result{let _=fs::remove_file(&p);return Err(e);}
  self.owned.insert(id.clone(),p);
  Ok(format!("session_id={id}; results={found}; scanned={scanned}; elapsed_ms={}\n{}",started.elapsed().as_millis(),output.iter().take(30).cloned().collect::<Vec<_>>().join("\n")))
 }
}
