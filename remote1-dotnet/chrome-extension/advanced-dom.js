/* Daiki Remote Chrome Bridge advanced DOM v1 — isolated, bounded operations.
   Only acts on the explicitly selected authorized HTTP(S) tab.
   Never reads password inputs, OTP values, cookies, localStorage, or tokens. */
(() => {
  if (globalThis.__daikiAdvancedDOMV1) return;
  const MAX_SEL = 500;
  const clean = (value, cap = 180) => String(value ?? "").replace(/\s+/g, " ").trim().slice(0, cap);
  const blocked = /password|passphrase|captcha|recaptcha|hcaptcha|otp|2fa|two.factor|verification.code|secret|token|cvv|credit.card|security.code/i;
  const isVisible = el => {
    if (!el || !(el instanceof Element)) return false;
    const rect = el.getBoundingClientRect(), style = getComputedStyle(el);
    return rect.width > 0 && rect.height > 0 && style.display !== "none"
      && style.visibility !== "hidden" && style.opacity !== "0";
  };
  function assertSelector(sel) {
    if (typeof sel !== "string" || !sel || sel.length > MAX_SEL) throw Error("Selector CSS inválido");
    try { document.querySelector(sel); } catch { throw Error("Sintaxis del selector CSS inválida"); }
    return sel;
  }
  function selectorFor(el) {
    if (el.id) {
      const unique = "#" + CSS.escape(el.id);
      if (document.querySelectorAll(unique).length === 1) return unique;
    }
    let cur = el, parts = [];
    while (cur && cur !== document.body && parts.length < 10) {
      if (cur.id) {
        const unique = "#" + CSS.escape(cur.id);
        if (document.querySelectorAll(unique).length === 1) { parts.unshift(unique); break; }
      }
      let name = cur.localName;
      if (!name) break;
      const siblings = cur.parentElement ? [...cur.parentElement.children].filter(x => x.localName === name) : [];
      if (siblings.length > 1) name += ":nth-of-type(" + (siblings.indexOf(cur)+1) + ")";
      parts.unshift(name);
      cur = cur.parentElement;
    }
    return parts.join(" > ");
  }
  function describe(el) {
    const type = clean(el.getAttribute("type"), 40).toLowerCase();
    const isProtected = blocked.test([type, el.id, el.getAttribute("name"), el.getAttribute("autocomplete")].join(" "));
    const jobId=clean(el.getAttribute("data-job-id")||el.getAttribute("data-entity-urn")||"",140);
    const fastSelector=el.id?"#"+CSS.escape(el.id):
      el.hasAttribute("data-job-id")?'[data-job-id="'+CSS.escape(el.getAttribute("data-job-id"))+'"]':
      selectorFor(el);
    return {
      selector:fastSelector, tag: el.localName,
      jobId, viewName:clean(el.getAttribute("data-view-name"),100),
      role: clean(el.getAttribute("role"), 50), type,
      text: clean(el.innerText || el.textContent, 220),
      label: clean(el.getAttribute("aria-label") || el.labels?.[0]?.innerText || "", 180),
      placeholder: isProtected ? "" : clean(el.getAttribute("placeholder"), 120),
      visible: isVisible(el), disabled: !!el.disabled || el.getAttribute("aria-disabled")==="true",
      required: !!el.required || el.getAttribute("aria-required")==="true",
      protected: isProtected,
      ...(isProtected ? {} : (type==="checkbox" || type==="radio" ? {checked:!!el.checked} : {}))
    };
  }
  function domInspect(m) {
    const selector = assertSelector(m.selector || "a,button,input,textarea,select,[role=button],[role=link],[role=checkbox],[role=radio]");
    const all = [...document.querySelectorAll(selector)];
    const onlyVisible = m.visibleOnly !== false;
    const nodes = all.filter(el => !onlyVisible || isVisible(el)).slice(0,80);
    return {url:location.href,selector,matchCount:all.length,returned:nodes.length,
      elements:nodes.map(describe)};
  }
  function domLinks() {
    const anchors = [...document.querySelectorAll("a[href]")], out = [];
    for (const el of anchors) {
      if (!isVisible(el)) continue;
      let href; try { href=new URL(el.href,location.href); } catch { continue; }
      if (!["https:","http:"].includes(href.protocol)) continue;
      // Link listings can contain hundreds of DOM nodes; calculating a full unique
      // CSS ancestry for each caused severe latency in dynamic job result pages.
      // This is read-only. Exact URLs remain available for navigation/preflight.
      const id=el.id&&document.getElementById(el.id)===el?"#"+CSS.escape(el.id):"";
      out.push({text:clean(el.textContent || el.getAttribute("aria-label"),160),
        href:href.href.slice(0,1500),selector:id});
      if (out.length>=100) break;
    }
    return {url:location.href,total:anchors.length,returned:out.length,links:out};
  }
  function domTables() {
    const tables = [...document.querySelectorAll("table")].filter(isVisible);
    const out = tables.slice(0,6).map((table,index)=>({
      index,selector:selectorFor(table),caption:clean(table.querySelector("caption")?.innerText,160),
      rows:[...table.querySelectorAll("tr")].slice(0,25).map(tr =>
        [...tr.querySelectorAll("th,td")].slice(0,12).map(td=>clean(td.innerText,160)))
    }));
    return {url:location.href,total:tables.length,returned:out.length,tables:out};
  }
  function domMeta() {
    return {title:document.title,url:location.href,readyState:document.readyState,
      description:clean(document.querySelector('meta[name="description"]')?.content,320),
      headings:[...document.querySelectorAll("h1,h2,h3,h4")].filter(isVisible).slice(0,30)
        .map(x=>({level:x.localName,text:clean(x.innerText,200)})),
      forms:document.forms.length,buttons:document.querySelectorAll("button,[role=button]").length,
      links:document.links.length,iframes:document.querySelectorAll("iframe").length};
  }
  function domSearch(m) {
    const query = clean(m.query,160);
    if (!query || query.length < 2) throw Error("Consulta de búsqueda requerida");
    const haystack=String(document.body?.innerText||"").slice(0,150000);
    const source=haystack.toLocaleLowerCase(),needle=query.toLocaleLowerCase(),matches=[];
    let pos=0,count=0;
    while (pos < source.length) {
      const at=source.indexOf(needle,pos); if (at<0) break;
      count++; if (matches.length<25) matches.push({position:at,snippet:clean(haystack.slice(Math.max(0,at-90),at+query.length+150),260)});
      pos=at+needle.length;
    }
    return {url:location.href,query,matchCount:count,returned:matches.length,matches};
  }
  function domSet(m) {
    const selector=assertSelector(m.selector),el=document.querySelector(selector);
    if(!el) throw Error("Elemento no encontrado");
    if(!isVisible(el)||el.disabled||el.readOnly) throw Error("Campo no visible o deshabilitado");
    if(blocked.test([el.type,el.id,el.name,el.autocomplete].join(" ")))
      throw Error("Campo protegido: operación rechazada");
    if (el instanceof HTMLSelectElement) {
      const value=String(m.value??"");
      const option=[...el.options].find(x=>x.value===value);
      if(!option || option.disabled) throw Error("Valor no disponible en la lista");
      const setter=Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype,"value").set;
      setter.call(el,value);
      el.dispatchEvent(new Event("input",{bubbles:true}));
      el.dispatchEvent(new Event("change",{bubbles:true}));
      return {selector,kind:"select",changed:el.value===value,value:el.value,trustedGesture:false};
    }
    if (el instanceof HTMLInputElement && ["checkbox","radio"].includes(el.type)) {
      if(typeof m.checked!=="boolean") throw Error("Se requiere checked booleano");
      if(el.type==="radio" && !m.checked) throw Error("No es posible desmarcar una radio directamente");
      const setter=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"checked").set;
      setter.call(el,m.checked);
      el.dispatchEvent(new Event("input",{bubbles:true}));
      el.dispatchEvent(new Event("change",{bubbles:true}));
      return {selector,kind:el.type,checked:el.checked,trustedGesture:false};
    }
    throw Error("dom_set admite select, checkbox y radio. Para texto use chrome_type_text.");
  }
  async function domWait(m) {
    const selector=assertSelector(m.selector);
    const state=String(m.state||"visible");
    if(!["attached","visible","hidden","detached"].includes(state)) throw Error("Estado no válido");
    const timeout=Math.min(9000,Math.max(100,Math.trunc(Number(m.timeoutMs)||3000)));
    const matches=()=> {
      const el=document.querySelector(selector);
      return state==="attached" ? !!el : state==="detached" ? !el
        : state==="visible" ? !!el&&isVisible(el) : !el||!isVisible(el);
    };
    if(matches())return {matched:true,state,selector,elapsedMs:0};
    return await new Promise(resolve=>{
      const start=Date.now();
      let observer,timer;
      function finish(matched) {
        observer?.disconnect();clearTimeout(timer);
        resolve({matched,state,selector,elapsedMs:Date.now()-start});
      }
      observer=new MutationObserver(()=>{if(matches())finish(true)});
      observer.observe(document.documentElement||document,{subtree:true,childList:true,attributes:true});
      timer=setTimeout(()=>finish(matches()),timeout);
    });
  }
  async function run(m) {
    switch(m.op) {
      case "dom_inspect":return domInspect(m);
      case "dom_links":return domLinks();
      case "dom_tables":return domTables();
      case "dom_meta":return domMeta();
      case "dom_search":return domSearch(m);
      case "dom_set":return domSet(m);
      case "dom_wait":return domWait(m);
      default:throw Error("Operación DOM no reconocida");
    }
  }
  globalThis.__daikiAdvancedDOMV1={run};
})();