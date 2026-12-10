/* Daiki CSV queue V1. Local test receipts only; no network submissions. */
(() => {
  const PREFIX="daikiCsvQueueV1:",MAX_ROWS=1000,MAX_BYTES=500000;
  const norm=x=>String(x??"").normalize("NFKC").trim().toLowerCase();
  const hash=async x=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",new TextEncoder().encode(x))),b=>b.toString(16).padStart(2,"0")).join("");
  function parse(text){
    if(typeof text!=="string"||!text.length||new TextEncoder().encode(text).length>MAX_BYTES)throw Error("csv_size_invalid");
    text=text.replace(/^\uFEFF/,"");
    let rows=[],row=[],field="",quoted=false,closed=false;
    const push=()=>{row.push(field);field="";closed=false;};
    const line=()=>{push();if(row.some(x=>x!==""))rows.push(row);row=[];if(rows.length>MAX_ROWS+1)throw Error("csv_row_limit");};
    for(let i=0;i<text.length;i++){const c=text[i];
      if(quoted){if(c==='"'){if(text[i+1]==='"'){field+='"';i++;}else{quoted=false;closed=true;}}else field+=c;continue;}
      if(c===","){push();continue;}
      if(c==="\r"||c==="\n"){if(c==="\r"&&text[i+1]==="\n")i++;line();continue;}
      if(c==='"'&&!field&&!closed){quoted=true;continue;}
      if(c==='"'||closed)throw Error("csv_invalid_quote");
      field+=c;
    }
    if(quoted)throw Error("csv_unclosed_quote");if(field||row.length||closed)line();
    if(rows.length<2)throw Error("csv_no_records");
    const headers=rows.shift().map(x=>x.trim());
    if(headers.length>100||headers.some(x=>!x||x.length>250)||new Set(headers.map(norm)).size!==headers.length)throw Error("csv_invalid_headers");
    if(rows.some(r=>r.length!==headers.length||r.some(v=>v.length>5000)))throw Error("csv_invalid_row_width");
    return {headers,rows};
  }
  const key=id=>{if(typeof id!=="string"||!/^[A-Za-z0-9_-]{1,64}$/.test(id))throw Error("invalid_dataset_id");return PREFIX+id;};
  const get=async id=>{const k=key(id),x=(await chrome.storage.local.get([k]))[k];if(!x)throw Error("csv_dataset_not_found");return x;};
  const put=async (id,x)=>chrome.storage.local.set({[key(id)]:x});
  const summary=x=>({dataset_id:x.id,mode:x.mode,records:x.records.length,columns:x.headers,sha256:x.digest,states:x.records.reduce((a,r)=>(a[r.state]=(a[r.state]||0)+1,a),{}),external_submissions:0});
  async function run(m,check){
    check();const id=m.dataset_id;
    if(m.action==="import"){
      const k=key(id),p=parse(m.csvText),idx=p.headers.findIndex(v=>norm(v)===norm(m.id_column));
      if(idx<0)throw Error("csv_id_column_missing");
      const ids=new Set();
      const mode=m.mode==="test"?"test":m.mode==="review"?"review":null;if(!mode)throw Error("csv_mode_required");
      const mark=p.headers.findIndex(x=>norm(x)==="tipo de registro");
      const records=p.rows.map((values,i)=>{const rid=values[idx].trim();
        if(!rid||rid.length>120||ids.has(rid))throw Error("csv_duplicate_or_empty_record_id_at_"+(i+2));
        ids.add(rid);
        const synthetic=mark>=0&&/sint[eé]tic[oa]|synthetic|no encuesta real/i.test(values[mark]);
        if(mode==="test"&&!synthetic)throw Error("test_requires_explicit_synthetic_label");
        if(mode==="review"&&synthetic)throw Error("synthetic_records_require_test_mode");
        return {id:rid,values,state:"pending"};
      });
      const digest=await hash(JSON.stringify({headers:p.headers,rows:p.rows,mode}));
      const old=(await chrome.storage.local.get([k]))[k];
      if(old){if(old.digest!==digest)throw Error("csv_dataset_conflict_use_new_id");return {...summary(old),alreadyImported:true};}
      check();const x={id,mode,headers:p.headers,idColumn:m.id_column,digest,records,createdAt:Date.now()};
      await put(id,x);return summary(x);
    }
    const x=await get(id);
    if(m.action==="status")return summary(x);
    if(m.action==="record"){
      const r=x.records.find(r=>r.id===m.record_id);if(!r)throw Error("csv_record_not_found");
      return {dataset_id:id,record_id:r.id,state:r.state,mode:x.mode,values:Object.fromEntries(x.headers.map((h,i)=>[h,r.values[i]])),receipt:r.receipt||null};
    }
    if(m.action==="test"){
      if(x.mode!=="test")throw Error("local_test_requires_synthetic_dataset");
      const required=Array.isArray(m.required_columns)?m.required_columns:[];
      if(!required.length||required.length>100||required.some(h=>!x.headers.includes(h)))throw Error("explicit_required_columns_needed");
      const conditions=Array.isArray(m.conditional_required)?m.conditional_required:[];
      if(conditions.length>20||conditions.some(c=>!c||!x.headers.includes(c.when_column)||!x.headers.includes(c.require_column)||typeof c.equals!=="string"))throw Error("csv_invalid_conditional_rule");
      const indices=required.map(h=>x.headers.indexOf(h)),limit=Math.min(100,Math.max(1,Math.trunc(Number(m.limit)||100)));
      let processed=0,confirmed=0,failed=0;
      for(const r of x.records){
        if(r.state!=="pending"||processed>=limit)continue;check();
        const missing=[...new Set([...indices.filter(i=>!r.values[i].trim()).map(i=>x.headers[i]),...conditions.filter(c=>norm(r.values[x.headers.indexOf(c.when_column)])===norm(c.equals)&&!r.values[x.headers.indexOf(c.require_column)].trim()).map(c=>c.require_column)])];
        if(missing.length){r.state="validation_failed";r.missing=missing;failed++;}
        else{
          // Simulated final commit: receipt is bound to dataset + exact row. No browser or HTTP target.
          r.receipt={kind:"local_simulation",id:await hash(JSON.stringify([x.digest,r.id,r.values])),at:Date.now()};
          r.state="simulated_submitted";confirmed++;
        }
        processed++;
        if(processed%10===0){check();await put(id,x);}
      }
      check();await put(id,x);
      return {...summary(x),processed,confirmed_local:confirmed,failed,simulation:true};
    }
    throw Error("unsupported_csv_action");
  }
  globalThis.__daikiCsvQueueV1={run,parse};
})();