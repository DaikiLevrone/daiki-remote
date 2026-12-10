//! Standalone native agent candidate. Explicit QA or one-shot live modes only.
//! NOT the installed Windows service. Never replaces the production .NET agent.
mod dpapi;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod screen;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod native_jobs;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod desktop_action;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod personal_http;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod personal_central;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod native_chrome;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod personal_setup;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod mutation_qa;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod search_qa;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod office_qa;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod control_qa;
#[cfg(all(windows,feature="native-jobs-qa"))]
mod inventory_qa;
#[cfg(all(windows,feature="native-jobs-qa",feature="isolated-pdf"))]
mod pdf_mutation_qa;
#[cfg(all(windows,feature="isolated-pdf"))]
mod pdf_supervisor;
#[cfg(all(windows,feature="local-process-qa"))]
mod process_qa;
#[cfg(windows)]
mod service;
use daiki_agent::{agent_endpoint, parse_invoke, reconnect_delay_ms, reply, MAX_INBOUND_BYTES};
use daiki_agent::operations;
use daiki_contract::{AgentConfig, AllowedRoots};
use std::{env, io::{self, Read, Write}, path::Path, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
static CLI_STOP:AtomicBool=AtomicBool::new(false);
use tungstenite::{client::{connect_with_config, IntoClientRequest}, http::HeaderValue,
    stream::MaybeTlsStream, Error as WsError, Message, protocol::WebSocketConfig};

fn handle(input:&[u8], config:&AgentConfig, guard:&AllowedRoots)->Result<Option<Vec<u8>>,String>{
    let Some(invocation)=parse_invoke(input).map_err(str::to_string)? else{return Ok(None)};
    let result=dispatch_operation(config,guard,&invocation.operation,&invocation.arguments);
    let (value,error)=match &result {
        Ok(value)=>(Some(value.as_str()),None),
        Err(error)=>(None,Some(error.as_str())),
    };
    reply(&invocation.request_id,value,error).map(Some).map_err(str::to_string)
}

fn dispatch_operation(config:&AgentConfig,guard:&AllowedRoots,operation:&str,args:&serde_json::Value)->Result<String,String>{
    #[cfg(all(windows,feature="isolated-pdf"))]
    let result=if operation=="read_file" &&
        args.get("path").and_then(serde_json::Value::as_str)
            .and_then(|p|Path::new(p).extension()).and_then(|p|p.to_str())
            .is_some_and(|p|p.eq_ignore_ascii_case("pdf")){
        pdf_supervisor::read_authorized(guard,args)
    }else{operations::dispatch(guard,config,operation,args)};
    #[cfg(not(all(windows,feature="isolated-pdf")))]
    let result=operations::dispatch(guard,config,operation,args);
    result
}

fn config_guard(path:&str)->Result<(AgentConfig,AllowedRoots),String>{
    let config=AgentConfig::load(Path::new(path))?;
    agent_endpoint(&config.server,&config.device_id).map_err(str::to_string)?;
    let guard=AllowedRoots::from_config(&config)?;
    // from_config already verifies the internal job root against explicit roots.
    Ok((config,guard))
}
#[cfg(all(windows,feature="native-jobs-qa"))]
fn native_config_guard(path:&str)->Result<(AgentConfig,AllowedRoots),String>{
    let config=AgentConfig::load(Path::new(path))?;
    agent_endpoint(&config.server,&config.device_id).map_err(str::to_string)?;
    let guard=AllowedRoots::from_config_native_preview(&config)?;
    guard.check_configured_job_root(&config.job_root)?;
    Ok((config,guard))
}


fn qa_once(config:&AgentConfig,guard:&AllowedRoots)->Result<(),String>{
    // Bounded to exactly one JSON envelope. Never accepts unbounded stdin.
    let mut input=Vec::new();
    io::stdin().lock().take((MAX_INBOUND_BYTES+1) as u64)
        .read_to_end(&mut input).map_err(|_|"stdin_read_failed")?;
    let payload=handle(&input,config,guard)?;
    let bytes=payload.ok_or("not_invoke")?;
    io::stdout().write_all(&bytes).map_err(|_|"stdout_failed")?;
    io::stdout().write_all(b"\n").map_err(|_|"stdout_failed")?;
    Ok(())
}

fn connect_once(config:&AgentConfig,guard:&AllowedRoots,stop:&AtomicBool)->Result<(),String>{
    connect_with_dispatch(config,guard,stop,|input|handle(input,config,guard))
}
fn connect_with_dispatch(config:&AgentConfig,guard:&AllowedRoots,stop:&AtomicBool,
    dispatch:impl FnMut(&[u8])->Result<Option<Vec<u8>>,String>)->Result<(),String>{
    if stop.load(Ordering::Acquire) { return Ok(()); }
    // Mirror the .NET environment override and protected Windows DPAPI
    // fallback. Neither mode writes a token to disk or logs its contents.
    let token=match env::var("DAIKI_AGENT_TOKEN"){
        Ok(token)=>token,
        Err(_)=>dpapi::read_token().map_err(str::to_string)?,
    };
    if token.len()<32||token.len()>256||!token.bytes().all(|b|b.is_ascii_alphanumeric()) {
        return Err("token_format_rejected".into());
    }
    let uri=agent_endpoint(&config.server,&config.device_id).map_err(str::to_string)?;
    let mut request=uri.as_str().into_client_request().map_err(|_|"websocket_request_invalid")?;
    let header=HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_|"authorization_header_invalid")?;
    request.headers_mut().insert("Authorization",header);
    // tungstenite enforces limits on assembled fragmented messages too.
    let mut ws_config=WebSocketConfig::default();
    ws_config.max_message_size=Some(MAX_INBOUND_BYTES);
    ws_config.max_frame_size=Some(65_536);
    let (mut ws,_response)=connect_with_config(request,Some(ws_config),0)
        .map_err(|error|match error {
            WsError::Http(response) if matches!(response.status().as_u16(),401|403)=>
                "wss_auth_rejected",
            WsError::Http(response) if response.status().as_u16()==429=>
                "wss_rate_limited",
            _=>"wss_connect_failed",
        })?;
    let timeout=Some(Duration::from_millis(1500));
    match ws.get_mut() {
        MaybeTlsStream::NativeTls(tls)=>tls.get_mut().set_read_timeout(timeout)
            .map_err(|_|"tls_timeout_failed")?,
        _=>return Err("tls_required".into()),
    }
    serve_ws(&mut ws,stop,dispatch)
}

fn serve_ws(ws:&mut tungstenite::WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    stop:&AtomicBool,mut dispatch:impl FnMut(&[u8])->Result<Option<Vec<u8>>,String>)->Result<(),String>{
    // Candidate transport has a bounded lifetime even if the relay stays idle.
    // This is independent of ScreenHost's visible 30-minute consent window.
    let started=Instant::now();
    loop {
        if stop.load(Ordering::Acquire) || session_expired(started.elapsed()) { break; }
        let frame=match ws.read() {
            Ok(frame)=>frame,
            Err(WsError::Io(err)) if matches!(err.kind(),io::ErrorKind::WouldBlock|
                io::ErrorKind::TimedOut)=>continue,
            Err(WsError::ConnectionClosed|WsError::AlreadyClosed)=>break,
            Err(_)=>return Err("websocket_receive_failed".into()),
        };
        // A frame may arrive after the deadline while read() was blocked.
        // Recheck before dispatch to avoid executing a late invocation.
        if stop.load(Ordering::Acquire) || session_expired(started.elapsed()) { break; }
        match frame {
            Message::Text(text)=>{
                if let Some(answer)=dispatch(text.as_str().as_bytes())? {
                    let answer=String::from_utf8(answer).map_err(|_|"response_encoding_failed")?;
                    // Do not transmit an answer once the bounded session expires.
                    if stop.load(Ordering::Acquire) || session_expired(started.elapsed()) { break; }
                    let shutdown_ack=daiki_agent::parse_invoke(text.as_bytes()).ok().flatten().is_some_and(|inv|inv.operation=="shutdown")
                        && serde_json::from_str::<serde_json::Value>(&answer).ok().is_some_and(|r|r.get("result").and_then(|v|v.as_str())==Some("disconnect_requested")&&r.get("error").is_some_and(|v|v.is_null()));
                    ws.send(Message::Text(answer.into()))
                        .map_err(|_|"websocket_send_failed")?;
                    if shutdown_ack {
                        // Stop only this agent after its confirmation reply reached the TLS socket.
                        stop.store(true,Ordering::Release);
                        break;
                    }
                }
            }
            Message::Close(_)=>break,
            Message::Ping(_)|Message::Pong(_)|Message::Binary(_)|Message::Frame(_)=>{},
        }
    }
    Ok(())
}

const MAX_AGENT_SESSION:Duration=Duration::from_secs(30*60);
fn session_expired(elapsed:Duration)->bool { elapsed>=MAX_AGENT_SESSION }

// Explicit QA-only connection retries. Normal close exits, while unauthorized,
// rate-limited and configuration errors fail closed without repeated attempts.
fn retryable_transport_error(error:&str)->bool {
    matches!(error,"wss_connect_failed"|"websocket_receive_failed"|"websocket_send_failed")
}

fn connect_retry(config:&AgentConfig,guard:&AllowedRoots,stop:&AtomicBool)->Result<(),String>{
    const MAX_ATTEMPTS:u32=3;
    for attempt in 1..=MAX_ATTEMPTS {
        if stop.load(Ordering::Acquire) {return Ok(());}
        match connect_once(config,guard,stop) {
            Ok(())=>return Ok(()),
            Err(error) if retryable_transport_error(&error) && attempt<MAX_ATTEMPTS=>{
                wait_or_stop(Duration::from_millis(reconnect_delay_ms(attempt)),stop);
            },
            Err(error)=>return Err(error),
        }
    }
    unreachable!("bounded reconnect loop always returns")
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    #[test]
    fn transport_session_expires_at_30_minutes(){
        assert!(!session_expired(Duration::from_secs(1799)));
        assert!(session_expired(Duration::from_secs(1800)));
        assert!(session_expired(Duration::from_secs(1801)));
        assert!(!session_expired(MAX_AGENT_SESSION - Duration::from_nanos(1)));
        assert!(session_expired(MAX_AGENT_SESSION));
    }
    #[test]
    fn reconnect_only_on_transient_transport_failures(){
        for transient in ["wss_connect_failed","websocket_receive_failed","websocket_send_failed"]{
            assert!(retryable_transport_error(transient));
        }
        for permanent in ["wss_auth_rejected","wss_rate_limited","token_format_rejected","tls_required","invalid_server"]{
            assert!(!retryable_transport_error(permanent));
        }
    }
    #[test]
    fn reconnect_waits_are_bounded_and_no_more_than_three_attempts(){
        let delays=(1..3).map(reconnect_delay_ms).collect::<Vec<_>>();
        assert_eq!(delays,vec![1000,2000]);
        assert_eq!(delays.into_iter().sum::<u64>(),3000);
    }
}

fn wait_or_stop(delay:Duration,stop:&AtomicBool){
    let started=Instant::now();
    while !stop.load(Ordering::Acquire) {
        let remaining=delay.saturating_sub(started.elapsed());
        if remaining.is_zero(){break;}
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
}

#[cfg(windows)]
fn service_worker(config_path:&str,stop:&AtomicBool)->Result<(),String>{
    #[cfg(feature="native-jobs-qa")]
    let (config,guard)=native_config_guard(config_path)?;
    #[cfg(not(feature="native-jobs-qa"))]
    let (config,guard)=config_guard(config_path)?;
    #[cfg(feature="native-jobs-qa")]
    let mut manager=native_jobs::manager_for_service(&config,&guard)?;
    let mut failures=0u32;
    while !stop.load(Ordering::Acquire){
        #[cfg(feature="native-jobs-qa")]
        let next=connect_with_dispatch(&config,&guard,stop,
            |input|native_jobs::handle_production(&mut manager,&config,&guard,input));
        #[cfg(not(feature="native-jobs-qa"))]
        let next=connect_once(&config,&guard,stop);
        match next{
            Ok(())=>{
                failures=0;
                // A clean relay close is not an authorization to busy-loop.
                wait_or_stop(Duration::from_secs(1),stop);
            }
            Err(error) if retryable_transport_error(&error)=>{
                failures=failures.saturating_add(1);
                wait_or_stop(Duration::from_millis(reconnect_delay_ms(failures)),stop);
            }
            Err(error)=>return Err(error),
        }
    }
    Ok(())
}

#[cfg(all(windows,feature="native-jobs-qa"))]
static QA_SERVICE_ENDPOINT:std::sync::OnceLock<(u16,std::path::PathBuf)>=std::sync::OnceLock::new();
#[cfg(all(windows,feature="native-jobs-qa"))]
fn qa_service_production_worker(path:&str,stop:&AtomicBool)->Result<(),String>{
 let (cfg,guard)=native_config_guard(path)?;
 let (port,cert)=QA_SERVICE_ENDPOINT.get().ok_or("qa_service_endpoint_missing")?;
 native_jobs::wss_service_production_preview(&cfg,&guard,*port,cert,stop)
}
#[cfg(all(windows,feature="native-jobs-qa"))]
fn qa_service_worker(path:&str,stop:&AtomicBool)->Result<(),String>{
 let (cfg,guard)=config_guard(path)?;
 let (port,cert)=QA_SERVICE_ENDPOINT.get().ok_or("qa_service_endpoint_missing")?;
 native_jobs::wss_session_with_stop(&cfg,&guard,*port,cert,stop)
}
fn main() {
    let args:Vec<String>=env::args().collect();
    // Development-only integration probe: separate Chrome for Testing profile
    // with NO extension. This flag is excluded from optimized production builds.
    #[cfg(all(windows,feature="native-jobs-qa",debug_assertions))]
    if args.len()==4 && args[1]=="--qa-native-chrome-demo"{
        let qa=(||->Result<serde_json::Value,String>{
            let port=args[2].parse::<u16>().map_err(|_|"invalid_qa_port")?;
            if port!=9222{return Err("qa_requires_known_local_test_port".into())}
            let url=&args[3];
            let status=native_chrome::dispatch(&serde_json::json!({"op":"status"}),port)?;
            if status.get("enabled").and_then(serde_json::Value::as_bool)!=Some(true){
                return Err("owner_qa_chrome_not_connected".into())
            }
            let created=native_chrome::dispatch(
                &serde_json::json!({"op":"create_tab","url":url}),port)?;
            let tab=created.get("id").and_then(serde_json::Value::as_str)
                .ok_or("created_tab_id_invalid")?.to_string();
            let checked=(||->Result<serde_json::Value,String>{
                std::thread::sleep(Duration::from_millis(1000));
                let before=native_chrome::dispatch(
                    &serde_json::json!({"op":"read","tab_id":tab}),port)?;
                eprintln!("QA_R28_STEP_SCAN");
                let scan=native_chrome::dispatch(
                    &serde_json::json!({"op":"form_scan","tab_id":tab}),port)?;
                let r30_audit_before=native_chrome::dispatch(
                    &serde_json::json!({"op":"form_audit","tab_id":tab}),port)?;
                eprintln!("QA_R28_STEP_FILL");
                let fill=native_chrome::dispatch(&serde_json::json!({
                    "op":"form_fill","tab_id":tab,"fields":[
                     {"selector":"#qa-name","value":"NATIVE-R28"},
                     {"selector":"#qa-city","value":"Lima"}]}),port)?;
                let r30_advanced_fill=native_chrome::dispatch(&serde_json::json!({
                    "op":"form_fill","tab_id":tab,"fields":[
                     {"selector":"#qa-role","value":"developer"},
                     {"selector":"#qa-terms","value":true},
                     {"selector":"#qa-radio-a","value":true}]}),port)?;
                let r30_audit_after=native_chrome::dispatch(
                    &serde_json::json!({"op":"form_audit","tab_id":tab}),port)?;
                let r30_sensitive_denied=native_chrome::dispatch(&serde_json::json!({
                    "op":"form_fill","tab_id":tab,"fields":[
                     {"selector":"#qa-sensitive","value":"123"}]}),port).is_err();
                eprintln!("QA_R28_STEP_CLICKED");
                let clicked=native_chrome::dispatch(&serde_json::json!({
                    "op":"click","tab_id":tab,"selector":"#qa-click"}),port)?;
                eprintln!("QA_R28_STEP_IMAGES");
                let images=native_chrome::dispatch(
                    &serde_json::json!({"op":"image_list","tab_id":tab}),port)?;
                eprintln!("QA_R28_STEP_STABILITY");
                let stability=native_chrome::dispatch(
                    &serde_json::json!({"op":"page_stability","tab_id":tab}),port)?;
                eprintln!("QA_R29_STEP_SCROLL");
                let scroll=native_chrome::dispatch(
                    &serde_json::json!({"op":"scroll","tab_id":tab,"delta_y":600}),port)?;
                eprintln!("QA_R28_STEP_INSPECTION");
                let inspection=native_chrome::dispatch(
                    &serde_json::json!({"op":"dom_inspect","tab_id":tab,"selector":"#qa-out"}),port)?;
                eprintln!("QA_R28_STEP_SCREENSHOT");
                let screenshot=match native_chrome::dispatch(
                    &serde_json::json!({"op":"screenshot","tab_id":tab}),port){
                    Ok(v)=>v,Err(e)=>serde_json::json!({"format":"failed","reason":e})
                };
                eprintln!("QA_R28_STEP_UPLOAD");
                let upload=native_chrome::dispatch(
                    &serde_json::json!({"op":"upload_file","tab_id":tab,
                    "selector":"#qa-file","path":"C:\\ProgramData\\DaikiRemote2\\ApprovedUploads\\QA_R28_PDF.pdf"}),port)?;
                eprintln!("QA_R28_STEP_DIALOG");
                let dialog=native_chrome::dispatch(
                    &serde_json::json!({"op":"dialog_click","tab_id":tab,
                     "selector":"#qa-confirm","expected_message":"DAIKI_R26_APPROVE_TEST",
                     "accept":true}),port)?;
                eprintln!("QA_R28_STEP_AFTER");
                let after=native_chrome::dispatch(
                    &serde_json::json!({"op":"read","tab_id":tab}),port)?;
                let image_len=screenshot.get("image_base64")
                  .and_then(serde_json::Value::as_str).map_or(0,str::len);
                Ok(serde_json::json!({"created":created,"before":before,
                    "scan_count":scan.get("count"),"fill":fill,"clicked":clicked,
                    "r30_audit_before":r30_audit_before.get("missing_count"),
                    "r30_advanced_fill":r30_advanced_fill,
                    "r30_audit_after":r30_audit_after.get("missing_count"),
                    "r30_sensitive_denied":r30_sensitive_denied,
                    "images":images,"stability":stability,"scroll":scroll,"inspection":inspection,
                    "screenshot":{"format":screenshot.get("format"),"bytes_b64":image_len},
                    "upload":upload,"dialog":dialog,"after":after,"no_extension":true}))
            })();
            let _=native_chrome::dispatch(
                &serde_json::json!({"op":"close_tab","tab_id":tab}),port);
            checked
        })();
        match qa{
            Ok(v)=>{println!("{}",v);return}
            Err(e)=>{eprintln!("NATIVE_CDP_QA_FAILED:{e}");std::process::exit(2)}
        }
    }
    // Existing verified updater expects a harmless two-exit-code preflight.
    // This is not an authorization or installation mode.
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==2 && args[1]=="--personal-capabilities"{
        println!("{}",r#"{"product":"DaikiRemote2Personal","api_protocol":1,"central_agent":true,"mcp_required":false,"desktop_requires_consent":true}"#);
        return;
    }
    if args.len()==2 && args[1]=="--daiki-compatibility-check"{
        eprintln!("Daiki Rust agent compatibility preflight");
        std::process::exit(2);
    }

    #[cfg(all(windows,feature="native-jobs-qa"))]
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==2 && args[1]=="--install-personal" {
        if let Err(e)=personal_setup::run(){
            eprintln!("PERSONAL_INSTALL_ERROR:{e}");std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--central-probe" {
        if let Err(e)=personal_central::probe_once(&args[2],false){
            eprintln!("CENTRAL_PROBE_ERROR:{e}");std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--central-once" {
        if let Err(e)=personal_central::probe_once(&args[2],true){
            eprintln!("CENTRAL_ONCE_ERROR:{e}");std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--central-service" {
        if let Err(e)=service::run_personal(&args[2],personal_central::service_worker){
            eprintln!("CENTRAL_SERVICE_ERROR:{e}");std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--personal-service" {
        if let Err(e)=service::run_personal(&args[2],personal_http::service_worker){
            eprintln!("PERSONAL_SERVICE_ERROR:{e}");std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==5 && args[1]=="--qa-native-service-production" {
        let result=(||->Result<(),String>{
            let cfg=AgentConfig::load(Path::new(&args[2]))?;
            if cfg.device_id!="rust-640-native-qa"||cfg.server!="https://example.test"{return Err("synthetic_config_required".into());}
            let port=args[3].parse::<u16>().map_err(|_|"invalid_loopback_port")?;
            QA_SERVICE_ENDPOINT.set((port,std::path::PathBuf::from(&args[4]))).map_err(|_|"qa_service_endpoint_already_set")?;
            service::run_qa(&args[2],qa_service_production_worker)
        })();
        if let Err(e)=result{eprintln!("QA_PRODUCTION_PREVIEW_ERROR:{e}");std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==5 && args[1]=="--qa-native-service" {
        let result=(||->Result<(),String>{
            let (cfg,_)=config_guard(&args[2])?;
            if cfg.device_id!="rust-640-native-qa"||cfg.server!="https://example.test"{return Err("synthetic_config_required".into());}
            let port=args[3].parse::<u16>().map_err(|_|"invalid_loopback_port")?;
            QA_SERVICE_ENDPOINT.set((port,std::path::PathBuf::from(&args[4]))).map_err(|_|"qa_service_endpoint_already_set")?;
            service::run_qa(&args[2],qa_service_worker)
        })();
        if let Err(e)=result{eprintln!("QA_SERVICE_ERROR:{e}");std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa",feature="isolated-pdf"))]
    if args.len()==2 && args[1]=="--pdf-mutation-worker" {
        if pdf_mutation_qa::worker().is_err(){std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==2 && args[1]=="--native-interactive-worker" {
        match native_jobs::interactive_worker(){Ok(code)=>std::process::exit(code),Err(e)=>{eprintln!("NATIVE_INTERACTIVE_ERROR:{e}");std::process::exit(1);}}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==2 && args[1]=="--native-job-worker" {
        match native_jobs::worker(){Ok(code)=>std::process::exit(code),Err(e)=>{eprintln!("NATIVE_JOB_WORKER_ERROR:{e}");std::process::exit(1);}}
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==5 && args[1]=="--qa-native-wss" {
        let result=(||->Result<(),String>{
            let (cfg,guard)=config_guard(&args[2])?;
            let port=args[3].parse::<u16>().map_err(|_|"invalid_loopback_port")?;
            native_jobs::wss_session(&cfg,&guard,port,std::path::Path::new(&args[4]))
        })();
        if let Err(e)=result{eprintln!("NATIVE_WSS_QA_ERROR:{e}");std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--qa-native-session" {
        let result=config_guard(&args[2]).and_then(|(config,guard)|native_jobs::session(&config,&guard));
        if let Err(e)=result{eprintln!("NATIVE_JOBS_QA_ERROR:{e}");std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="isolated-pdf"))]
    if args.len()==2 && args[1]=="--pdf-worker" {
        if pdf_supervisor::worker().is_err(){std::process::exit(1);}
        return;
    }
    // This mode exists only in explicitly built local QA executables. It has
    // no relay, credential, service, screen or arbitrary command access.
    #[cfg(all(windows,feature="local-process-qa"))]
    if args.len()==3 && args[1]=="--qa-process-session" {
        let outcome=config_guard(&args[2]).and_then(|(config,guard)|process_qa::session(&config,&guard));
        if let Err(e)=outcome{eprintln!("LOCAL_PROCESS_QA_ERROR:{e}");std::process::exit(1);}
        return;
    }
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--connect-native-once" {
        let outcome=native_config_guard(&args[2]).and_then(|(config,guard)|{
            let mut manager=native_jobs::manager_for_service(&config,&guard)?;
            connect_with_dispatch(&config,&guard,&CLI_STOP,
                |input|native_jobs::handle_production(&mut manager,&config,&guard,input))
        });
        if let Err(e)=outcome {
            eprintln!("NATIVE_ONCE_ERROR:{e}");
            std::process::exit(1);
        }
        return;
    }
    // Registered manually as a temporary demand-start service in native QA.
    // Uses the production dispatcher and real on-machine DPAPI identity.
    #[cfg(all(windows,feature="native-jobs-qa"))]
    if args.len()==3 && args[1]=="--service-canary"{
        if let Err(e)=service::run_qa(&args[2],service_worker){
            eprintln!("SERVICE_CANARY_ERROR:{e}");
            std::process::exit(1);
        }
        return;
    }
    if args.len()!=3 || !["--check-config","--qa-once","--connect-once","--connect-retry","--service"].contains(&args[1].as_str()){
        eprintln!("Usage: daiki-agent --check-config|--qa-once|--connect-once|--connect-retry|--service CONFIG_PATH");
        std::process::exit(2);
    }
    let outcome=(|| -> Result<(),String> {
        if args[1]=="--service" {
            #[cfg(windows)] { return service::run(&args[2],service_worker); }
            #[cfg(not(windows))] { return Err("windows_service_only".into()); }
        }
        let (config,guard)=config_guard(&args[2])?;
        match args[1].as_str() {
            "--check-config"=>{
                println!("CONFIG_OK;native_candidate=true;production_unchanged=true");
                Ok(())
            }
            "--qa-once"=>qa_once(&config,&guard),
            "--connect-once"=>connect_once(&config,&guard,&CLI_STOP),
            "--connect-retry"=>connect_retry(&config,&guard,&CLI_STOP),
            _=>unreachable!(),
        }
    })();
    if let Err(error)=outcome{
        eprintln!("NATIVE_CANDIDATE_ERROR:{error}");
        std::process::exit(1);
    }
}
