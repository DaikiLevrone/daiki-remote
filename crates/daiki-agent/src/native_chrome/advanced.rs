//! Extension-free CDP capabilities hosted by Daiki Remote 2 Rust agent.
use super::{cdp,js_eval,page_socket};
use serde_json::{json,Value,Map};
use std::{fs,io::Read,path::{Path,PathBuf},net::TcpStream,time::Duration};
use tungstenite::{connect,Message,WebSocket,stream::MaybeTlsStream};

const APPROVED_UPLOADS:&str=r"C:\ProgramData\DaikiRemote2\ApprovedUploads";
fn arg<'a>(o:&'a Map<String,Value>,key:&str,max:usize)->Result<&'a str,String>{
 let s=o.get(key).and_then(Value::as_str).ok_or(format!("{key}_required"))?;
 if s.is_empty()||s.len()>max{return Err(format!("{key}_invalid"))}
 Ok(s)
}
fn exact(o:&Map<String,Value>,allowed:&[&str])->Result<(),String>{
 if o.keys().any(|k|!allowed.contains(&k.as_str())){return Err("extra_chrome_arguments_denied".into())}
 Ok(())
}
pub(super) fn readonly(op:&str)->bool{
 matches!(op,"form_scan"|"form_audit"|"form_preview"|"image_list"|"page_stability"|"dom_inspect")
}
pub(super) fn handles(op:&str)->bool{
 readonly(op)||matches!(op,"form_fill"|"upload_file"|"screenshot"|"dialog_click")
}
pub(super) fn handle(op:&str,args:&Map<String,Value>,port:u16,page:&Value)->Result<Value,String>{
 match op{
  "form_scan"|"form_audit"=>{
   exact(args,&["op","tab_id","offset","limit"])?;
   let offset=args.get("offset").map(|v|v.as_u64().ok_or("scan_offset_invalid")).transpose()?.unwrap_or(0);
   let limit=args.get("limit").map(|v|v.as_u64().ok_or("scan_limit_invalid")).transpose()?.unwrap_or(20);
   if offset>200||!(1..=20).contains(&limit){return Err("scan_page_bounds_invalid".into())}
   scan_form(page,port,offset as usize,limit as usize)
  }
  "page_stability"=>{
   exact(args,&["op","tab_id"])?;
   js_eval(page,port,r#"(()=>({url:location.href,readyState:document.readyState,
     title:document.title,forms:document.forms.length,iframes:document.querySelectorAll('iframe').length,
     readOnly:true}))()"#.into())
  }
  "image_list"=>{
   exact(args,&["op","tab_id"])?;
   js_eval(page,port,r#"(()=>({url:location.href,images:[...document.images].slice(0,40)
      .map(i=>({alt:String(i.alt||'').slice(0,140),
        url:/^https?:\/\//i.test(i.currentSrc||i.src)?(i.currentSrc||i.src).slice(0,900):null,
        width:i.naturalWidth,height:i.naturalHeight,loaded:i.complete})).filter(i=>i.url),
      readOnly:true}))()"#.into())
  }
  "dom_inspect"=>{
   exact(args,&["op","tab_id","selector"])?;
   let q=serde_json::to_string(arg(args,"selector",300)?).map_err(|_|"selector_json_failed")?;
   let v=js_eval(page,port,format!(r#"(()=>{{const all=document.querySelectorAll({q});
      if(all.length!==1)return {{error:"selector_not_unique",count:all.length}};
      const e=all[0],r=e.getBoundingClientRect();
      return {{tag:e.tagName.toLowerCase(),text:String(e.innerText||e.textContent||'').slice(0,1600),
        visible:r.width>0&&r.height>0,disabled:!!e.disabled,
        id:String(e.id||'').slice(0,100),type:String(e.type||'').slice(0,40)}}}})()"#))?;
   if v.get("error").is_some(){return Err("selector_not_unique".into())}
   Ok(v)
  }
  "form_fill"|"form_preview"=>{
   exact(args,&["op","tab_id","fields"])?;
   let preview=op=="form_preview";
   let fields=args.get("fields").and_then(Value::as_array).ok_or("fields_array_required")?;
   if fields.is_empty()||fields.len()>35{return Err("fields_count_invalid".into())}
   let mut clean=Vec::new();
   for item in fields{
    let f=item.as_object().ok_or("form_field_object_required")?;
    exact(f,&["selector","value"])?;
    let selector=arg(f,"selector",250)?;
    let value=f.get("value").ok_or("field_value_required")?;
    if !value.is_boolean()&&!value.is_string(){return Err("field_value_type_denied".into())}
    if value.as_str().is_some_and(|s|s.len()>2500){
     return Err("field_value_too_long".into())
    }
    clean.push(json!({"selector":selector,"value":value}))
   }
   let values=serde_json::to_string(&clean).map_err(|_|"form_json_failed")?;
   if values.len()>15000{return Err("fields_payload_too_large".into())}
   let code=r#"(()=>{
    const fields=__FIELDS__,dryRun=__PREVIEW__,plans=[],selectors=new Set(),radios=new Set();
    const blocked=/password|passphrase|passwd|captcha|recaptcha|hcaptcha|otp|two.factor|2fa|verification.code|security.code|one.time|secret|token|cvv|credit.card/i;
    for(const f of fields){
     if(selectors.has(f.selector))return {error:"duplicate_field_selector"};
     selectors.add(f.selector);
     let nodes;try{nodes=document.querySelectorAll(f.selector)}catch{return {error:"selector_invalid"}}
     if(nodes.length!==1)return {error:"selector_not_unique"};
     const el=nodes[0],tag=el.tagName,type=String(el.type||"").toLowerCase();
     const label=String(el.labels?.[0]?.textContent||el.getAttribute("aria-label")||"");
     if(blocked.test([el.name,el.id,el.autocomplete,el.placeholder,label,type].join(" ")))
       return {error:"sensitive_field_denied"};
     if(el.disabled||el.readOnly||el.closest("fieldset[disabled],[aria-disabled=true]"))
       return {error:"input_disabled"};
     const rect=el.getBoundingClientRect();
     const style=getComputedStyle(el);
     const visible=rect.width>0&&rect.height>0&&style.visibility!=="hidden"&&style.display!=="none";
     const linked=Array.from(el.labels||[]).some(l=>{const r=l.getBoundingClientRect();return r.width>0&&r.height>0});
     if(!visible&&!linked)return {error:"field_not_visible"};
     if(!["INPUT","TEXTAREA","SELECT"].includes(tag)||["password","file","hidden","submit","reset","button","image"].includes(type))
       return {error:"field_type_denied"};
     if(type==="checkbox"||type==="radio"){
      if(typeof f.value!=="boolean")return {error:"boolean_value_required"};
      if(type==="radio"){
       if(f.value!==true)return {error:"radio_false_denied"};
       const group=el.form?.id+"|"+(el.name||el.id||f.selector);
       if(radios.has(group))return {error:"duplicate_radio_group"};
       radios.add(group);
      }
     }else{
      if(typeof f.value!=="string")return {error:"text_value_required"};
      if(tag==="SELECT"&&!Array.from(el.options).some(x=>x.value===f.value))
       return {error:"select_option_not_found"};
     }
     plans.push([el,f.value,type]);
    }
    if(dryRun)return {preflight_ok:true,validated:plans.length,mutated:false,submitted:false,sensitive_fields_denied:true};
    let filled=0;
    for(const [el,val,type] of plans){
     if(!el.isConnected)return {error:"dynamic_form_rerender_rescan_required",filled,submitted:false};
     if(type==="checkbox"||type==="radio"){
       if(el.checked!==val)el.click();
       if(el.checked!==val)return {error:"boolean_value_not_verified",filled,submitted:false};
     }else{
       if(el.tagName==="SELECT")el.value=val;
       else{
        const proto=el.tagName==="TEXTAREA"?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
        Object.getOwnPropertyDescriptor(proto,"value").set.call(el,val);
       }
       el.dispatchEvent(new Event("input",{bubbles:true}));
       el.dispatchEvent(new Event("change",{bubbles:true}));
       if(el.value!==val)return {error:"text_value_not_verified",filled,submitted:false};
     }
     filled++;
    }
    return {filled,verified:filled,submitted:false,requires_rescan:false};
   })()"#.replace("__FIELDS__",&values).replace("__PREVIEW__",if preview{"true"}else{"false"});
   let value=js_eval(page,port,code)?;
   if let Some(e)=value.get("error").and_then(Value::as_str){return Err(e.into())}
   Ok(value)
  }
  "upload_file"=>{
   exact(args,&["op","tab_id","selector","path"])?;
   let sel=arg(args,"selector",300)?;
   let approved=checked_pdf(arg(args,"path",380)?)?;
   let q=serde_json::to_string(sel).map_err(|_|"selector_json_failed")?;
   let info=js_eval(page,port,format!(r#"(()=>{{let x=document.querySelectorAll({q});
     return {{valid:x.length===1&&x[0].matches('input[type=file]:not([disabled])')&&
       (!x[0].accept||x[0].accept.includes('pdf')||x[0].accept.includes('*'))}}}})()"#))?;
   if info.get("valid")!=Some(&Value::Bool(true)){return Err("file_input_not_unique_or_denied".into())}
   // CDP node IDs are scoped to a DevTools session: use one socket throughout.
   let ws_url=super::safe_ws(page_socket(page)?,port)?;
   let (mut ws,_)=connect(ws_url.as_str()).map_err(|_|"upload_cdp_connect_failed")?;
   if let MaybeTlsStream::Plain(stream)=ws.get_mut(){
    stream.set_read_timeout(Some(Duration::from_secs(6))).map_err(|_|"upload_cdp_timeout_failed")?;
   }
   send_page(&mut ws,1,"DOM.enable",json!({}))?;
   let root=send_page(&mut ws,2,"DOM.getDocument",json!({"depth":1}))?;
   let node=root.pointer("/root/nodeId").and_then(Value::as_i64).ok_or("dom_root_missing")?;
   let target=send_page(&mut ws,3,"DOM.querySelector",json!({"nodeId":node,"selector":sel}))?;
   let node_id=target.get("nodeId").and_then(Value::as_i64).filter(|x|*x>0)
     .ok_or("file_input_node_missing")?;
   send_page(&mut ws,4,"DOM.setFileInputFiles",
     json!({"nodeId":node_id,"files":[approved.to_string_lossy()]}))?;
   let result=js_eval(page,port,format!(r#"(()=>{{let x=document.querySelectorAll({q});
      return {{attached:x.length===1&&x[0].files.length===1,
      filename:x.length===1?x[0].files[0]?.name:null,
      bytes:x.length===1?x[0].files[0]?.size:null}}}})()"#))?;
   if result.get("attached")!=Some(&Value::Bool(true)){return Err("pdf_attachment_unverified".into())}
   Ok(result)
  }
  "screenshot"=>{
   exact(args,&["op","tab_id"])?;
   screenshot(page,port)
  }
  "dialog_click"=>dialog_click(args,port,page),
  _=>Err("advanced_chrome_op_denied".into())
 }
}
fn scan_form(page:&Value,port:u16,offset:usize,limit:usize)->Result<Value,String>{
 let code=r##"(()=>{
  const blocked=/password|passphrase|passwd|captcha|recaptcha|hcaptcha|otp|two.factor|2fa|verification.code|security.code|one.time|secret|token|cvv|credit.card/i;
  const visible=e=>{const r=e.getBoundingClientRect(),s=getComputedStyle(e);
    return r.width>0&&r.height>0&&s.display!=="none"&&s.visibility!=="hidden"};
  const dialogs=[...document.querySelectorAll('dialog,[role="dialog"],[aria-modal="true"]')].filter(visible);
  const root=dialogs.length===1?dialogs[0]:document;
  const selector=e=>{
   if(e.id){const s="#"+CSS.escape(e.id);if(document.querySelectorAll(s).length===1)return s}
   if(e.name){const s=e.localName+'[name="'+CSS.escape(e.name)+'"]';if(document.querySelectorAll(s).length===1)return s}
   let parts=[],cur=e;
   while(cur&&cur!==document.body&&parts.length<9){
    if(cur.id){const s="#"+CSS.escape(cur.id);if(document.querySelectorAll(s).length===1){parts.unshift(s);break}}
    const siblings=cur.parentElement?[...cur.parentElement.children].filter(x=>x.localName===cur.localName):[];
    const index=siblings.indexOf(cur)+1;
    parts.unshift(cur.localName+(siblings.length>1?":nth-of-type("+index+")":""));
    cur=cur.parentElement;
   }
   const s=parts.join(" > ");
   return s&&document.querySelectorAll(s).length===1?s:null;
  };
  const fields=[];
  for(const e of root.querySelectorAll("input,textarea,select")){
   if(fields.length>=60)break;
   const type=String(e.type||"").toLowerCase();
   if(["hidden","file","password","submit","reset","button","image"].includes(type))continue;
   if(e.disabled||e.closest("fieldset[disabled],[aria-disabled=true]"))continue;
   if(!visible(e)&&![...(e.labels||[])].some(visible))continue;
   const label=String([...(e.labels||[])].map(x=>x.textContent).join(" ")||
    e.getAttribute("aria-label")||e.getAttribute("placeholder")||
    e.closest("fieldset")?.querySelector("legend")?.textContent||"").replace(/\s+/g," ").trim().slice(0,170);
   if(blocked.test([e.name,e.id,e.autocomplete,e.placeholder,label,type].join(" ")))continue;
   const sel=selector(e);if(!sel)continue;
   const radio=type==="radio",choice=radio||type==="checkbox";
   const group=radio?[...document.querySelectorAll('input[type="radio"]')].filter(x=>x.name===e.name&&x.form===e.form):[];
   const required=!!e.required||(radio&&group.some(x=>x.required));
   fields.push({selector:sel,tag:e.localName,type,name:String(e.name||"").slice(0,90),
    label,id:String(e.id||"").slice(0,90),required,checked:choice?!!e.checked:undefined,
    has_value:radio?group.some(x=>x.checked):type==="checkbox"?!!e.checked:String(e.value||"").trim().length>0,
    options:e.tagName==="SELECT"?[...e.options].slice(0,40).map(x=>({value:String(x.value).slice(0,80),label:String(x.textContent).trim().slice(0,100)})):undefined});
  }
  const needed=new Set(),missing=[];
  for(const f of fields){
   if(!f.required||f.has_value)continue;
   const key=f.type==="radio"&&f.name?"radio:"+f.name:"field:"+f.selector;
   if(needed.has(key))continue;
   needed.add(key);missing.push({selector:f.selector,label:f.label,type:f.type});
  }
  const start=__OFFSET__,end=start+__LIMIT__;
  return {url:location.href,count:fields.length,fields:fields.slice(start,end),
    missing_required:missing.slice(start,end),missing_count:missing.length,
    offset:start,limit:__LIMIT__,next_offset:end<fields.length?end:null,
    missing_next_offset:end<missing.length?end:null,
    ready_for_review:missing.length===0,readOnly:true,submitted:false};
 })()"##.replace("__OFFSET__",&offset.to_string()).replace("__LIMIT__",&limit.to_string());
 js_eval(page,port,code)
}
fn send_page(ws:&mut WebSocket<MaybeTlsStream<TcpStream>>,id:i64,
 method:&str,params:Value)->Result<Value,String>{
 ws.send(Message::Text(json!({"id":id,"method":method,"params":params}).to_string().into()))
  .map_err(|_|"page_cdp_send_failed")?;
 read_id(ws,id)
}
// CDP sometimes stalls on the first capture of a background page while its
// compositor warms up. Retry with a fresh page session, never activating it.
fn screenshot(page:&Value,port:u16)->Result<Value,String>{
 let mut last=String::from("screenshot_not_attempted");
 for (quality,from_surface) in [(25,true),(20,false),(12,true)]{
  match screenshot_attempt(page,port,quality,from_surface){
   Ok(v)=>return Ok(v),
   Err(e)=>{eprintln!("R29_SCREENSHOT_ATTEMPT_FAILED: {e}");last=e;}
  }
 }
 Err(format!("background_screenshot_failed_after_three_attempts:{last}"))
}
fn screenshot_attempt(page:&Value,port:u16,quality:u8,from_surface:bool)->Result<Value,String>{
 let ws_url=super::safe_ws(page_socket(page)?,port)?;
 let (mut ws,_)=connect(ws_url.as_str()).map_err(|_|"screenshot_ws_connect_failed")?;
 if let MaybeTlsStream::Plain(stream)=ws.get_mut(){
  stream.set_read_timeout(Some(Duration::from_secs(6))).map_err(|_|"screenshot_timeout_set_failed")?;
  stream.set_write_timeout(Some(Duration::from_secs(6))).map_err(|_|"screenshot_timeout_set_failed")?;
 }
 send_page(&mut ws,1,"Page.enable",json!({}))?;
 let metrics=send_page(&mut ws,2,"Page.getLayoutMetrics",json!({}))?;
 let width=metrics.pointer("/cssVisualViewport/clientWidth").and_then(Value::as_f64)
  .unwrap_or(800.).floor().clamp(16.,1280.) as u32;
 let height=metrics.pointer("/cssVisualViewport/clientHeight").and_then(Value::as_f64)
  .unwrap_or(600.).floor().clamp(16.,900.) as u32;
 let mut params=json!({"format":"jpeg","quality":quality,
   "fromSurface":from_surface,"captureBeyondViewport":false});
 if from_surface{
  params["clip"]=json!({"x":0,"y":0,"width":width,"height":height,"scale":1});
 }
 let reply=send_page(&mut ws,3,"Page.captureScreenshot",params)?;
 let image=reply.get("data").and_then(Value::as_str).ok_or("screenshot_data_missing")?;
 if image.len()>38000{return Err("screenshot_too_large".into())}
 if !image.starts_with("/9j/"){return Err("jpeg_format_invalid".into())}
 Ok(json!({"format":"jpeg","image_base64":image,
   "width":width,"height":height,"quality":quality,
   "from_surface":from_surface,"ephemeral":true}))
}
fn checked_pdf(raw:&str)->Result<PathBuf,String>{
 let root=fs::canonicalize(APPROVED_UPLOADS).map_err(|_|"approved_upload_folder_missing")?;
 let item=fs::canonicalize(Path::new(raw)).map_err(|_|"approved_pdf_missing")?;
 if !item.starts_with(&root)||item==root{return Err("pdf_not_in_approved_uploads".into())}
 if item.extension().and_then(|e|e.to_str()).is_none_or(|x|!x.eq_ignore_ascii_case("pdf")){
  return Err("pdf_extension_denied".into())
 }
 let meta=fs::metadata(&item).map_err(|_|"pdf_metadata_missing")?;
 if !meta.is_file()||meta.len()<100||meta.len()>850000{return Err("pdf_size_denied".into())}
 let mut f=fs::File::open(&item).map_err(|_|"pdf_open_failed")?;
 let mut head=[0u8;5];f.read_exact(&mut head).map_err(|_|"pdf_header_read_failed")?;
 if &head!=b"%PDF-"{return Err("pdf_invalid_header".into())}
 Ok(item)
}
fn read_id(ws:&mut WebSocket<MaybeTlsStream<TcpStream>>,id:i64)->Result<Value,String>{
 for _ in 0..50{
  let msg=ws.read().map_err(|e|format!("dialog_cdp_recv_error_{e}"))?;
  if let Message::Text(text)=msg{
   let v:Value=serde_json::from_str(&text).map_err(|_|"dialog_cdp_json_error")?;
   if v.get("id").and_then(Value::as_i64)==Some(id){
    if v.get("error").is_some(){return Err("dialog_cdp_command_denied".into())}
    return v.get("result").cloned().ok_or("cdp_result_missing".into())
   }
  }
 }
 Err("dialog_cdp_ack_timeout".into())
}
fn dialog_click(args:&Map<String,Value>,port:u16,page:&Value)->Result<Value,String>{
 exact(args,&["op","tab_id","selector","expected_message","accept","commit"])?;
 let sel=serde_json::to_string(arg(args,"selector",300)?).map_err(|_|"selector_json_failed")?;
 let expected=arg(args,"expected_message",220)?;
 let accept=args.get("accept").and_then(Value::as_bool).ok_or("accept_boolean_required")?;
 let commit=args.get("commit").and_then(Value::as_bool).unwrap_or(false);
 let ws_url=super::safe_ws(page_socket(page)?,port)?;
 let (mut ws,_)=connect(ws_url.as_str()).map_err(|_|"dialog_ws_connect_failed")?;
 if let MaybeTlsStream::Plain(stream)=ws.get_mut(){
  stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|_|"dialog_timeout_set_failed")?;
 }
 ws.send(Message::Text(json!({"id":1,"method":"Page.enable"}).to_string().into()))
  .map_err(|_|"dialog_page_enable_failed")?;
 read_id(&mut ws,1)?;
 let expression=format!(r#"(()=>{{const elems=document.querySelectorAll({sel});
    if(elems.length!==1)return {{error:"selector_not_unique"}};
    const e=elems[0],t=String(e.innerText||e.textContent||e.value||'');
    if(/submit|enviar\s+(?:mi\s+)?(?:postulaci[oó]n|solicitud)|finalizar|confirmar/i.test(t)&&!{commit})
      return {{error:"final_submit_requires_commit_true"}};
    e.click();return {{clicked:true}}}})()"#);
 ws.send(Message::Text(json!({"id":2,"method":"Runtime.evaluate","params":{
  "expression":expression,"returnByValue":true,"awaitPromise":false}}).to_string().into()))
  .map_err(|_|"dialog_click_command_failed")?;
 let mut handled=false;
 for _ in 0..50{
  let msg=ws.read().map_err(|_|"dialog_event_timeout")?;
  let Message::Text(text)=msg else{continue};
  let v:Value=serde_json::from_str(&text).map_err(|_|"dialog_event_json_error")?;
  if v.get("method").and_then(Value::as_str)==Some("Page.javascriptDialogOpening"){
   let message=v.pointer("/params/message").and_then(Value::as_str).unwrap_or("");
   let kind=v.pointer("/params/type").and_then(Value::as_str).unwrap_or("");
   let matching=message==expected&&["confirm","alert"].contains(&kind);
   ws.send(Message::Text(json!({"id":3,"method":"Page.handleJavaScriptDialog",
      "params":{"accept":matching&&accept}}).to_string().into()))
     .map_err(|_|"dialog_handle_send_failed")?;
   read_id(&mut ws,3)?;
   if !matching{return Err("dialog_text_mismatch_declined".into())}
   handled=true;break;
  }
  if v.get("id").and_then(Value::as_i64)==Some(2)&&v.pointer("/result/result/value/error").is_some(){
   return Err("dialog_click_denied".into())
  }
 }
 if !handled{return Err("dialog_not_observed_check_page_before_retry".into())}
 Ok(json!({"dialog_handled":true,"message_matched":true,"accepted":accept}))
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn operation_policy(){
  assert!(handles("screenshot")&&readonly("form_scan")&&readonly("form_preview"));
  assert!(!readonly("upload_file")&&!handles("arbitrary_js"));
 }
 #[test] fn deny_unapproved_file(){
  assert!(checked_pdf(r"C:\Windows\System32\config\SAM").is_err());
 }
}
