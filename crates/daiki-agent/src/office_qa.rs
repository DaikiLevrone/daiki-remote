//! Bounded native OOXML creation and editing in the local QA session.
use super::mutation_qa::{path_check,regular,temp,rename};
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::Value;
use roxmltree::{Document,Node,ParsingOptions};
use std::{collections::{BTreeMap,HashSet},fs::{self,File},io::{Read,Write},path::Path};
use zip::{ZipArchive,ZipWriter,write::SimpleFileOptions,CompressionMethod};
const W:&str="http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const S:&str="http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R:&str="http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P:&str="http://schemas.openxmlformats.org/package/2006/relationships";
const T:&str="http://schemas.openxmlformats.org/package/2006/content-types";
const XML:&str="http://www.w3.org/XML/1998/namespace";
const PART:u64=8*1024*1024;
const ARCHIVE:u64=64*1024*1024;
fn tag(n:Node,ns:&str,name:&str)->bool{n.is_element()&&n.tag_name().namespace()==Some(ns)&&n.tag_name().name()==name}
fn esc(s:&str)->Result<String,String>{
 let mut out=String::new();
 for c in s.chars(){match c{
  '&'=>out.push_str("&amp;"),'<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),'"'=>out.push_str("&quot;"),'\''=>out.push_str("&apos;"),
  c if c=='\n'||c=='\r'||c=='\t'||(c>='\u{20}'&&c!='\u{fffe}'&&c!='\u{ffff}')=>out.push(c),
  _=>return Err("invalid_xml_character".into())
 }}
 Ok(out)
}
fn parse(s:&str)->Result<Document<'_>,String>{
 if s.len() as u64>PART{return Err("office_part_size_limit".into());}
 Document::parse_with_options(s,ParsingOptions{allow_dtd:false,nodes_limit:200000}).map_err(|_|"office_invalid_xml".into())
}
fn part(z:&mut ZipArchive<File>,name:&str)->Result<String,String>{
 let mut f=z.by_name(name).map_err(|_|"office_part_missing")?;
 if f.size()>PART{return Err("office_part_size_limit".into());}
 let mut bytes=Vec::new();(&mut f).take(PART+1).read_to_end(&mut bytes).map_err(|_|"office_part_read_failed")?;
 if bytes.len() as u64>PART{return Err("office_part_size_limit".into());}
 String::from_utf8(bytes).map_err(|_|"office_xml_not_utf8".into())
}
fn archive(p:&Path)->Result<ZipArchive<File>,String>{
 let f=regular(p)?;if f.metadata().map_err(|_|"office_stat_failed")?.len()>ARCHIVE{return Err("office_archive_limit".into());}
 let mut z=ZipArchive::new(f).map_err(|_|"office_invalid_zip")?;
 if z.len()>4096{return Err("office_entry_limit".into());}
 let mut total=0u64;let mut names=HashSet::new();
 for i in 0..z.len(){
  let f=z.by_index(i).map_err(|_|"office_entry_failed")?;
  let name=f.name();
  if f.enclosed_name().is_none()||name.contains('\\')||!names.insert(name.to_ascii_lowercase()){
   return Err("office_invalid_entry".into());
  }
  total=total.saturating_add(f.size());if total>ARCHIVE{return Err("office_archive_expanded_limit".into());}
 }
 Ok(z)
}
fn put(z:&mut ZipWriter<File>,name:&str,body:&str)->Result<(),String>{
 if body.len() as u64>PART{return Err("office_part_size_limit".into());}
 z.start_file(name,SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).map_err(|_|"office_zip_write_failed")?;
 z.write_all(body.as_bytes()).map_err(|_|"office_zip_write_failed".into())
}
fn write_package(p:&Path,parts:&[(&str,String)])->Result<(),String>{
 let(t,f)=temp(p)?;
 let result=(||->Result<(),String>{let mut z=ZipWriter::new(f);for (n,x) in parts{put(&mut z,n,x)?;}let f=z.finish().map_err(|_|"office_zip_finish_failed")?;f.sync_all().map_err(|_|"office_sync_failed")?;drop(f);rename(&t,p,false)})();
 if result.is_err(){let _=fs::remove_file(&t);}result
}
fn replace_part(p:&Path,mut source:ZipArchive<File>,name:&str,body:&str)->Result<(),String>{
 let(t,f)=temp(p)?;
 let result=(||->Result<(),String>{
  let mut out=ZipWriter::new(f);
  for i in 0..source.len(){let entry=source.by_index(i).map_err(|_|"office_entry_failed")?;
   if entry.name()==name{put(&mut out,name,body)?;}else{out.raw_copy_file(entry).map_err(|_|"office_copy_part_failed")?;}}
  let f=out.finish().map_err(|_|"office_zip_finish_failed")?;f.sync_all().map_err(|_|"office_sync_failed")?;drop(f);drop(source);rename(&t,p,true)
 })();
 if result.is_err(){let _=fs::remove_file(&t);}result
}
fn xml_header()->&'static str{"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"}
fn types(parts:&[(&str,&str)])->String{
 let mut s=format!("{}<Types xmlns=\"{T}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>",xml_header());
 for(p,t)in parts{s.push_str(&format!("<Override PartName=\"{p}\" ContentType=\"{t}\"/>"));}s.push_str("</Types>");s
}
fn relationship(target:&str,kind:&str)->String{format!("{}<Relationships xmlns=\"{P}\"><Relationship Id=\"rId1\" Type=\"{R}/{kind}\" Target=\"{target}\"/></Relationships>",xml_header())}
fn col(mut c:usize)->String{let mut b=Vec::new();while c>0{c-=1;b.push(b'A'+(c%26) as u8);c/=26;}b.reverse();String::from_utf8(b).unwrap()}
fn cell(s:&str)->Result<(usize,usize),String>{
 let k=s.bytes().take_while(|b|b.is_ascii_alphabetic()).count();if k==0||k>3{return Err("invalid_cell".into());}
 let mut c=0usize;for b in s[..k].bytes(){c=c*26+(b.to_ascii_uppercase()-b'A'+1)as usize;}
 let r=s[k..].parse::<usize>().map_err(|_|"invalid_cell")?;
 if !(1..=1048576).contains(&r)||!(1..=16384).contains(&c){return Err("invalid_cell".into());}Ok((r,c))
}
fn range(s:&str)->Result<(usize,usize,usize,usize),String>{
 let(a,b)=s.split_once(':').unwrap_or((s,s));let(r,c)=cell(a)?;let(rr,cc)=cell(b)?;
 if rr<r||cc<c||rr-r>=1000||cc-c>=100||(rr-r+1)*(cc-c+1)>10000{return Err("invalid_range".into());}Ok((r,c,rr,cc))
}
fn value_cell(addr:&str,v:&Value,attrs:&str,prefix:&str)->Result<String,String>{
 let q=|name:&str|format!("{prefix}{name}");
 let (t,body)=match v{
  Value::Number(n)=>("",format!("<{v}>{n}</{v}>",v=q("v"))),
  Value::Bool(b)=>(" t=\"b\"",format!("<{v}>{}</{v}>",if *b{1}else{0},v=q("v"))),
  Value::Null=>("",String::new()),
  Value::String(s)=>{if s.len()>32767{return Err("excel_cell_limit".into());}(" t=\"inlineStr\"",format!("<{is}><{t} xml:space=\"preserve\">{}</{t}></{is}>",esc(s)?,is=q("is"),t=q("t")))},
  _=>return Err("excel_scalar_required".into())
 };
 Ok(format!("<{c} r=\"{addr}\"{attrs}{t}>{body}</{c}>",c=q("c")))
}
fn rows(v:&Value)->Result<&Vec<Value>,String>{v.as_array().filter(|r|r.len()<=1000).ok_or("excel_rows_required".into())}
fn create_docx(p:&Path,content:&str)->Result<String,String>{
 if content.len()>65536{return Err("office_content_limit".into());}
 let mut body=String::new();
 for line in content.replace('\r',"").split('\n'){
  let(style,text)=if let Some(s)=line.strip_prefix("### "){("Heading3",s)}else if let Some(s)=line.strip_prefix("## "){("Heading2",s)}else if let Some(s)=line.strip_prefix("# "){("Heading1",s)}else{("",line)};
  let props=if style.is_empty(){String::new()}else{format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")};
  body.push_str(&format!("<w:p>{props}<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",esc(text)?));
 }
 let document=format!("{}<w:document xmlns:w=\"{W}\"><w:body>{body}<w:sectPr/></w:body></w:document>",xml_header());
 write_package(p,&[("[Content_Types].xml",types(&[("/word/document.xml","application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")])),("_rels/.rels",relationship("word/document.xml","officeDocument")),("word/document.xml",document)])?;
 Ok(format!("docx_created={}",super::mutation_qa::human(p)))
}
fn create_xlsx(p:&Path,content:&Value)->Result<String,String>{
 let parsed;
 let content=if let Some(s)=content.as_str(){parsed=serde_json::from_str(s).map_err(|_|"excel_json_invalid")?;&parsed}else{content};
 let mut body=String::new();
 for (r,row) in rows(content)?.iter().enumerate(){
  let cells=row.as_array().filter(|x|x.len()<=100).ok_or("excel_columns_required")?;
  body.push_str(&format!("<row r=\"{}\">",r+1));
  for(c,v)in cells.iter().enumerate(){body.push_str(&value_cell(&format!("{}{}",col(c+1),r+1),v,"","")?);}
  body.push_str("</row>");if body.len() as u64>PART{return Err("office_part_size_limit".into());}
 }
 let book=format!("{}<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",xml_header());
 let sheet=format!("{}<worksheet xmlns=\"{S}\"><sheetData>{body}</sheetData></worksheet>",xml_header());
 write_package(p,&[("[Content_Types].xml",types(&[("/xl/workbook.xml","application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"),("/xl/worksheets/sheet1.xml","application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml")])),("_rels/.rels",relationship("xl/workbook.xml","officeDocument")),("xl/workbook.xml",book),("xl/_rels/workbook.xml.rels",relationship("worksheets/sheet1.xml","worksheet")),("xl/worksheets/sheet1.xml",sheet)])?;
 Ok(format!("xlsx_created={}",super::mutation_qa::human(p)))
}
fn opening(raw:&str)->Result<usize,String>{
 let mut quote=0u8;for(i,b)in raw.bytes().enumerate(){if quote!=0{if b==quote{quote=0;}}else if b==b'\''||b==b'"'{quote=b;}else if b==b'>'{return Ok(i+1);}}
 Err("office_invalid_element".into())
}
fn qname(raw:&str)->Result<&str,String>{raw.strip_prefix('<').and_then(|s|s.split(|c:char|c.is_whitespace()||c=='>'||c=='/').next()).filter(|s|!s.is_empty()).ok_or("office_invalid_element".into())}
fn prefix(raw:&str)->Result<String,String>{Ok(qname(raw)?.split_once(':').map(|(p,_)|format!("{p}:")).unwrap_or_default())}
fn replace_element_content(raw:&str,body:&str,space:bool)->Result<String,String>{
 let end=opening(raw)?;let start=&raw[..end];let name=qname(raw)?;
 let mut open=start.strip_suffix('>').unwrap().trim_end_matches('/').to_string();
 if space&&!start.contains("xml:space="){open.push_str(" xml:space=\"preserve\"");}
 Ok(format!("{open}>{body}</{name}>"))
}
fn apply(mut xml:String,mut patches:Vec<(std::ops::Range<usize>,String)>)->Result<String,String>{
 patches.sort_by_key(|x|x.0.start);let mut next=0;
 for (r,_) in &patches{if r.start<next||r.end>xml.len(){return Err("office_overlapping_edit".into());}next=r.end;}
 for(r,s)in patches.into_iter().rev(){xml.replace_range(r,&s);if xml.len() as u64>PART{return Err("office_part_size_limit".into());}}
 parse(&xml)?;Ok(xml)
}
fn docx_replace(xml:&str,old:&str,new:&str,expected:usize)->Result<(usize,Option<String>),String>{
 let doc=parse(xml)?;let mut patches=Vec::new();let mut count=0usize;
 for p in doc.descendants().filter(|n|tag(*n,W,"p")){
  // Nested paragraphs are handled individually, not duplicated in their parent.
  let nodes=p.descendants().filter(|n|tag(*n,W,"t")&&n.ancestors().skip(1).find(|a|tag(*a,W,"p"))==Some(p)).collect::<Vec<_>>();
  let mut texts=Vec::new();
  for n in &nodes{
   if n.children().any(|c|!c.is_text()){return Err("docx_complex_text_node".into());}
   texts.push(n.text().unwrap_or("").to_owned());
  }
  let combined=texts.concat();let positions=combined.match_indices(old).map(|(i,_)|i).collect::<Vec<_>>();
  count=count.saturating_add(positions.len());if count>100{return Err("docx_replacement_limit".into());}
  if positions.is_empty(){continue;}
  let mut changed=HashSet::new();
  for from in positions.into_iter().rev(){
   let to=from+old.len();let mut offset=0;let mut first=None;let mut last=None;
   for(i,text)in texts.iter().enumerate(){let end=offset+text.len();if first.is_none()&&from<end{first=Some((i,from-offset));}if first.is_some()&&to<=end{last=Some((i,to-offset));break;}offset=end;}
   let(i,a)=first.ok_or("docx_run_alignment")?;let(j,b)=last.ok_or("docx_run_alignment")?;
   let left=texts[i][..a].to_owned();let right=texts[j][b..].to_owned();
   if i==j{texts[i]=format!("{left}{new}{right}");changed.insert(i);}
   else{texts[i]=format!("{left}{new}");changed.insert(i);for k in i+1..j{texts[k].clear();changed.insert(k);}texts[j]=right;changed.insert(j);}
  }
  for i in changed{let r=nodes[i].range();let raw=&xml[r.clone()];let preserve=nodes[i].attribute((XML,"space")).is_none()&&(texts[i].starts_with(' ')||texts[i].ends_with(' '));patches.push((r,replace_element_content(raw,&esc(&texts[i])?,preserve)?));}
 }
 if count!=expected{return Ok((count,None));}
 Ok((count,Some(apply(xml.to_owned(),patches)?)))
}
fn edit_docx(p:&Path,a:&Value)->Result<String,String>{
 let old=a.get("old_string").and_then(Value::as_str).filter(|s|!s.is_empty()&&s.len()<=50000).ok_or("invalid_edit")?;
 let new=a.get("new_string").and_then(Value::as_str).filter(|s|s.len()<=50000).ok_or("invalid_edit")?;
 if old.trim_start().starts_with('<'){return Err("docx_raw_xml_edit_not_yet_migrated".into());}
 let expected=a.get("expected_replacements").map(|v|v.as_u64().filter(|n|(1..=100).contains(n)).ok_or("invalid_expected_replacements")).transpose()?.unwrap_or(1) as usize;
 let mut z=archive(p)?;let mut name="word/document.xml".to_owned();let xml=part(&mut z,&name)?;
 let(count,mut edited)=docx_replace(&xml,old,new,expected)?;
 if count==0{
  let re=regex::Regex::new(r"(?i)^word/(?:header|footer)[0-9]+\.xml$").unwrap();
  let names=z.file_names().filter(|s|re.is_match(s)).map(str::to_owned).collect::<Vec<_>>();
  let mut hits=0;
  for n in names{let x=part(&mut z,&n)?;let(c,e)=docx_replace(&x,old,new,expected)?;
   if c>0{hits+=1;if hits>1{return Err("docx_ambiguous_header_footer".into());}name=n;edited=e;}
  }
 }
 let result=edited.ok_or("docx_replacement_count_mismatch")?;
 replace_part(p,z,&name,&result)?;
 Ok(format!("office_edit_ok={}",super::mutation_qa::human(p)))
}
fn sheet_part(z:&mut ZipArchive<File>,requested:&str)->Result<String,String>{
 let book=part(z,"xl/workbook.xml")?;let d=parse(&book)?;
 let sheets=d.descendants().filter(|n|tag(*n,S,"sheet")).collect::<Vec<_>>();
 let n=if let Ok(i)=requested.parse::<usize>(){sheets.get(i).copied()}else{sheets.iter().find(|n|n.attribute("name").is_some_and(|s|s.eq_ignore_ascii_case(requested))).copied()}.ok_or("worksheet_not_found")?;
 let id=n.attribute((R,"id")).ok_or("worksheet_relationship_missing")?;
 let rels=part(z,"xl/_rels/workbook.xml.rels")?;let d=parse(&rels)?;
 let rel=d.descendants().find(|n|tag(*n,P,"Relationship")&&n.attribute("Id")==Some(id)).ok_or("worksheet_relationship_missing")?;
 if rel.attribute("TargetMode")==Some("External"){return Err("external_sheet_rejected".into());}
 let raw=rel.attribute("Target").ok_or("worksheet_relationship_missing")?.trim_start_matches('/');
 let path=if raw.starts_with("xl/"){raw.to_owned()}else{format!("xl/{raw}")};
 if !path.starts_with("xl/worksheets/")||!path.ends_with(".xml")||path.contains(['\\','%'])||path.split('/').any(|s|s.is_empty()||s=="."||s==".."){return Err("worksheet_path_invalid".into());}
 Ok(path)
}
fn edit_sheet(xml:&str,a:&Value,spec:&str)->Result<String,String>{
 let(r,c,rr,cc)=range(spec)?;let content=rows(a.get("content").ok_or("excel_content_required")?)?;
 if content.len()!=rr-r+1||content.iter().any(|x|x.as_array().is_none_or(|v|v.len()!=cc-c+1)){return Err("excel_range_shape_mismatch".into());}
 let d=parse(xml)?;let data=d.descendants().find(|n|tag(*n,S,"sheetData")).ok_or("worksheet_data_missing")?;
 let raw=&xml[data.range()];let pre=prefix(raw)?;
 let mut existing=BTreeMap::<usize,Node>::new();let mut bounds=(usize::MAX,usize::MAX,0usize,0usize);
 for row in data.children().filter(|n|n.is_element()){
  if !tag(row,S,"row"){return Err("worksheet_unexpected_row_element".into());}
  let index=row.attribute("r").and_then(|s|s.parse::<usize>().ok()).filter(|n|(1..=1048576).contains(n)).ok_or("worksheet_invalid_row")?;
  if existing.insert(index,row).is_some(){return Err("worksheet_duplicate_row".into());}
  let mut seen=HashSet::new();
  for n in row.children().filter(|n|tag(*n,S,"c")){
   let (ar,ac)=cell(n.attribute("r").ok_or("invalid_cell")?)?;
   if ar!=index||!seen.insert(ac){return Err("worksheet_invalid_cell".into());}
   bounds=(bounds.0.min(ar),bounds.1.min(ac),bounds.2.max(ar),bounds.3.max(ac));
  }
 }
 bounds=(bounds.0.min(r),bounds.1.min(c),bounds.2.max(rr),bounds.3.max(cc));
 if bounds.2.saturating_mul(bounds.3)>1_000_000{return Err("xlsx_sparse_grid_limit".into());}
 let mut output=String::new();let mut indices=existing.keys().copied().collect::<Vec<_>>();indices.extend(r..=rr);indices.sort_unstable();indices.dedup();
 for ri in indices{
  let old=existing.get(&ri).copied();
  if ri<r||ri>rr{output.push_str(&xml[old.unwrap().range()]);continue;}
  let values=content[ri-r].as_array().unwrap();
  let mut cells=BTreeMap::<usize,Node>::new();let mut tail=String::new();
  if let Some(row)=old{for n in row.children().filter(|n|n.is_element()){
    if tag(n,S,"c"){let(_,ci)=cell(n.attribute("r").ok_or("invalid_cell")?)?;cells.insert(ci,n);}
    else{tail.push_str(&xml[n.range()]);}
  }}
  let mut cols=cells.keys().copied().collect::<Vec<_>>();cols.extend(c..=cc);cols.sort_unstable();cols.dedup();
  let mut body=String::new();
  for ci in cols{
   if ci<c||ci>cc{body.push_str(&xml[cells[&ci].range()]);continue;}
   let mut attrs=String::new();
   if let Some(n)=cells.get(&ci){for att in n.attributes(){
    if matches!(att.name(),"r"|"t"){continue;}
    if att.namespace().is_some(){return Err("worksheet_namespaced_cell_attr".into());}
    attrs.push_str(&format!(" {}=\"{}\"",att.name(),esc(att.value())?));
   }}
   body.push_str(&value_cell(&format!("{}{}",col(ci),ri),&values[ci-c],&attrs,&pre)?);
  }
  body.push_str(&tail);
  if let Some(row)=old{output.push_str(&replace_element_content(&xml[row.range()],&body,false)?);}
  else{output.push_str(&format!("<{pre}row r=\"{ri}\">{body}</{pre}row>"));}
  if output.len() as u64>PART{return Err("office_part_size_limit".into());}
 }
 let mut patches=vec![(data.range(),replace_element_content(raw,&output,false)?)];
 if let Some(n)=d.descendants().find(|n|tag(*n,S,"dimension")){
  let raw=&xml[n.range()];let name=qname(raw)?;let addr=format!("{}{}:{}{}",col(bounds.1),bounds.0,col(bounds.3),bounds.2);
  patches.push((n.range(),format!("<{name} ref=\"{addr}\"/>")));
 }
 apply(xml.to_owned(),patches)
}
fn edit_xlsx(p:&Path,a:&Value)->Result<String,String>{
 let spec=a.get("range").and_then(Value::as_str).filter(|s|!s.is_empty()).ok_or("excel_range_required")?;
 let requested=a.get("sheet").and_then(Value::as_str).unwrap_or("0");
 let (sheet,spec)=if let Some((s,r))=spec.rsplit_once('!'){let s=s.trim_matches('\'').replace("''","'");if requested!="0"&&!s.eq_ignore_ascii_case(requested){return Err("worksheet_conflict".into());}(s,r)}else{(requested.to_owned(),spec)};
 let mut z=archive(p)?;let name=sheet_part(&mut z,&sheet)?;let xml=part(&mut z,&name)?;let edited=edit_sheet(&xml,a,spec)?;
 replace_part(p,z,&name,&edited)?;
 Ok(format!("office_edit_ok={}",super::mutation_qa::human(p)))
}
pub(crate) fn dispatch(cfg:&AgentConfig,g:&AllowedRoots,op:&str,a:&Value)->Result<String,String>{
 let input=a.get(if op=="edit_block"{"file_path"}else{"path"}).or_else(||a.get("path")).and_then(Value::as_str).ok_or("missing_path")?;
 let p=path_check(cfg,g,input,op=="write_file")?;
 let ext=p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
 match (op,ext.as_str()){
  ("write_file","docx")=>{if p.exists(){return Err("destination_exists".into());}if a.get("mode").and_then(Value::as_str).is_some_and(|x|x!="rewrite"){return Err("office_append_unsupported".into());}create_docx(&p,a.get("content").and_then(Value::as_str).ok_or("missing_content")?)},
  ("write_file","xlsx")=>{if p.exists(){return Err("destination_exists".into());}if a.get("mode").and_then(Value::as_str).is_some_and(|x|x!="rewrite"){return Err("office_append_unsupported".into());}create_xlsx(&p,a.get("content").ok_or("missing_content")?)},
  ("edit_block","docx")=>edit_docx(&p,a),
  ("edit_block","xlsx"|"xlsm")=>edit_xlsx(&p,a),
  _=>Err("office_format_not_yet_migrated".into())
 }
}
