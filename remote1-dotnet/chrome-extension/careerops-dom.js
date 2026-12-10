/* CareerOps DOM adapter: scoped to a single job, never scans other listings. */
(()=>{
if(globalThis.__daikiCareerDOMV10?.cvPolicyVersion===2)return;
const tidy=x=>String(x??"").replace(/\s+/g," ").trim();
const norm=x=>tidy(x).normalize("NFKC").toLowerCase();
const visible=e=>{if(!e||!e.isConnected)return false;const r=e.getBoundingClientRect(),s=getComputedStyle(e);return !!r.width&&!!r.height&&s.display!=="none"&&s.visibility!=="hidden"&&s.opacity!=="0";};
function ctJob(u){
 if(u.protocol!=="https:"||u.username||u.password||!["pe.computrabajo.com","candidato.pe.computrabajo.com"].includes(u.hostname))return null;
 const detail=u.hostname==="pe.computrabajo.com"&&/^\/ofertas-de-trabajo\/[^/]+-[a-f0-9]{32}\/?$/i.test(u.pathname);
 const question=u.hostname==="candidato.pe.computrabajo.com"&&/^\/candidate\/kq\/?$/i.test(u.pathname);
 const search=u.hostname==="pe.computrabajo.com"&&/^\/(?:trabajo-de-[^/]+|trabajo-en-[^/]+|empleos[^/]*|ofertas-de-trabajo)\/?$/i.test(u.pathname);
 if(!detail&&!question&&!search)return null;
 const oi=u.searchParams.getAll("oi");if(oi.length>1||oi.some(x=>!/^[a-f0-9]{32}$/i.test(x)))return null;
 const ids=[detail?u.pathname.match(/-([a-f0-9]{32})\/?$/i)?.[1]:null,oi[0],search?u.hash.match(/^#([a-f0-9]{32})$/i)?.[1]:null].filter(Boolean);
 if((question&&!oi.length)||(search&&!u.hash.match(/^#[a-f0-9]{32}$/i))||!ids.length||ids.some(x=>!/^[a-f0-9]{32}$/i.test(x))||new Set(ids.map(x=>x.toLowerCase())).size!==1)return null;
 return {id:ids[0].toLowerCase(),questionnaire:question};
}
function ctQuestionnaire(){return ctJob(new URL(location.href))?.questionnaire===true;}
function ctRoot(){
 if(!ctQuestionnaire())return null;
 const buttons=[...document.querySelectorAll("#btnKiller")].filter(visible);
 const f=buttons.length===1?buttons[0].closest("form"):null;
 if(!f||!visible(f)||!/^enviar mi cv$/i.test(actionLabel(buttons[0]))||!Array.from(f.querySelectorAll("p,h1,h2,h3,legend")).some(e=>visible(e)&&/^preguntas de selecci[oó]n$/i.test(tidy(e.textContent)))||!f.querySelector('[id^="KillerQuestions_"],[name^="KillerQuestions["]'))return null;
 return f;
}
function ctQuestion(e,root){
 let p=e.parentElement;
 for(let i=0;p&&p!==root&&i<5;i++,p=p.parentElement){
  const labels=[...p.querySelectorAll("label")].filter(visible);
  const controls=[...p.querySelectorAll('textarea,select,input:not([type=hidden]):not([type=submit])')];
  if(labels.length===1&&controls.length===1&&controls[0]===e)return tidy(labels[0].innerText||labels[0].textContent);
 }
 return "";
}
function identity(){
 const u=new URL(location.href);if(u.protocol!=="https:")throw Error("career_https_required");
 let platform,id;
 if(["www.linkedin.com","linkedin.com","pe.linkedin.com"].includes(u.hostname)){
  platform="linkedin";const path=u.pathname.match(/^\/jobs\/view\/(?:[^/]*-)?(\d+)\/?$/)?.[1];
  const query=u.searchParams.get("currentJobId");if(path&&query&&path!==query)throw Error("career_ambiguous_job");
  id=path||(/^\/jobs\/(?:search|search-results|collections)(?:\/|$)/.test(u.pathname)?query:null);
  if(!/^\d{5,20}$/.test(id||""))throw Error("career_exact_linkedin_job_required");
 }else if(/^(?:www\.|pe\.)?indeed\.com$/.test(u.hostname)){
  platform="indeed";const a=u.searchParams.get("jk"),b=u.searchParams.get("vjk");
  if(a&&b&&a!==b)throw Error("career_ambiguous_job");
  if(!/^\/(?:viewjob|jobs|jobsearch)(?:\/|$)/.test(u.pathname))throw Error("career_indeed_job_page_required");
  id=a||b;if(!/^[a-z0-9]{8,32}$/i.test(id||""))throw Error("career_exact_indeed_job_required");id=id.toLowerCase();
 }else if(["pe.computrabajo.com","candidato.pe.computrabajo.com"].includes(u.hostname)){
  platform="computrabajo";id=ctJob(u)?.id;
  if(!id)throw Error("career_exact_computrabajo_job_required");
 }else if(["www.bumeran.com.pe","bumeran.com.pe"].includes(u.hostname)){
  platform="bumeran";id=u.pathname.match(/^\/empleos\/[^/]+-(\d{6,18})\.html$/)?.[1];
  if(!id)throw Error("career_exact_bumeran_job_required");
 }else throw Error("career_unsupported_portal");
 return {platform,id,key:platform+":"+id};
}
function selector(e){
 if(e.id){const s="#"+CSS.escape(e.id);if(document.querySelectorAll(s).length===1)return s;}
 let p=e,parts=[];while(p&&p!==document.documentElement&&parts.length<30){
  const siblings=[...p.parentElement.children].filter(x=>x.localName===p.localName);
  parts.unshift(p.localName+":nth-of-type("+(siblings.indexOf(p)+1)+")");p=p.parentElement;
 }
 const s="html > "+parts.join(" > ");
 if(s.length<=500&&document.querySelectorAll(s).length===1&&document.querySelector(s)===e)return s;
 return null;
}
function named(e){return tidy(e?.getAttribute("aria-label")||String(e?.getAttribute("aria-labelledby")||"").split(/\s+/).map(id=>document.getElementById(id)?.textContent||"").join(" "));}
function label(e){return named(e)||tidy([...(e.labels||[])].map(l=>l.textContent).join(" "))||tidy(e.getAttribute("placeholder"));}
const blocked=/password|passphrase|captcha|otp|token|verification.code|security.code|dni|pasaporte|documento de identidad|fecha de nacimiento|salud|discapacidad|cuenta bancaria/i;
const actionLabel=e=>norm(named(e)||e.innerText||e.value||e.textContent);
const finalLabel=s=>/^(?:enviar (?:mi |tu )?(?:solicitud|postulaci[oó]n)|submit (?:my |your )?application|send application|confirmar postulaci[oó]n)$/.test(s);
const nextLabel=s=>/^(?:siguiente|next|continuar|continue|revisar|review|review application|revisar solicitud)$/.test(s);
const confirmedLine=s=>/^(?:tu solicitud se ha enviado|se ha enviado tu solicitud|solicitud enviada|postulaci[oó]n enviada|te postulaste correctamente|tu postulaci[oó]n fue enviada|your application was sent|application submitted|application sent|you applied|ya has solicitado este empleo)(?:[.!])?$/.test(norm(s));
function selectedRoot(job){
 if(job.platform==='computrabajo'&&ctQuestionnaire())return ctRoot();
 const dialogs=[...document.querySelectorAll('dialog,[role="dialog"],[aria-modal="true"]')].filter(e=>{
  if(e.closest('[hidden],[inert],[aria-hidden="true"]'))return false;
  const style=getComputedStyle(e);if(style.display==="none"||style.visibility==="hidden")return false;
  // LinkedIn can render native dialog as a zero-area shell with visible children.
  return visible(e)||[...e.querySelectorAll('h1,h2,h3,[role=heading],button,input,select,textarea,[role=button]')].some(visible);
 });
 const unique=dialogs.filter(x=>!dialogs.some(y=>y!==x&&y.contains(x)));
 if(unique.length>1)throw Error("career_ambiguous_dialog");
 if(unique[0])return unique[0];
 // Only a uniquely labelled application form, never a search/filter or generic page.
 const forms=[...document.querySelectorAll("main form")].filter(visible).filter(f=>{
  const label=named(f)||tidy(f.querySelector("h1,h2,h3,legend,[role=heading]")?.innerText);
  return /^(?:postulaci[oó]n|solicitud de empleo|apply for|job application|preguntas de postulaci[oó]n|preguntas adicionales)/i.test(label);
 });
 return forms.length===1?forms[0]:null;
}
/* Resume recognition for LinkedIn. Filename is evidence, not policy. */
const cvText=x=>tidy(x);
const cvFilename=x=>{const s=cvText(x).replace(/^(?:descargar|download|ver|view)\s+/i,"");return s.length<=240&&/^[^<>\\/]+\.(?:pdf|docx?|rtf)$/i.test(s)?s:"";};
function cvDate(s){
 const t=norm(s);let m=t.match(/\b(\d{1,2})[\/.\-](\d{1,2})[\/.\-](\d{4})\b/);
 if(m){const [d,mo,y]=m.slice(1).map(Number);const a=new Date(Date.UTC(y,mo-1,d));return a.getUTCDate()===d&&a.getUTCMonth()===mo-1?Date.UTC(y,mo-1,d):null;}
 m=t.match(/\b(\d{4})-(\d{2})-(\d{2})\b/);if(m){const [y,mo,d]=m.slice(1).map(Number);const a=new Date(Date.UTC(y,mo-1,d));return a.getUTCDate()===d&&a.getUTCMonth()===mo-1?Date.UTC(y,mo-1,d):null;}
 const months={enero:0,febrero:1,marzo:2,abril:3,mayo:4,junio:5,julio:6,agosto:7,septiembre:8,setiembre:8,octubre:9,noviembre:10,diciembre:11,ene:0,feb:1,mar:2,abr:3,may:4,jun:5,jul:6,ago:7,sept:8,sep:8,oct:9,nov:10,dic:11};
 m=t.match(/\b(\d{1,2})\s+(?:de\s+)?([a-z]+)\.?\s+(?:de\s+)?(\d{4})\b/);
 if(m&&Object.hasOwn(months,m[2])){const d=+m[1],mo=months[m[2]],y=+m[3],a=new Date(Date.UTC(y,mo,d));return a.getUTCDate()===d&&a.getUTCMonth()===mo?+a:null;}
 return null;
}
function cvFilesIn(e){
 if(!e)return [];
 const nodes=[e,...e.querySelectorAll("[aria-label],[title],a,span,p,div")].slice(0,250);
 const strings=[...String(e.innerText||e.textContent||"").split(/\n/),...nodes.flatMap(n=>[n.getAttribute("aria-label"),n.getAttribute("title"),n.children.length===0?n.innerText||n.textContent:""])];
 return [...new Set(strings.map(cvFilename).filter(Boolean))];
}
function cvUpdated(e){
 const raw=String(e?.innerText||e?.textContent||"").split(/\n/);
 const labeled=raw.filter(x=>/actualiz|adjunt|subid|upload|updated|added/i.test(x));
 const dates=[...new Set((labeled.length?labeled:raw).map(cvDate).filter(x=>x!==null))];return dates.length===1?dates[0]:null;
}
function cvAttachmentId(e){
 if(!e)return null;
 const ids=new Set(),attrs=["data-resume-id","data-attachment-id","data-document-id","data-resume-urn"];
 const add=x=>{x=String(x||"").trim();if(/^urn:li:(?:fsd_)?(?:resume|jobApplicationResume|document|attachment):[a-zA-Z0-9_:-]{1,120}$/i.test(x))ids.add(x.split(":").pop());else if(/^[a-zA-Z0-9_-]{5,120}$/.test(x))ids.add(x);};
 for(const n of [e,...e.querySelectorAll("[data-resume-id],[data-attachment-id],[data-document-id],[data-resume-urn],a[href]")].slice(0,100)){
  for(const a of attrs)add(n.getAttribute(a));
  if(n.localName==="a"){try{const u=new URL(n.href,location.href);if(u.origin!==location.origin)continue;for(const k of ["resumeId","attachmentId","documentId"])add(u.searchParams.get(k));const m=u.pathname.match(/\/(?:resumes?|attachments?|documents?)\/([a-zA-Z0-9_-]{5,120})(?:\/|$)/i);if(m)add(m[1]);}catch(_){}}
 }
 return ids.size===1?[...ids][0]:null;
}
function cvSame(a,b){return !!a&&!!b&&a.name===b.name&&(a.updated===null||b.updated===null||a.updated===b.updated)&&(!a.attachmentId||!b.attachmentId||a.attachmentId===b.attachmentId);}
function cvChoice(e,root){
 const labels=[...(e.labels||[])].filter(visible), checked=e.checked===true||e.getAttribute("aria-checked")==="true";
 const candidates=[...labels];
 for(let p=e.parentElement,i=0;p&&p!==root&&i<5;p=p.parentElement,i++){
  if(p.querySelectorAll('input[type=radio],[role=radio]').length>1)break;candidates.push(p);
 }
 const initial=cvFilename(named(e));
 let file=initial,updated=null,attachmentId=cvAttachmentId(e);
 for(const c of candidates){const files=cvFilesIn(c);if(files.length>1)break;if(files.length===1){if(file&&file!==files[0])return null;file=files[0];}if(file&&updated===null)updated=cvUpdated(c);const id=cvAttachmentId(c);if(id&&attachmentId&&id!==attachmentId)return null;if(id)attachmentId=id;}
 return file?{name:file,updated,attachmentId,selected:checked,key:selector(e)}:null;
}
function cvReview(root){
 const headings=[...root.querySelectorAll("h2,h3,h4,h5,[role=heading]")].filter(visible);
 const matches=headings.filter(e=>/^(?:curr[ií]culum(?: vitae)?|cv|resume|résumé|documento adjunto)$/i.test(cvText(e.innerText||e.textContent)));
 if(matches.length!==1)return null;
 let selected=null;
 for(let p=matches[0].parentElement,i=0;p&&p!==root&&i<7;p=p.parentElement,i++){
  if(headings.some(h=>h!==matches[0]&&p.contains(h)))break;
  const files=cvFilesIn(p);
  if(files.length>1)return null;
  if(files.length===1)selected={name:files[0],updated:cvUpdated(p)??selected?.updated??null,attachmentId:cvAttachmentId(p)||selected?.attachmentId||null,selected:true};
 }
 return selected;
}
const cvHistory=new Map();
function cvLatest(options){
 const distinct=new Set(options.map(x=>JSON.stringify([x.name,x.updated,x.attachmentId||null]))).size===options.length;
 const dated=options.filter(x=>Number.isFinite(x.updated)).slice().sort((a,b)=>b.updated-a.updated);
 const unknown=options.filter(x=>!Number.isFinite(x.updated));
 if(!distinct||!options.length)return {latest:null,basis:"ambiguous"};
 if(options.length===1)return {latest:options[0],basis:"single_attachment"};
 if(!dated.length||dated.length>1&&dated[0].updated===dated[1].updated)return {latest:null,basis:"no_unique_latest_date"};
 if(!unknown.length)return {latest:dated[0],basis:"all_dates"};
 // Do not treat missing timestamps as zero. Require the observed newest-first order,
 // a unique dated first attachment, and an older dated neighbor before and after each undated record.
 const first=dated[0],known=options.filter(x=>Number.isFinite(x.updated));
 const descending=known.every((x,i)=>i===0||known[i-1].updated>=x.updated);
 const bracketed=unknown.every(x=>{const i=options.indexOf(x);const before=options.slice(0,i).filter(y=>Number.isFinite(y.updated)).at(-1);const after=options.slice(i+1).find(y=>Number.isFinite(y.updated));return before&&after&&before.updated<first.updated&&after.updated<=before.updated&&x.name!==first.name;});
 if(options[0]!==first||!descending||!bracketed||first.selected!==true)return {latest:null,basis:"undated_order_unverified"};
 return {latest:first,basis:"selected_newest_dated_with_older_bracketed_undated",undatedCount:unknown.length};
}
function cvEvidence(root,job,finalReview,uploadedNames){
 const options=[...root.querySelectorAll('input[type=radio],[role=radio]')].filter(e=>!e.disabled&&!e.closest('[hidden],[inert],[aria-hidden="true"]')).map(e=>cvChoice(e,root)).filter(Boolean);
 const selected=options.filter(x=>x.selected);
 let proof=cvHistory.get(job.key)||null;
 if(options.length){
  const ranking=cvLatest(options);
  proof={options,...ranking,selected:selected.length===1?selected[0]:null};
  cvHistory.set(job.key,proof);
 }
 if(finalReview){
  const review=cvReview(root);
  const matches=cvSame(review,proof?.latest)&&cvSame(proof?.selected,proof?.latest)&&proof.selected.updated===proof.latest.updated;
  const sameName=proof?.options?.filter(x=>x.name===review?.name).length||0;
  const verified=matches&&(sameName===1||review.updated!==null||!!review.attachmentId&&review.attachmentId===proof.latest.attachmentId);
  return {names:review?[review.name]:[],evidence:{stage:"review",review,latest:proof?.latest||null,basis:proof?.basis||null,undatedCount:proof?.undatedCount||0,latestVerified:!!verified,reason:verified?null:!review?"review_cv_missing_or_ambiguous":!proof?"cv_selection_history_missing":"latest_cv_not_proven"}};
 }
 if(options.length)return {names:selected.length===1?[selected[0].name]:[],evidence:{stage:"selection",...proof,latestVerified:!!proof.latest&&selected.length===1&&cvSame(selected[0],proof.latest)&&selected[0].updated===proof.latest.updated}};
 return {names:uploadedNames,evidence:{stage:"other",latestVerified:false}};
}
function numericAnswer(q,e){const n=String(q||"").normalize("NFD").replace(/[\u0300-\u036f]/g,"").toLowerCase().trim();return !!(e&&(/^(?:number|range)$/.test(e.type)||/^(?:numeric|decimal)$/.test(e.getAttribute("inputmode")||"")))||/^(?:[Â¿?\s]*(?:cuantos?|cuantas?|how many)\s+(?:anos|meses|years|months)|[Â¿?\s]*(?:cual es (?:tu|su) )?(?:expectativa salarial|pretension salarial|sueldo pretendido|salario esperado|remuneracion pretendida|expectativa de subvencion)|[Â¿?\s]*(?:years|months) of experience)/i.test(n);}
function scan(){
 const job=identity(),root=selectedRoot(job);
 const title=tidy(document.title).slice(0,240),fields=[],buttons=[];
 let phase="job_detail",evidence=null,unsupported=[],reviewLines=[],cvNames=[],dialogCaption="",cvProof=null;
 if(root){
  const headings=[...root.querySelectorAll("h1,h2,h3,[role=heading]")].filter(visible).map(e=>tidy(e.innerText)).filter(Boolean);
  const caption=tidy(named(root)||headings[0]||root.querySelector("legend")?.innerText||"").slice(0,240);dialogCaption=caption;
  const lines=String(root.innerText||"").split(/\n/).map(tidy).filter(Boolean);
  const controls=[...root.querySelectorAll('input:not([type=hidden]),textarea,select,[role=radio],[role=checkbox],[role=combobox],[contenteditable=true]')];
  const isCt=job.platform==="computrabajo"&&ctQuestionnaire()&&root===ctRoot();
  const app=isCt||/^(?:aplicar a |postular a |solicitar (?:empleo|puesto)|apply to |apply for |job application|solicitud de empleo|postulaci[oó]n|preguntas (?:de postulaci[oó]n|adicionales))/i.test(caption)||headings.some(x=>/^(?:aplicar a |apply to |solicitar empleo|postular a )/i.test(x));
  const challenge=[...root.querySelectorAll("input[type=password],iframe[src*=captcha],iframe[src*=challenge]")].some(visible)||/^(?:inicia sesi[oó]n|sign in|verifica tu identidad|verify your identity|security verification)$/im.test(lines.join("\n"));
  const success=lines.find(confirmedLine);
  if(challenge){phase="human_intervention";unsupported.push("login_or_verification");}
  else if(success&&controls.filter(e=>!["hidden","button","submit"].includes(e.type)&&visible(e)).length===0){phase="confirmation";evidence={kind:"dialog_confirmation",message:success,caption};}
  else if(!app){const busy=root.getAttribute("aria-busy")==="true"||[...root.querySelectorAll('[aria-busy=true],[role=progressbar]')].some(visible);
   phase=busy||!caption?"application_loading":"unrecognized_dialog";
   if(phase==="unrecognized_dialog")unsupported.push("dialog_identity_not_verified");
  }
  else{
   phase="application_dialog";
   if(job.platform==="linkedin"){
    const parts=title.split("|").map(tidy),company=parts.length>=3?parts[1]:"";
    const match=caption.match(/^(?:aplicar a|apply to|postular a)\s+(.+)$/i);
    if(company&&match&&norm(company)!==norm(match[1])){phase="application_identity_mismatch";unsupported.push("dialog_company_mismatch");}
   }
   reviewLines=lines.slice(0,250).map(x=>x.slice(0,1950));
   const selected=[...root.querySelectorAll("input[type=file]")].flatMap(x=>[...(x.files||[])].map(f=>f.name));
   const finalReview=headings.some(x=>/^(?:revisa tu solicitud|review your application|review application)$/i.test(tidy(x)));
   const uploadedNames=[...new Set(selected)].filter(x=>/\.(?:pdf|docx?|rtf)$/i.test(x));
   const cv=job.platform==="linkedin"?cvEvidence(root,job,finalReview,uploadedNames):{names:uploadedNames,evidence:null};
   cvNames=cv.names;cvProof=cv.evidence;
   const groups=new Set(),seen=new Set();
   for(const e of controls){
    if(job.platform==="linkedin"&&cvProof?.stage==="selection"&&(cvProof.options||[]).some(c=>c.key&&document.querySelector(c.key)===e))continue;
    if(e.disabled||e.getAttribute("aria-disabled")==="true")continue;
    let type=(e.getAttribute("type")||e.getAttribute("role")||e.localName).toLowerCase();
    if(["button","submit","reset","hidden","image"].includes(type))continue;
    if(type==="radio"){
     const g=e.closest('fieldset,[role=radiogroup]');if(!g||!root.contains(g)||!visible(g)){if(visible(e))unsupported.push("ungrouped_radio");continue;}
     if(groups.has(g))continue;groups.add(g);
     const question=named(g)||tidy(g.querySelector("legend")?.textContent)||named(e)||label(e);
     const list=[...g.querySelectorAll('input[type=radio],[role=radio]')].filter(x=>x.closest('fieldset,[role=radiogroup]')===g);
     const choices=list.map(x=>{
      const explicit=tidy([...(x.labels||[])].filter(visible).map(l=>l.textContent).join(" "));
      const v=tidy(x.value||x.getAttribute("aria-label")||"");
      const surrounding=tidy(x.parentElement?.parentElement?.innerText);
      const name=explicit||(/^(?:yes|no|sí|si|true|false)$/i.test(v)?v:"")||(/^(?:yes|no|sí|si)$/i.test(surrounding)?surrounding:"")||tidy(x.getAttribute("aria-label"));
      return {label:name.slice(0,160),selector:selector(x),checked:x.checked===true||x.getAttribute("aria-checked")==="true"};
     });
     const k=selector(g);if(!k||!question||!choices.length||choices.some(x=>!x.label||!x.selector)||new Set(choices.map(x=>norm(x.label))).size!==choices.length){unsupported.push("unmapped_radio_group");continue;}
     const protectedField=blocked.test(question);
     fields.push({key:k,question:question.slice(0,1000),type:"radio",required:true,filled:choices.filter(x=>x.checked).length===1,protected:protectedField,choices});continue;
    }
    // Invisible native checkbox labels need explicit review rather than accidental consent.
    if(type==="checkbox"&&!visible(e)&&!(e.labels&&[...e.labels].some(visible))&&!visible(e.parentElement))continue;
    if(type!=="checkbox"&&!visible(e))continue;
    const k=selector(e);if(!k||seen.has(k)){unsupported.push("ambiguous_field");continue;}seen.add(k);
    const question=label(e)||tidy(e.closest("fieldset")?.querySelector("legend")?.textContent)||(isCt?ctQuestion(e,root):"");
    const protectedField=blocked.test(question+" "+e.id+" "+e.name+" "+type+" "+e.getAttribute("autocomplete"));
    if(type==="file"||type==="checkbox"||type==="combobox"){fields.push({key:k,question:question.slice(0,1000)||type,type,required:!!e.required||e.getAttribute("aria-required")==="true",filled:type==="file"?!!e.files?.length:type==="checkbox"?e.checked===true||e.getAttribute("aria-checked")==="true":false,protected:true,choices:[]});continue;}
    if(!question){unsupported.push("unnamed_input");continue;}
    const fmt=e instanceof HTMLSelectElement?"select":numericAnswer(question,e)?"numeric":e instanceof HTMLTextAreaElement?"textarea":"text";
    const choices=fmt==="select"?[...e.options].filter(o=>!o.disabled&&String(o.value).trim()).map(o=>({label:tidy(o.text),value:o.value})): [];
    const value=tidy(e.isContentEditable?e.textContent:e.value);const filled=Boolean(value)&&(fmt!=="numeric"||/^\d+(?:[.,]\d+)?$/.test(value))&&(!e.validity||e.validity.valid);
    const ctRequired=isCt&&/^KillerQuestions(?:_|\[)/i.test(e.id+" "+e.name.trim())&&!/\b(?:opcional|optional)\b/i.test(question);
    fields.push({key:k,question:question.slice(0,1000),type:fmt,required:ctRequired||!!e.required||e.getAttribute("aria-required")==="true",filled,protected:protectedField,choices});
   }
   for(const e of root.querySelectorAll('button,[role=button],input[type=submit],#btnKiller')){
    if(!visible(e)||e.disabled||e.getAttribute("aria-disabled")==="true")continue;
    const l=actionLabel(e),k=selector(e),ctFinal=isCt&&e.id==="btnKiller"&&l==="enviar mi cv";if(k&&(ctFinal||!isCt&&(nextLabel(l)||finalLabel(l))))buttons.push({key:k,label:l,kind:ctFinal||finalLabel(l)?"submit":"next"});
   }
   if(isCt){
    // Textareas do not expose their live values through innerText.
    reviewLines=fields.flatMap(f=>{const e=document.querySelector(f.key);const value=f.type==="radio"?f.choices.find(x=>x.checked)?.label:f.type==="select"?e?.options?.[e.selectedIndex]?.text:e?.value;return f.filled&&!f.protected?[f.question,tidy(value)]:[];});
   }
  }
 }else{
  // Evidence must be confined to the primary job detail, never a list of other jobs.
  const cards=[...document.querySelectorAll('.jobs-unified-top-card,.job-details-jobs-unified-top-card__container--two-pane,[data-view-name="job-details-top-card"],#jobsearch-ViewJobButtons-container,.jobsearch-JobInfoHeader-title-container')].filter(visible);
  for(const c of cards){const line=String(c.innerText||"").split(/\n/).map(tidy).find(confirmedLine);if(line){evidence={kind:"job_detail_applied",message:line};break;}}
  if(!evidence&&job.platform==="linkedin"){
   // The current search-results layout displays a separate application-status panel.
   const titleRole=tidy(title.split("|")[0]),links=[...document.querySelectorAll('main a[href*="/jobs/view/"]')].filter(visible).filter(a=>{
    try{const u=new URL(a.href);return u.origin===location.origin&&u.pathname.match(/^\/jobs\/view\/(\d+)\/?$/)?.[1]===job.id&&norm(a.innerText)===norm(titleRole);}catch{return false;}
   });
   const statusHeads=[...document.querySelectorAll("main h2,main h3")].filter(visible).filter(e=>/^(estado de la solicitud|application status)$/i.test(tidy(e.innerText)));
   if(links.length===1&&statusHeads.length===1){
    const panel=statusHeads[0].parentElement?.parentElement;
    const lines=String(panel?.innerText||"").split(/\n/).map(tidy).filter(Boolean);
    if(lines.length<=8&&lines.some(confirmedLine))evidence={kind:"job_detail_applied",message:lines.find(confirmedLine),source:"exact_current_job_status_panel"};
   }
  }
 }
 if(job.platform==="computrabajo"&&ctQuestionnaire()&&!root)phase="application_loading";
 if(phase==="application_dialog"&&(!buttons.length||root?.getAttribute("aria-busy")==="true"))phase="application_loading";
 if(fields.length>100)throw Error("career_field_limit");
 const signature=JSON.stringify([job.key,phase,fields.map(f=>[f.key,f.question,f.type,f.required,f.choices.map(c=>[c.label,c.selector??c.value])]),buttons.map(b=>[b.key,b.kind])]);
 return {job,phase,title,dialogCaption,fields,buttons,unsupported,signature,evidence,cvNames,cvProof,route:job.platform==="computrabajo"&&ctQuestionnaire()?"candidate/kq":"job_detail_or_modal",reviewLines:buttons.some(b=>b.kind==="submit")?reviewLines:[]};
}
function reviewMaterial(s){return JSON.stringify([s.job.key,s.signature,s.fields.map(f=>{const el=document.querySelector(f.key);const val=f.type==="radio"?null:f.type==="file"?[...(el?.files||[])].map(x=>[x.name,x.size,x.lastModified]):f.type==="checkbox"?el?.checked??el?.getAttribute("aria-checked"):el?.isContentEditable?el.textContent:el?.value;return [f.question,f.filled,f.choices.map(c=>[c.label,c.checked??null]),val??null];}),s.reviewLines,s.cvNames,s.cvProof]);}
async function fingerprint(s){const raw=reviewMaterial(s);const digest=await crypto.subtle.digest("SHA-256",new TextEncoder().encode(raw));if(reviewMaterial(scan())!==raw)throw Error("career_review_changed_during_hash");return [...new Uint8Array(digest)].map(b=>b.toString(16).padStart(2,"0")).join("");}
async function stableScan(opts={}){
 let prev="",count=0,s;const until=Date.now()+(opts.expectApplication?6500:3500);
 do{
  s=scan();
  if(opts.expectedJobKey&&s.job.key!==opts.expectedJobKey)throw Error("career_expected_job_changed");
  count=s.signature===prev?count+1:1;prev=s.signature;
  const waiting=s.phase==="application_loading"||(opts.expectApplication&&s.phase==="job_detail"&&!s.evidence);
  if(!waiting&&count>=3&&document.readyState!=="loading"){
   try{return {...s,reviewFingerprint:await fingerprint(s),stable:true};}
   catch(e){if(String(e?.message||e)!=="career_review_changed_during_hash")throw e;count=0;prev="";}
  }
  await new Promise(r=>setTimeout(r,180));
 }while(Date.now()<until);
 if(s?.phase==="job_detail"&&opts.expectApplication)return {...s,phase:"application_not_open",stable:true,reason:"no_application_dialog_after_wait"};
 if(s?.phase==="application_loading")return {...s,stable:false,reason:"application_still_rendering"};
 throw Error("career_unstable_form");
}
async function selectLatestCv(payload){
 const s=scan(),p=s.cvProof;
 if(s.job.key!==payload.job_key||s.signature!==payload.signature||s.phase!=="application_dialog"||p?.stage!=="selection"||!p.latest?.key)throw Error("career_latest_cv_selection_not_unique");
 if(p.latestVerified)return {selected:true,alreadySelected:true,submitted:false};
 const root=selectedRoot(s.job),e=document.querySelector(p.latest.key);
 if(!e||!root?.contains(e)||!e.matches('input[type=radio],[role=radio]'))throw Error("career_latest_cv_control_missing");
 const labels=[...(e.labels||[])].filter(visible);
 if(visible(e))e.click();else if(labels.length===1)labels[0].click();else throw Error("career_latest_cv_control_not_visible");
 const after=await stableScan({expectApplication:true,expectedJobKey:s.job.key});
 if(after.cvProof?.latestVerified!==true)throw Error("career_latest_cv_selection_unverified");
 return {selected:true,cv:after.cvProof.latest.name,submitted:false};
}
async function fill(payload){
 const before=scan();if(before.job.key!==payload.job_key||before.signature!==payload.signature||before.phase!=="application_dialog")throw Error("career_stale_section");
 if(!Array.isArray(payload.answers)||payload.answers.length<1||payload.answers.length>35)throw Error("career_batch_limit");
 const seen=new Set(),results=[];
 for(const a of payload.answers){
  if(seen.has(a.key))throw Error("career_duplicate_answer");seen.add(a.key);
  const original=before.fields.find(x=>x.key===a.key);if(!original||original.protected||original.filled||!["radio","select","text","textarea","numeric"].includes(original.type))throw Error("career_field_not_eligible");
  const fresh=()=>{const s=scan();if(s.job.key!==before.job.key||s.phase!==before.phase)throw Error("career_section_changed");const matches=s.fields.filter(x=>norm(x.question)===norm(original.question)&&x.type===original.type&&!x.protected);if(matches.length!==1)throw Error("career_question_ambiguous");return matches[0];};
  const f=fresh();
  if(typeof a.value!=="string"||!a.value.trim()||a.value.length>1950)throw Error("career_invalid_answer");
  const el=document.querySelector(f.key);if(!el)throw Error("career_field_gone");
  let verify;
  if(f.type==="radio"){
   const opt=f.choices.filter(x=>norm(x.label)===norm(a.value));if(opt.length!==1)throw Error("career_choice_not_unique");
   const target=document.querySelector(opt[0].selector);if(!target||!el.contains(target))throw Error("career_option_gone");
   const labels=[...(target.labels||[])].filter(visible);if(!visible(target)&&labels.length===1)labels[0].click();else if(visible(target))target.click();else throw Error("career_hidden_option_no_visible_label");verify=()=>{const opts=fresh().choices.filter(x=>norm(x.label)===norm(a.value));return opts.length===1&&opts[0].checked===true;};
  }else if(f.type==="select"){
   const opt=f.choices.filter(x=>norm(x.label)===norm(a.value));if(opt.length!==1)throw Error("career_choice_not_unique");
   const set=Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype,"value").set;set.call(el,opt[0].value);
   el.dispatchEvent(new Event("input",{bubbles:true}));el.dispatchEvent(new Event("change",{bubbles:true}));verify=()=>{const live=document.querySelector(fresh().key);return !!live&&norm(live.options?.[live.selectedIndex]?.text)===norm(a.value);};
  }else{
   if(f.type==="numeric"&&!/^-?\d+(?:[.,]\d+)?$/.test(a.value))throw Error("career_numeric_required");
   if(el.isContentEditable){el.textContent=a.value;verify=()=>document.querySelector(fresh().key)?.textContent===a.value;}
   else{const proto=el instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;Object.getOwnPropertyDescriptor(proto,"value").set.call(el,a.value);verify=()=>document.querySelector(fresh().key)?.value===a.value;}
   el.dispatchEvent(new InputEvent("input",{bubbles:true,inputType:"insertText",data:a.value}));el.dispatchEvent(new Event("change",{bubbles:true}));
  }
  let ok=verify();for(let n=0;!ok&&n<8;n++){await new Promise(r=>setTimeout(r,100));ok=verify();}
  results.push({key:original.key,verified:ok});if(!ok)break;
 }
 const after=scan();return {results,after,submitted:false};
}
async function action(payload){
 const s=scan();if(s.job.key!==payload.job_key||s.signature!==payload.signature||s.phase!=="application_dialog")throw Error("career_stale_section");
 if(s.cvProof?.stage==="selection"&&s.cvProof.latestVerified!==true)throw Error("career_latest_cv_not_verified");
 if(s.unsupported.length||s.fields.some(f=>!f.filled&&(f.required||f.type==="radio")))throw Error("career_incomplete_section");
 const matching=s.buttons.filter(b=>b.kind===payload.kind&&b.key===payload.key);
 if(matching.length!==1)throw Error("career_action_not_unique");
 if(payload.kind==="submit"&&s.job.platform==="linkedin"&&s.cvProof?.latestVerified!==true)throw Error("career_latest_cv_not_verified");
 if(payload.kind==="submit"&&(payload.explicit_review!==true||typeof payload.review_fingerprint!=="string"||await fingerprint(s)!==payload.review_fingerprint))throw Error("career_submit_review_changed_or_missing");
 const el=document.querySelector(matching[0].key);if(!el||!visible(el))throw Error("career_action_missing");
 el.click();return {clicked:true,job_key:s.job.key,kind:payload.kind,submitted:false,verification_required:true};
}
globalThis.__daikiCareerDOMV10={scan,stableScan,fill,action,identity,selectLatestCv,cvPolicyVersion:2};
})();
