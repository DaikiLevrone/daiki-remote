/* Daiki Chrome Bridge v0.6 - group-verified form-focused, low-latency DOM operations.
   No automatic answers, submit clicks, passwords or CAPTCHAs. */
(() => {
  if (globalThis.__daikiFastFormsV11) return;
  const MAX_FIELDS = 100;
  const MAX_BATCH = 35;
  const MAX_ANSWER = 5000;
  const blocked = /password|passphrase|passwd|captcha|recaptcha|hcaptcha|otp|two.factor|2fa|verification.code|security.code|one.time|secret|token|cvv|credit.card/i;
  const isElement = el => el && el.nodeType === Node.ELEMENT_NODE;
  const isVisible = el => {
    if (!isElement(el)) return false;
    const rect = el.getBoundingClientRect();
    if (!rect.width || !rect.height) return false;
    const style = getComputedStyle(el);
    return style.display !== "none" && style.visibility !== "hidden"
      && style.opacity !== "0";
  };
  const linkedLabels = el => {
    if (!(el instanceof HTMLInputElement) || !["radio","checkbox"].includes(el.type)) return [];
    return [...(el.labels||[])].filter(isVisible);
  };
  const controlVisible = el => isVisible(el) || linkedLabels(el).length>0;
  const disabled = el => el.disabled || el.getAttribute("aria-disabled")==="true" || !!el.closest("fieldset[disabled],[aria-disabled=true]");
  const ctQuestionnaire=()=>location.protocol==="https:"&&location.hostname==="candidato.pe.computrabajo.com"&&/^\/candidate\/kq\/?$/i.test(location.pathname)&&new URLSearchParams(location.search).getAll("oi").length===1&&/^[a-f0-9]{32}$/i.test(new URLSearchParams(location.search).get("oi")||"");
  const rootScope = () => {
    if(ctQuestionnaire()){const b=document.querySelectorAll("#btnKiller"),f=b.length===1?b[0].closest("form"):null;if(!f||!isVisible(f)||!/^enviar mi cv$/i.test(clean(b[0].value||b[0].innerText))||!f.querySelector("[id^=KillerQuestions_]"))throw Error("computrabajo_questionnaire_loading");return f;}
    const dialogs=[...document.querySelectorAll('dialog,[role="dialog"],[aria-modal="true"]')].filter(e=>{
      if(e.closest('[hidden],[inert],[aria-hidden="true"]'))return false;
      const s=getComputedStyle(e);if(s.display==="none"||s.visibility==="hidden")return false;
      return isVisible(e)||[...e.querySelectorAll('h1,h2,h3,[role=heading],button,input,select,textarea,[role=button]')].some(isVisible);
    });
    const roots=dialogs.filter(x=>!dialogs.some(y=>y!==x&&y.contains(x)));
    if(roots.length>1)throw Error("ambiguous_visible_dialogs");
    return roots[0]||document;
  };
  const ariaName=el=>clean(el?.getAttribute("aria-label")||String(el?.getAttribute("aria-labelledby")||"").split(/\s+/).map(id=>document.getElementById(id)?.textContent||"").join(" "),420);
  const norm=v=>clean(v,5000).normalize("NFKC").toLowerCase();
  function optionLabel(el){
    const text=clean([...(el.labels||[])].map(x=>x.textContent).join(" "),160);
    const aria=ariaName(el),value=clean(el.value||el.getAttribute("data-value"),160);
    const near=clean(el.parentElement?.parentElement?.innerText,160);
    // Some LinkedIn labels are CSS-drawn and empty: prefer an explicit option value.
    return text||(/^(?:yes|no|sí|si|true|false)$/i.test(value)?value:"")||(/^(?:yes|no|sí|si)$/i.test(near)?near:"")||aria||value;
  }
  const clean = (value, limit = 320) => String(value || "").replace(/\s+/g, " ").trim().slice(0, limit);
  function uniqueSelector(el) {
    if (!isElement(el)) return "";
    if (el.id && document.querySelectorAll("#" + CSS.escape(el.id)).length === 1)
      return "#" + CSS.escape(el.id);
    const tag = el.localName;
    if (el.getAttribute("name")) {
      const name = el.getAttribute("name");
      const selector = tag + '[name="' + CSS.escape(name) + '"]';
      if (document.querySelectorAll(selector).length === 1) return selector;
    }
    let cur = el;
    let parts = [];
    while (cur && cur !== document.body && parts.length < 8) {
      if (cur.id && document.querySelectorAll("#" + CSS.escape(cur.id)).length === 1) {
        parts.unshift("#" + CSS.escape(cur.id));break;
      }
      const siblings = cur.parentElement
        ? Array.from(cur.parentElement.children).filter(n => n.localName === cur.localName)
        : [];
      const pos = siblings.indexOf(cur) + 1;
      parts.unshift(cur.localName + (siblings.length > 1 ? ":nth-of-type(" + pos + ")" : ""));
      cur = cur.parentElement;
    }
    return parts.join(" > ");
  }
  function labelFor(el) {
    if (el.labels?.length) {
      const txt = clean([...el.labels].map(x => x.innerText).join(" "), 260);
      if (txt) return txt;
    }
    const aria = el.getAttribute("aria-label");
    if (aria) return clean(aria, 260);
    const ids = el.getAttribute("aria-labelledby");
    if (ids) {
      const txt = clean(ids.split(/\s+/).map(id=>document.getElementById(id)?.innerText).join(" "),260);
      if (txt) return txt;
    }
    const fieldset = el.closest("fieldset");
    const legend = fieldset?.querySelector("legend");
    if (legend && clean(legend.innerText)) return clean(legend.innerText);
    const nearLabel = el.closest("label") || el.parentElement?.querySelector("label");
    if (nearLabel) {
      const txt = clean(nearLabel.innerText,260);
      if (txt) return txt;
    }
    const wrapper = el.closest('[role="group"],.form-group,.form-field,.field,.question,.pregunta,yt-formatted-string') || el.parentElement;
    const hint = wrapper ? clean(wrapper.innerText,260) : "";
    return hint || clean(el.getAttribute("placeholder") || "", 260);
  }
  function questionFor(el) {
    const fieldset = el.closest("fieldset,[role=radiogroup],[role=group],.form-group,.form-field,.question,.pregunta");
    const type=(el.getAttribute("type")||el.getAttribute("role")||"").toLowerCase();
    if(type==="radio"&&fieldset){
      const q=ariaName(fieldset)||clean(fieldset.querySelector("legend")?.textContent,420)||ariaName(el);
      if(q)return q;
    }
    if (fieldset) {
      const txt = clean(fieldset.innerText,420);
      if (txt) return txt;
    }
    return labelFor(el);
  }
  const checkedState=el=>el instanceof HTMLInputElement && ["radio","checkbox"].includes(el.type)?el.checked:el.getAttribute("aria-checked")==="true";
  function radioGroup(el){
    if(el instanceof HTMLInputElement&&el.type==="radio"&&el.name)
      return Array.from(document.querySelectorAll('input[type="radio"]')).filter(x=>x.name===el.name&&x.form===el.form);
    const group=el.closest('[role="radiogroup"],fieldset');
    return group?Array.from(group.querySelectorAll('[role="radio"],input[type="radio"]')).filter(x=>x.closest('[role="radiogroup"],fieldset')===group):[el];
  }
  function requiredField(el,type){
    const required=x=>!!x.required||x.getAttribute("aria-required")==="true";
    if(required(el))return true;
    if(ctQuestionnaire()&&/^KillerQuestions(?:_|\[)/i.test(el.id+" "+el.name)&&!/\b(?:opcional|optional)\b/i.test(questionFor(el)))return true;
    if(type!=="radio")return false;
    const group=el.closest('[role="radiogroup"],fieldset');
    if(group?.getAttribute("aria-required")==="true"||radioGroup(el).some(required))return true;
    // Conservatively require unmarked radio questions inside a LinkedIn application modal,
    // unless the question explicitly says optional. Not a rule for every website.
    const dlg=el.closest('dialog,[role="dialog"],[aria-modal="true"]');
    const title=ariaName(dlg)||clean(dlg?.querySelector("h1,h2,h3,[role=heading]")?.textContent,220);
    const linked=/^(?:www\.|pe\.)?linkedin\.com$/i.test(location.hostname);
    return !!(linked&&dlg&&/^(?:aplicar a|apply to|postular a|apply for|solicitar)/i.test(title)&&!/(?:opcional|optional)/i.test(questionFor(el)));

  }
function numericAnswer(q,e){const n=String(q||"").normalize("NFD").replace(/[\u0300-\u036f]/g,"").toLowerCase().trim();return !!(e&&(/^(?:number|range)$/.test(e.type)||/^(?:numeric|decimal)$/.test(e.getAttribute("inputmode")||"")))||/^(?:[Â¿?\s]*(?:cuantos?|cuantas?|how many)\s+(?:anos|meses|years|months)|[Â¿?\s]*(?:cual es (?:tu|su) )?(?:expectativa salarial|pretension salarial|sueldo pretendido|salario esperado|remuneracion pretendida|expectativa de subvencion)|[Â¿?\s]*(?:years|months) of experience)/i.test(n);}
  function fieldHasValue(el,type){
    if(type==="radio")return radioGroup(el).filter(checkedState).length===1;
    if(type==="checkbox")return checkedState(el);
    if(el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement||el instanceof HTMLSelectElement)
      return Boolean(String(el.value||"").trim())&&(!numericAnswer(questionFor(el),el)||/^\d+(?:[.,]\d+)?$/.test(String(el.value).trim()))&&(!el.validity||el.validity.valid);
    if(type==="combobox")return Boolean(String(el.value||el.getAttribute("aria-valuetext")||"").trim());
    return Boolean(clean(el.innerText));
  }
  function scan() {
    const start=performance.now();
    const scope=rootScope();
    const candidates=Array.from(scope.querySelectorAll(
      "input:not([type=hidden]), textarea, select, [contenteditable=true], [role=combobox], [role=radio], [role=checkbox]"
    )).slice(0,350);
    const fields=[],missingGroups=new Set(),missingRequired=[];
    for(const el of candidates) {
      if(fields.length>=MAX_FIELDS)break;
      if(!controlVisible(el)||disabled(el))continue;
      if(el.closest('#__daiki_remote_visual_indicator_v2__'))continue;
      const tag=el.localName;
      const type=(el.getAttribute("type")||el.getAttribute("role")||tag).toLowerCase();
      const name=el.getAttribute("name")||"";
      if(blocked.test(name+" "+el.id+" "+type+" "+el.getAttribute("autocomplete")))continue;
      const selector=uniqueSelector(el);
      if(!selector) continue;
      const options = el instanceof HTMLSelectElement
        ? Array.from(el.options).slice(0,45).map(x=>({value:x.value,label:clean(x.text,120)}))
        : undefined;
      const label=labelFor(el);
      if(["button","submit","reset","hidden","image"].includes(type))continue;
      const entry={
        selector, tag, type, name,
        required:requiredField(el,type),
        label, question:questionFor(el), answerKind:(!["radio","checkbox","select"].includes(type)&&numericAnswer(questionFor(el),el))?"numeric":type,
        placeholder:clean(el.getAttribute("placeholder"),100),
        hasValue:fieldHasValue(el,type),
      };
      if(options)entry.options=options;
      if(["checkbox","radio"].includes(type)){
        entry.checked=checkedState(el);
        entry.controlVisible=isVisible(el);
        entry.visibleLabelSelector=linkedLabels(el).length===1?uniqueSelector(linkedLabels(el)[0]):null;
        entry.optionLabel=optionLabel(el);
        if(type==="radio"){
          const group=el.closest('[role="radiogroup"],fieldset');
          entry.groupId=group?uniqueSelector(group):uniqueSelector(radioGroup(el)[0]);
          entry.groupOptions=radioGroup(el).filter(x=>controlVisible(x)&&!disabled(x)).map(x=>({selector:uniqueSelector(x),label:optionLabel(x),checked:checkedState(x)}));
        }
      }
      fields.push(entry);
      if(entry.required&&!entry.hasValue){
        const key=type==="radio"?(radioGroup(el)[0]||el):el;
        if(!missingGroups.has(key)){missingGroups.add(key);missingRequired.push({selector:entry.selector,label:entry.label,type:entry.type});}
      }
    }
    const buttons=Array.from(scope.querySelectorAll("button,[role=button],[role=option],input[type=submit]"))
      .filter(isVisible).slice(0,80)
      .map(el=>({selector:uniqueSelector(el),text:clean(el.innerText||el.value||el.getAttribute("aria-label"),120)}))
      .filter(x=>x.selector && x.text);
    const heading=Array.from(scope.querySelectorAll("h1,h2,h3,[role=heading]"))
      .filter(isVisible).slice(0,10).map(x=>clean(x.innerText,180));
    return {
      title:document.title,url:location.href,
      headings:heading,fields,buttons,
      inspected:candidates.length, scope:scope===document?"document":"dialog", truncated:candidates.length>=350||fields.length>=MAX_FIELDS,
      missingRequired,
      elapsedMs:Math.round(performance.now()-start),
      submitted:false
    };
  }
  async function stableScan(){
    const deadline=Date.now()+3600;
    let last="",stable=0;
    do{
      const s=scan();
      const scope=rootScope(),busy=scope.querySelector?.('[aria-busy=true]');
      const signature=JSON.stringify([s.url,s.scope,s.headings,s.fields.map(f=>[f.selector,f.question,f.type,f.required,f.groupId,f.optionLabel]),s.buttons]);
      stable=signature===last?stable+1:1;last=signature;
      if(document.readyState!=="loading"&&(!busy||!isVisible(busy))&&stable>=3)return {...s,stable:true};
      await new Promise(r=>setTimeout(r,160));
    }while(Date.now()<deadline);
    return {...scan(),stable:false};
  }
  async function fill(items,opts={}) {
    const start=performance.now();
    if(!Array.isArray(items)||items.length>MAX_BATCH)
      throw Error("fill_batch requires at most 35 field objects");
    const results=[];
    for(let i=0;i<items.length;i++) {
      const item=items[i]||{};
      const selector=String(item.selector||"").slice(0,500);
      const incoming=item.value;
      if(!selector||!(typeof incoming==="string" || typeof incoming==="boolean" || typeof incoming==="number")) {
        results.push({index:i,ok:false,error:"Missing selector/value"});continue;
      }
      const value=String(incoming);
      if(value.length>MAX_ANSWER){results.push({index:i,ok:false,error:"Answer too long"});continue;}
      try {
        if(opts.deadline&&Date.now()>=opts.deadline)throw Error('semantic_budget_exhausted');
        const matches=document.querySelectorAll(selector);
        if(matches.length!==1)throw Error("Selector must identify exactly one field");
        let el=matches[0];
        if(el instanceof HTMLLabelElement&&el.control&&isVisible(el))el=el.control;
        if(!controlVisible(el)||disabled(el))throw Error("Field not found, hidden or disabled");
        const scope=rootScope();if(scope!==document&&!scope.contains(el))throw Error("Outside active dialog");
        if(["radio","checkbox"].includes(el.type||el.getAttribute("role"))&&typeof incoming==="string"&&!/^(true|false|0|1)$/i.test(incoming)){
          const typ=el.type||el.getAttribute("role");
          if(typ==="radio"){
            const opts=radioGroup(el).filter(x=>norm(optionLabel(x))===norm(incoming)&&controlVisible(x)&&!disabled(x));
            if(opts.length!==1)throw Error("Option label missing or ambiguous");el=opts[0];
          }else if(norm(optionLabel(el))!==norm(incoming))throw Error("Checkbox label mismatch");
        }
        const tag=el.localName;
        const type=(el.getAttribute("type")||el.getAttribute("role")||"").toLowerCase();
        if(blocked.test((el.id||"")+" "+(el.name||"")+" "+type+" "+(el.getAttribute("autocomplete")||""))
          ||["file","hidden","password","submit","button"].includes(type))
          throw Error("Protected or noneditable field");
        if((el instanceof HTMLInputElement&&["checkbox","radio"].includes(el.type)) || ["checkbox","radio"].includes(type)) {
          const checked = incoming===true||incoming==="true"||incoming===1||incoming==="1"||(typeof incoming==="string"&&!/^(true|false|0|1)$/i.test(incoming));
          if(type==="radio"&&!checked&&checkedState(el))throw Error("Radio deselection requires choosing another option");
          if(el instanceof HTMLInputElement) {
            if(checkedState(el)!==checked){
              const labels=linkedLabels(el);
              if(!isVisible(el)&&labels.length===1)labels[0].click();
              else if(isVisible(el))el.click();
              else throw Error("Hidden control has no unique visible label");
            }
          } else {
            if(checked && el.getAttribute("aria-checked")!=="true") el.click();
            else if(!checked&&el.getAttribute("aria-checked")==="true" &&type==="checkbox")el.click();
          }
        } else if(el instanceof HTMLSelectElement) {
          const found=Array.from(el.options).find(o=>o.value===value||clean(o.label).toLowerCase()===value.toLowerCase());
          if(!found)throw Error("Option not found");
          el.value=found.value;
          el.dispatchEvent(new Event("input",{bubbles:true}));
          el.dispatchEvent(new Event("change",{bubbles:true}));
        } else if(el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement) {
          if(numericAnswer(questionFor(el),el)&&!/^\d+(?:[.,]\d+)?$/.test(value.trim()))throw Error("numeric_answer_required");
          const proto=el instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
          const setter=Object.getOwnPropertyDescriptor(proto,"value")?.set;
          if(!setter)throw Error("Input setter not available");
          setter.call(el,value);
          el.dispatchEvent(new InputEvent("input",{bubbles:true,inputType:"insertText",data:value}));
          el.dispatchEvent(new Event("change",{bubbles:true}));
        } else if(el.isContentEditable) {
          el.textContent=value;
          el.dispatchEvent(new InputEvent("input",{bubbles:true,inputType:"insertText",data:value}));
          el.dispatchEvent(new Event("change",{bubbles:true}));
        } else throw Error("Not an editable form field");
        let verified=false;
        if(["checkbox","radio"].includes(type)){
          const expected=incoming===true||incoming==="true"||incoming===1||incoming==="1"||(typeof incoming==="string"&&!/^(true|false|0|1)$/i.test(incoming));
          // Observe actual framework state, including background-tab timer throttling.
          const check=()=>{
            if(opts.verify){try{return opts.verify();}catch{return false;}}
            const resolved=uniqueSelector(el),nodes=resolved?document.querySelectorAll(resolved):[],current=nodes.length===1?nodes[0]:null;
            return !!current&&current.isConnected&&checkedState(current)===expected&&
              (type!=="radio"||!expected||radioGroup(current).filter(checkedState).length===1);
          };
          verified=check();
          if(!verified)verified=await new Promise(resolve=>{
            let observer,timer,interval,done=false;
            const finish=value=>{if(done)return;done=true;observer?.disconnect();clearTimeout(timer);clearInterval(interval);resolve(value);};
            const probe=()=>{if(check())finish(true);};
            observer=new MutationObserver(probe);
            observer.observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:["aria-checked","checked"]});
            timer=setTimeout(()=>finish(check()),opts.verify?Math.max(0,Math.min(750,(opts.deadline||Infinity)-Date.now())):2400);
            interval=setInterval(probe,100);
            probe();
          });
        }else if(el instanceof HTMLSelectElement){
          const selected=el.options[el.selectedIndex];
          verified=!!selected&&(selected.value===value||clean(selected.label).toLowerCase()===value.toLowerCase());
        }else if(el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement){
          verified=String(el.value)===value;
        }else if(el.isContentEditable)verified=String(el.textContent)===value;
        if(opts.verify){try{verified=opts.verify();}catch{verified=false;}}
        if((!opts.verify&&!["radio","checkbox"].includes(type)&&!el.isConnected)||!verified)throw Error("Value not confirmed; rescan field before retry");
        results.push({index:i,ok:true,selector,resolvedSelector:uniqueSelector(el),tag,kind:type||tag,length:value.length,verified:true});
      } catch(error) {
        results.push({index:i,ok:false,selector,error:clean(error.message,200)});
      }
    }
    return {
      filled:results.filter(x=>x.ok).length,
      failed:results.filter(x=>!x.ok).length,
      results,validation:opts.skipValidation?null:{missingRequired:scan().missingRequired},elapsedMs:Math.round(performance.now()-start),
      submitted:false
    };
  }
  async function setControl(m){
    if(typeof m?.selector!=="string"||!m.selector||m.selector.length>500)throw Error("Selector required");
    const matches=document.querySelectorAll(m.selector);if(matches.length!==1)throw Error("Selector must identify exactly one field");
    let el=matches[0];if(el instanceof HTMLLabelElement&&el.control&&isVisible(el))el=el.control;
    const kind=el instanceof HTMLSelectElement?"select":(el.getAttribute("type")||el.getAttribute("role")||"").toLowerCase();
    if(!["select","radio","checkbox"].includes(kind))throw Error("Unsupported selection control");
    const value=typeof m.checked==="boolean"?m.checked:m.value;
    if(kind==="checkbox"&&typeof value!=="boolean")throw Error("Checkbox requires boolean");
    if(kind==="select"&&typeof value!=="string")throw Error("Select requires option");
    if(kind==="radio"&&!["string","boolean"].includes(typeof value))throw Error("Radio requires option or boolean");
    const r=await fill([{selector:m.selector,value}]);
    if(r.failed||r.results[0]?.verified!==true)throw Error(r.results[0]?.error||"Selection not verified");
    const selected=document.querySelector(r.results[0].resolvedSelector);
    return {selector:m.selector,resolvedSelector:r.results[0].resolvedSelector,kind,verified:true,checked:kind==="select"?undefined:checkedState(selected),value:kind==="select"?selected?.value:undefined,validation:r.validation,trustedGesture:false};
  }
  // Exact question/type/option matching on a freshly rendered form. Never clicks submit.
  async function semanticFill(m){
    const began=Date.now(),deadline=Math.min(began+18000,Number.isFinite(m.deadline)?m.deadline:Infinity);
    const allowed=/^(?:www\.|pe\.)?(?:linkedin\.com|indeed\.com|computrabajo\.com|bumeran\.com\.pe)$/i;
    if(!(allowed.test(location.hostname)||ctQuestionnaire())||location.href!==m.expected_url)throw Error("semantic_form_url_mismatch");
    if(!Array.isArray(m.answers)||m.answers.length<1||m.answers.length>35)throw Error("semantic_batch_limit");
    const initial=await stableScan();
    if(!initial.stable||initial.truncated)throw Error("semantic_scan_not_stable_or_truncated");
    const baseHead=JSON.stringify(initial.headings.map(norm));
    function match(s,a){
      if(s.url!==m.expected_url||s.scope!==initial.scope||JSON.stringify(s.headings.map(norm))!==baseHead)throw Error("semantic_section_changed");
      const exact=s.fields.filter(f=>norm(f.question)===norm(a.question)&&f.type===a.type);
      if(a.type==="radio"){
        const opt=exact.filter(f=>norm(f.optionLabel)===norm(a.option));
        if(opt.length!==1||new Set(exact.map(f=>f.groupId)).size!==1)throw Error("semantic_radio_ambiguous");
        return opt[0];
      }
      const same=a.type==="checkbox"&&a.option?exact.filter(f=>norm(f.optionLabel)===norm(a.option)):exact;
      if(same.length!==1)throw Error("semantic_field_ambiguous_or_missing");return same[0];
    }
    function verified(f,a){
      const nodes=document.querySelectorAll(f.selector);if(nodes.length!==1)return false;
      const el=nodes[0];
      if(a.type==="radio")return checkedState(el)&&radioGroup(el).filter(checkedState).length===1;
      if(a.type==="checkbox")return checkedState(el)===a.value;
      if(el instanceof HTMLSelectElement)return el.value===String(a.value)||norm(el.options[el.selectedIndex]?.label)===norm(a.value);
      if(el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement)return String(el.value)===String(a.value);
      return el.isContentEditable&&String(el.textContent)===String(a.value);
    }
    // Validate all requested mappings before any mutation.
    const seen=new Set();
    for(const a of m.answers){
      if(typeof a.question!=="string"||!a.question.trim()||a.question.length>420||!["radio","checkbox","select","text","textarea","input","number","email","tel"].includes(a.type)||blocked.test(a.question)||/captcha|contrase|contraseña|token|verificaci.n de seguridad/i.test(a.question))throw Error("semantic_invalid_question");
      if(a.type==="radio"&&(!a.option||typeof a.option!=="string"))throw Error("semantic_option_required");
      if(a.type==="checkbox"&&typeof a.value!=="boolean")throw Error("semantic_checkbox_boolean_required");
      if(a.type!=="radio"&&a.type!=="checkbox"&&typeof a.value!=="string"&&typeof a.value!=="number")throw Error("semantic_value_required");
      const f=match(initial,a),k=a.type==="radio"?f.groupId:f.selector;if(f.answerKind==="numeric"&&!/^\d+(?:[.,]\d+)?$/.test(String(a.value).trim()))throw Error("numeric_answer_required");
      if(!k||seen.has(k))throw Error("semantic_duplicate_field");seen.add(k);
    }
    const results=[];
    for(let i=0;i<m.answers.length;i++){
      const a=m.answers[i];
      try{
        if(Date.now()>=deadline-2000)throw Error("semantic_budget_exhausted");
        let f=match(scan(),a);
        if(!verified(f,a)){
          const v=a.type==="radio"?true:a.value;
          const r=await fill([{selector:f.selector,value:v}],{verify:()=>verified(match(scan(),a),a),skipValidation:true,deadline:deadline-2000});
          // Frameworks may replace IDs after the click; re-resolve by semantic identity.
          let ok=false;
          for(let n=0;n<3;n++){f=match(scan(),a);if(verified(f,a)){ok=true;break;}if(Date.now()>=deadline-1500)break;await new Promise(resolve=>setTimeout(resolve,80));}
          if(!ok)throw Error(r.results?.[0]?.error||"semantic_value_not_verified");
        }
        results.push({index:i,ok:true,verified:true});
      }catch(e){results.push({index:i,ok:false,verified:false,error:String(e.message||e).slice(0,150)});break;}
    }
    const final=await stableScan();
    let all=false;try{all=final.stable&&!final.truncated&&m.answers.every(a=>verified(match(final,a),a));}catch{}
    const confirmed=m.answers.map((a,index)=>{let ok=false;try{ok=final.stable&&!final.truncated&&verified(match(final,a),a);}catch{}return {index,ok,verified:ok};});
    const filled=confirmed.filter(x=>x.verified).length;
    return {filled,failed:m.answers.length-filled,results:confirmed,allVerified:all,stable:final.stable,missingRequired:final.missingRequired,elapsedMs:Date.now()-began,submitted:false};
  }
  globalThis.__daikiFastFormsV11={scan,stableScan,fill,setControl,semanticFill};
  globalThis.__daikiFastFormsV10=globalThis.__daikiFastFormsV11;
  globalThis.__daikiFastFormsV9=globalThis.__daikiFastFormsV11;
  globalThis.__daikiFastFormsV8=globalThis.__daikiFastFormsV11;
  globalThis.__daikiFastFormsV7=globalThis.__daikiFastFormsV11;
  globalThis.__daikiFastFormsV6=globalThis.__daikiFastFormsV7;
})();
