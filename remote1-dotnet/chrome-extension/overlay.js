/* Daiki Remote browser-visible control indicator.
   Runs in an isolated extension content-script world; no page DOM/inputs are read.
   The cursor is an animated visual overlay, not the physical Windows mouse. */
(() => {
  if (globalThis.__daikiChromeOverlayV6) return;
  globalThis.__daikiChromeOverlayV6 = true;
  const olderOverlay = document.getElementById("__daiki_remote_visual_indicator_v2__");
  if (olderOverlay) olderOverlay.remove();

  const CHANNEL = "daiki:overlay";
  const root = document.createElement("div");
  root.id = "__daiki_remote_visual_indicator_v2__";
  root.setAttribute("data-daiki-remote-overlay", "true");
  root.setAttribute("data-daiki-theme", "dark");
  function setVisualTheme(theme) {
    root.setAttribute("data-daiki-theme", ["light","contrast"].includes(theme) ? theme : "dark");
  }
  try {
    chrome.storage.local.get(["visualTheme"], settings => {
      if (!chrome.runtime.lastError) setVisualTheme(settings?.visualTheme);
    });
  } catch (_) {}
  const shadow = root.attachShadow({ mode: "closed" });
  const style = document.createElement("style");
  style.textContent = `
:host { all: initial; display: none; position: fixed; z-index: 2147483646;
  inset: 0; width: 0; height: 0; pointer-events: none;
  font-family: -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,Arial,sans-serif;
}
*, *::before, *::after { box-sizing: border-box; }
#banner { position: fixed; top: 10px; left: 50%; transform: translateX(-50%);
  display:flex; align-items:center; column-gap:10px; min-width:370px; max-width:calc(100vw - 20px);
  min-height:52px; padding:8px 10px 8px 12px;
  border-radius:15px; border:1px solid rgba(255,255,255,.2);
  color:white; background:rgba(22,27,40,.97);
  box-shadow:0 8px 40px rgba(0,0,0,.27),0 1px 0 rgba(255,255,255,.09) inset;
  pointer-events:auto; -webkit-font-smoothing:antialiased;
}
#logo { display:grid; place-items:center; flex:0 0 30px; width:30px;height:30px;
  border-radius:10px; background:#2775ed; color:#fff; font-size:12px;font-weight:800;
}
#live { position:relative; flex:0 0 8px; width:8px; height:8px;
 border-radius:100px; background:#38d39b; box-shadow:0 0 0 4px #38d39b20;
}
#live.active { background:#54aeff; box-shadow:0 0 0 4px #54aeff27; }
#info { min-width:0; flex:1; line-height:1.2; overflow:hidden; }
#headline { display:block; font-size:12px; font-weight:650; letter-spacing:.02px;
 white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
#detail { color:#b9c4d4; font-size:10.5px; margin-top:4px;
 white-space:nowrap;overflow:hidden;text-overflow:ellipsis; }
#stop { flex:0 0 auto; border:1px solid #53637a; background:#333f55;
 border-radius:9px; padding:7px 10px; color:#fff; font-size:11px;
 font-weight:650; cursor:pointer; pointer-events:auto; }
#stop:hover { background:#485773; }
#stop:focus-visible { outline:2px solid #93c5fd;outline-offset:2px; }
#cursor { position:fixed; top:0; left:0; width:145px; height:45px; opacity:0;
 transform: translate3d(32vw,42vh,0); transition:transform 420ms cubic-bezier(.23,1,.32,1),opacity 150ms linear;
 z-index: 2147483647; pointer-events:none; will-change:transform; }
#cursor.visible { opacity:1; }
#cursor svg { position:absolute; width:27px; height:32px; left:0; top:0;
 filter:drop-shadow(1px 2px 2px rgba(0,0,0,.48)); }
#cursor-label { position:absolute;top:27px; left:19px; padding:5px 7px;
 background:#2074ee; border:1px solid #fff4; border-radius:7px;
 color:white; font-size:10px; font-weight:700; white-space:nowrap;
 box-shadow:0 3px 10px #0003; }
#ring { position:absolute;left:2px;top:5px;width:17px;height:17px;
 border:2px solid #80c6ff; border-radius:50%; opacity:0; transform:scale(.15);
}
#cursor.tap #ring { animation:daiki-click .48s ease-out; }
@keyframes daiki-click {
  0% { opacity:.95; transform:scale(.2); }
  100% { opacity:0; transform:scale(2.9); }
}
@media (prefers-reduced-motion:reduce) {
 #cursor { transition:none; } #cursor.tap #ring { animation:none; }
}
@media (max-width:430px) {
 #banner { min-width:0;width:calc(100vw - 16px);top:6px;border-radius:12px; }
 #headline{font-size:11px} #detail{font-size:10px}
 #stop{font-size:10px;padding:6px 8px}
}
`;
  // DAIKI_MONOCHROME_V3: reference styles from PC Daiki Control
  style.textContent += "\n/* Daiki Setup / PC Daiki Control — monochrome floating console */\n:host {\n  width: 100vw !important;\n  height: 100vh !important;\n  pointer-events: none !important;\n  --daiki-black: #0b0b0b;\n  --daiki-white: #ffffff;\n}\n#banner {\n  top: 12px;\n  left: 50%;\n  width: 485px;\n  min-width: 0;\n  max-width: calc(100vw - 24px);\n  min-height: 59px;\n  padding: 8px 9px 8px 10px;\n  border-radius: 17px;\n  color: #101010;\n  background: linear-gradient(110deg, #ffffff 0%,#fbfbfb 74%,#f3f3f3 100%);\n  border: 1px solid rgba(8,8,8,.15);\n  box-shadow: 0 12px 32px rgba(0,0,0,.19),0 2px 6px rgba(0,0,0,.08),inset 0 1px rgba(255,255,255,.96);\n  gap: 10px;\n  backdrop-filter: blur(12px);\n  -webkit-backdrop-filter: blur(12px);\n}\n#logo {\n  width: 36px; height: 36px;flex: 0 0 36px;\n  border-radius: 11px;\n  background: #0b0b0b; color: #fff;\n  border: 1px solid #303030;\n  box-shadow: inset 0 1px #555;\n  font-family:\"Segoe UI\",sans-serif;\n  font-size: 12px;\n  font-weight: 800;\n  letter-spacing: -.04em;\n}\n#live {\n  width: 8px; height: 8px;flex: 0 0 8px;\n  background:#181818;\n  box-shadow:0 0 0 4px rgba(0,0,0,.08);\n}\n#live.active {\n  background:#111;\n  box-shadow:0 0 0 4px rgba(0,0,0,.11);\n  animation:daiki-monochrome-pulse 1.35s infinite ease-out;\n}\n@keyframes daiki-monochrome-pulse {\n  50% { box-shadow:0 0 0 7px rgba(0,0,0,.04); }\n}\n#info { line-height:1.19; min-width:0; }\n#headline {\n  color:#0b0b0b;\n  font-size:12px;\n  font-weight:720;\n  letter-spacing:-.01em;\n}\n#detail {\n  color:#5d5d5d;\n  margin-top:5px;\n  font-size:10.7px;\n}\n#stop {\n  background:#0b0b0b;\n  color:#fff;\n  border:1px solid #121212;\n  min-width:72px;\n  border-radius:10px;\n  font-size:11px;\n  font-weight:700;\n  padding:10px 11px;\n  transition: background .12s, transform .12s;\n}\n#stop:hover { background:#303030; transform:translateY(-1px); }\n#stop:active { background:#000;transform:translateY(0); }\n#stop:focus-visible { outline:2px solid #202020;outline-offset:2px; }\n#cursor {\n  z-index:2147483647;\n  width:170px;\n  height:54px;\n  transition:transform 145ms cubic-bezier(.17,.78,.35,1),\n             opacity 80ms linear;\n}\n#cursor svg { width:25px;height:30px;filter:drop-shadow(0 2px 2px rgba(0,0,0,.33)); }\n#cursor svg path { fill:#fff;stroke:#060606;stroke-width:2.5; }\n#cursor-label {\n  top:22px;left:18px;\n  border-radius:8px;\n  padding:5px 9px;\n  background:#0b0b0b;\n  color:#fff;\n  border:1px solid #474747;\n  box-shadow:0 3px 14px rgba(0,0,0,.22),inset 0 1px rgba(255,255,255,.15);\n  letter-spacing:.012em;\n  font-size:10px;\n}\n#ring {border:2px solid #242424;}\n@media(max-width:520px) {\n #banner {width:calc(100vw - 16px);max-width:calc(100vw - 16px);padding:7px 8px;}\n #logo{width:29px;height:29px;flex-basis:29px;}\n #headline{font-size:11px;}\n #detail{font-size:10px;}\n #stop{min-width:59px;padding:8px;}\n}\n@media(prefers-reduced-motion:reduce) {\n #cursor, #stop {transition:none!important;}\n #live.active {animation:none!important;}\n}\n";
  style.textContent += `
#cursor.dragging svg { transform: scale(.91); transform-origin: 3px 3px; }
#cursor.dragging #cursor-label { box-shadow:0 2px 10px rgba(0,0,0,.28); }
`;

  // DAIKI / MONOCHROME: all variants use grayscale, no colored accents.
  style.textContent += `
:host {
  --hud-bg:rgba(12,12,12,.97);--hud-border:rgba(255,255,255,.28);
  --hud-ink:#fff;--hud-muted:#bcbcbc;--hud-soft:#a9a9a9;
  --hud-inverse:#0a0a0a;--hud-accent:#fff;
  --hud-button-bg:#262626;--hud-button-border:#777;
  --hud-shadow:0 15px 45px rgba(0,0,0,.34);
}
:host([data-daiki-theme="light"]) {
  --hud-bg:rgba(255,255,255,.97);--hud-border:rgba(0,0,0,.26);
  --hud-ink:#111;--hud-muted:#444;--hud-soft:#777;
  --hud-inverse:#fff;--hud-accent:#111;
  --hud-button-bg:#e8e8e8;--hud-button-border:#9d9d9d;
  --hud-shadow:0 15px 45px rgba(0,0,0,.18);
}
:host([data-daiki-theme="contrast"]) {
  --hud-bg:#000;--hud-border:#fff;
  --hud-ink:#fff;--hud-muted:#fff;--hud-soft:#fff;
  --hud-inverse:#000;--hud-accent:#fff;
  --hud-button-bg:#000;--hud-button-border:#fff;
  --hud-shadow:0 4px 0 rgba(255,255,255,.25);
}
#banner {
  top:14px;left:50%;width:430px;min-width:0;max-width:calc(100vw - 24px);
  min-height:64px;padding:10px 11px 10px 12px;gap:11px;border-radius:14px;
  border:1px solid var(--hud-border);background:var(--hud-bg);
  color:var(--hud-ink);box-shadow:var(--hud-shadow);
  backdrop-filter:blur(16px);-webkit-backdrop-filter:blur(16px);
  transition:opacity 220ms ease,box-shadow 220ms ease;
}
#banner::before {content:"";position:absolute;top:12px;bottom:12px;left:0;width:3px;
  background:var(--hud-accent);border-radius:0 3px 3px 0}
#banner.is-idle {opacity:.92}
#logo {position:relative;display:grid;place-items:center;
  width:37px;height:37px;flex:0 0 37px;border-radius:10px;
  background:var(--hud-ink);color:var(--hud-inverse);
  border:1px solid var(--hud-border);box-shadow:none}
#logo span {font:900 23px/1 Arial,sans-serif;letter-spacing:-.12em;margin-left:-2px}
#logo i {position:absolute;right:5px;bottom:6px;width:9px;height:2px;
  background:var(--hud-inverse);transform:rotate(-40deg)}
#eyebrow {display:block;font-size:8px;font-weight:800;letter-spacing:.18em;
  color:var(--hud-soft);text-transform:uppercase;margin-bottom:5px}
#headline {font-size:12px;font-weight:760;letter-spacing:-.014em;color:var(--hud-ink)}
#detail {font-size:10.5px;letter-spacing:.01em;color:var(--hud-muted);margin-top:4px}
#live {order:3;align-self:center;flex:0 0 8px;width:8px;height:8px;
  background:var(--hud-soft);box-shadow:0 0 0 4px rgba(128,128,128,.13)}
#live.active {background:var(--hud-accent);box-shadow:0 0 0 4px rgba(128,128,128,.18);
  animation:daiki-mono-beacon 1.8s ease-in-out infinite}
#stop {order:4;min-width:68px;min-height:34px;padding:8px 11px;border-radius:9px;
  background:var(--hud-button-bg);color:var(--hud-ink);
  border:1px solid var(--hud-button-border);font:750 10.5px "Segoe UI",Arial,sans-serif;
  box-shadow:none;transition:background .16s,color .16s}
#stop:hover {background:var(--hud-ink);color:var(--hud-inverse);transform:none}
#stop:focus-visible {outline:2px solid var(--hud-ink);outline-offset:3px}
#cursor {width:162px;height:52px;transition:opacity 220ms ease}
#cursor svg {width:28px;height:33px;filter:drop-shadow(0 2px 3px rgba(0,0,0,.4))}
#cursor svg path {fill:var(--hud-ink);stroke:var(--hud-inverse);stroke-width:2.8}
#cursor-label {top:27px;left:21px;padding:6px 9px;border-radius:7px;
  background:var(--hud-ink);color:var(--hud-inverse);border:1px solid var(--hud-border);
  box-shadow:0 5px 17px rgba(0,0,0,.26);font:800 9.5px "Segoe UI",Arial,sans-serif;
  letter-spacing:.035em}
#ring {border:2px solid var(--hud-accent)}
@keyframes daiki-mono-beacon {50%{box-shadow:0 0 0 7px rgba(128,128,128,.1)}}
@media(max-width:520px) {
  #banner {top:7px;width:calc(100vw - 16px);max-width:calc(100vw - 16px);gap:7px;padding:8px 9px 8px 11px}
  #logo {width:32px;height:32px;flex-basis:32px}#logo span{font-size:19px}
  #headline{font-size:11px}#detail{font-size:9px}#eyebrow{font-size:7px}
  #stop{min-width:56px;padding:7px}
}
@media(prefers-reduced-motion:reduce){#banner,#cursor,#stop{transition:none!important}#live.active{animation:none!important}}
`;
  const banner = document.createElement("div");
  banner.id = "banner";
  banner.setAttribute("role", "status");
  banner.setAttribute("aria-live", "polite");
  banner.innerHTML = `
    <div id="logo" aria-hidden="true"><span>D</span><i></i></div>
    <span id="live"></span>
    <div id="info">
      <span id="eyebrow">DAIKI / REMOTE OPERATOR</span>
      <span id="headline">Daiki Remote listo</span>
      <div id="detail">Conexión autorizada</div>
    </div>
    <button type="button" id="stop" title="Revocar el control de Chrome">Detener</button>
  `;
  const cursor = document.createElement("div");
  cursor.id = "cursor";
  cursor.setAttribute("aria-hidden","true");
  cursor.innerHTML = `
  <svg viewBox="0 0 29 34" xmlns="http://www.w3.org/2000/svg">
   <path d="M3 2 3 29 9 23 14 32 19 29 14 20 25 20Z"
         stroke="#fff" stroke-width="2.2" stroke-linejoin="round" fill="#2574ee"/>
  </svg>
  <div id="cursor-label">Daiki Remote</div><div id="ring"></div>`;
  shadow.append(style, banner, cursor);

  const heading = shadow.getElementById("headline");
  const detail = shadow.getElementById("detail");
  const live = shadow.getElementById("live");
  const stop = shadow.getElementById("stop");
  const cursorLabel = shadow.getElementById("cursor-label");
  let authorized = false;
  let connected = false;
  let selectedTab = false;
  let alias = "daiki";
  let activityUntil = 0;
  let activityText = "";
  let lastPoint = { x: Math.min(innerWidth * .22, 290), y: Math.min(innerHeight * .35, 240) };
  let cursorTimer = 0;
  let attached = false;
  // DAIKI_OVERLAY_V4_ACTIVE_ON_USE: authorized idle != visible active control.
  const activeIds = new Set();
  let idleDeadline = 0, idleTimer = 0, moving = null;
  const IDLE_DELAY = 2600;
  const ACTION_TIMEOUT = 8500;
  let lastSignal = 0;
  function motionDuration(distance) {
    return matchMedia("(prefers-reduced-motion: reduce)").matches ? 0
      : Math.round(Math.max(165,Math.min(460,145 + distance*.31)));
  }
  function scheduleIdle() {
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => {
      if(activeIds.size && Date.now()-lastSignal>ACTION_TIMEOUT) {
        activeIds.clear();
        idleDeadline=Date.now()+300;
      }
      update();
      if(activeIds.size || Date.now()<idleDeadline) scheduleIdle();
    },activeIds.size ? ACTION_TIMEOUT : Math.max(35,idleDeadline-Date.now()+20));
  }

  function ensureMounted() {
    if (attached && root.isConnected) return;
    const host = document.documentElement || document.body;
    if (!host) return;
    host.appendChild(root);
    attached = true;
  }

  function update() {
    ensureMounted();
    const canControl = connected && authorized;
    const busy = activeIds.size > 0 || Date.now()<idleDeadline;
    // Keep a stable HUD while this tab is controlled; avoid flashing between MCP calls.
    const visible = canControl && selectedTab && !document.hidden;
    banner.classList.toggle("is-idle", !busy);
    root.style.display = visible ? "block" : "none";
    root.setAttribute("data-daiki-active",String(visible));
    root.setAttribute("data-daiki-busy",String(activeIds.size>0));
    if (!visible) {
      cursor.classList.remove("visible","tap","dragging");
      return;
    }
    live.classList.toggle("active",activeIds.size>0);
    heading.textContent = activeIds.size ? "Daiki está usando Chrome" : "Daiki Remote listo";
    detail.textContent = (activeIds.size ? activityText : (activityText ? "Última acción: "+activityText.toLowerCase() : "Conexión autorizada")) + "  /  " + alias;
  }
  function setSession(data) {
    authorized = data.authorized === true;
    connected = Boolean(data.connected || data.controlled);
    selectedTab = data.selectedTab === true;
    alias = String(data.alias || "daiki").slice(0, 32);
    if (!connected || !authorized || !selectedTab) {
      activeIds.clear();idleDeadline=0;clearTimeout(idleTimer);
      if (moving) {moving.cancel();moving=null;}
    }
    update();
  }
  function showPointer(x, y, label, click = false, drag = false) {
    if (!connected || !authorized) return 0;
    clearTimeout(cursorTimer);
    const px = Math.max(4,Math.min(innerWidth-145,Number(x)||20));
    const py = Math.max(7,Math.min(innerHeight-58,Number(y)||20));
    const target = {x:px,y:py};
    let origin = lastPoint;
    // Keep the exact current animated position when a new action interrupts movement.
    if(moving){
      try {
        const m = new DOMMatrixReadOnly(getComputedStyle(cursor).transform);
        if(Number.isFinite(m.m41)&&Number.isFinite(m.m42)) origin={x:m.m41,y:m.m42};
      }catch(_){}
      moving.cancel();moving=null;
    }
    if(!origin){
      origin={x:Math.max(4,px-112),y:Math.max(8,py-58)};
    }
    const dx=px-origin.x,dy=py-origin.y;
    const dist=Math.hypot(dx,dy);
    const duration=motionDuration(dist);
    const transform=(cx,cy)=>"translate3d("+cx+"px,"+cy+"px,0)";
    cursor.classList.remove("tap","dragging");
    cursorLabel.textContent=String(label||"DAIKI / CONTROL").slice(0,27);
    cursor.style.transform=transform(origin.x,origin.y);
    cursor.classList.add("visible");
    if(drag)cursor.classList.add("dragging");
    if(duration && dist>3 && cursor.animate) {
      const arc=Math.min(22,dist*.06)*(dy>0?-1:1);
      const animation=cursor.animate([
        {transform:transform(origin.x,origin.y),offset:0},
        {transform:transform(origin.x+dx*.28,origin.y+dy*.28+arc),offset:.28},
        {transform:transform(origin.x+dx*.72,origin.y+dy*.72+arc*.62),offset:.72},
        {transform:transform(px,py),offset:1}
      ],{duration,easing:"cubic-bezier(.25,.65,.28,1)",fill:"forwards"});
      moving=animation;
      animation.finished.then(()=>{
        if(moving!==animation)return;
        cursor.style.transform=transform(px,py);
        animation.cancel();moving=null;
        cursor.classList.remove("dragging");
        if(click)tapPointer();
      }).catch(()=>{});
    }else{
      cursor.style.transform=transform(px,py);
      if(click)tapPointer();
    }
    lastPoint=target;
    return duration;
  }
  function tapPointer(){
    cursor.classList.remove("tap");
    void cursor.offsetHeight;
    cursor.classList.add("tap");
  }
  function activity(data) {
    if(!connected || !authorized || !selectedTab)return {shown:false,motionMs:0};
    const rid=Number(data.rid);
    if(Number.isInteger(rid))activeIds.add(rid);
    lastSignal=Date.now();
    const op=String(data.op||"control").toLowerCase();
    const names = {
      click:"Haciendo clic",type:"Escribiendo",scroll:"Desplazando la página",
      read:"Leyendo página",read_fast:"Leyendo preguntas",
      form_scan:"Leyendo preguntas",fill_batch:"Respondiendo formulario",
      navigate:"Navegando",focus:"Seleccionando pestaña",
      upload:"Adjuntando archivo",screenshot:"Capturando pantalla",
      drag:"Arrastrando"
    };
    activityText=names[op]||"Controlando";
    idleDeadline=Date.now()+IDLE_DELAY;
    update();
    let motionMs=0;
    if(data.pointer && Number.isFinite(Number(data.pointer.x)) &&
       Number.isFinite(Number(data.pointer.y))){
      motionMs=showPointer(data.pointer.x,data.pointer.y,"Daiki Remote",
                           op==="click",op==="drag");
    } else if (op === "scroll") {
      const x = Math.min(innerWidth * .72, 810);
      const fromY = Math.min(innerHeight * .26, 210);
      const toY = Math.min(innerHeight - 90, fromY + Math.max(95, innerHeight * .27));
      const first = showPointer(x, fromY, "Desplazando", false, true);
      setTimeout(() => {
        if (selectedTab && connected && authorized && !document.hidden)
          showPointer(x, toY, "Desplazando", false, true);
      }, Math.max(70, first) + 40);
      motionMs = first;
    } else if (["focus","navigate"].includes(op)) {
      motionMs=showPointer(Math.min(innerWidth*.68,730),Math.min(innerHeight*.5,400),
                           "Daiki Remote");
    }
    scheduleIdle();
    return {shown:true,motionMs};
  }
  function complete(data){
    if(Number.isInteger(Number(data.rid)))activeIds.delete(Number(data.rid));
    lastSignal=Date.now();
    idleDeadline=Date.now()+IDLE_DELAY;
    update();scheduleIdle();
    clearTimeout(cursorTimer);
    cursorTimer = setTimeout(() => {
      if (activeIds.size === 0) cursor.classList.remove("visible","tap","dragging");
    }, 2100);
  }
  stop.addEventListener("click", () => {
    stop.disabled = true;
    heading.textContent = "Deteniendo control remoto…";
    chrome.runtime.sendMessage({ action:"disable" }, () => {
      authorized = false;
      connected = false;
      update();
      stop.disabled = false;
    });
  });
  chrome.runtime.onMessage.addListener((message,_sender,sendResponse) => {
    if (!message || message.kind !== CHANNEL) return;
    if (message.action === "state") {setSession(message);sendResponse({ok:true});}
    else if (message.action === "activity") sendResponse(activity(message));
    else if (message.action === "complete") {complete(message);sendResponse({ok:true});}
    else if (message.action === "unselect") {
      selectedTab = false;
      activeIds.clear(); idleDeadline = 0; clearTimeout(idleTimer);
      if (moving) { moving.cancel(); moving = null; }
      update(); sendResponse({ok:true});
    }
    else if (message.action === "stop") {
      selectedTab = false;
      activeIds.clear(); idleDeadline = 0; clearTimeout(idleTimer);
      if (moving) { moving.cancel(); moving = null; }
      update(); sendResponse({ok:true});
    }
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area !== "local") return;
    if (changes.persistentAuthorized) {
      authorized = changes.persistentAuthorized.newValue === true;
      if(!authorized){connected=false;activeIds.clear();idleDeadline=0;clearTimeout(idleTimer);
        if(moving){moving.cancel();moving=null;}}
    }
    if (changes.alias) alias = String(changes.alias.newValue || "daiki");
    if (changes.visualTheme) setVisualTheme(changes.visualTheme.newValue);
    update();
  });
  // Content scripts load in existing browser windows after the extension is reloaded.
  // The native session remains the source of truth for authorization.
  try {
    chrome.runtime.sendMessage({ action:"state" }, response => {
      if (!chrome.runtime.lastError && response?.ok) setSession(response.data);
    });
  } catch (_) {}
  ensureMounted();
  update();
  document.addEventListener("visibilitychange", update);
  const clock = setInterval(() => {
    if (!root.isConnected) ensureMounted();
    update();
  }, 5000);
  window.addEventListener("pagehide", () => {clearInterval(clock);clearTimeout(idleTimer);if(moving)moving.cancel();}, {once:true});
})();