using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;
using System.Collections.Generic;
using System.Globalization;

internal static class OfficeDocumentTools {
 static readonly XNamespace W="http://schemas.openxmlformats.org/wordprocessingml/2006/main";
 static readonly XNamespace S="http://schemas.openxmlformats.org/spreadsheetml/2006/main";
 static readonly XNamespace R="http://schemas.openxmlformats.org/officeDocument/2006/relationships";
 static readonly XNamespace P="http://schemas.openxmlformats.org/package/2006/relationships";
 static string Text(JsonElement a,string k,string fallback="")=>a.TryGetProperty(k,out var x)&&x.ValueKind==JsonValueKind.String?x.GetString()??fallback:fallback;
 static int Int(JsonElement a,string k,int fallback)=>a.TryGetProperty(k,out var x)&&x.TryGetInt32(out var i)?i:fallback;
 static string XmlEscape(string s)=>System.Security.SecurityElement.Escape(s)??"";
 static void Add(ZipArchive z,string name,string value){
  var e=z.CreateEntry(name,CompressionLevel.Optimal);
  using var w=new StreamWriter(e.Open(),new UTF8Encoding(false));w.Write(value);
 }
 static XDocument Load(ZipArchive z,string path){
  using var stream=(z.GetEntry(path)??throw new InvalidDataException("Missing Office part: "+path)).Open();
  return XDocument.Load(stream);
 }
 static string ColName(int x){
  if(x<1||x>16384)throw new InvalidDataException("Invalid column");
  string s="";while(x>0){x--;s=(char)('A'+x%26)+s;x/=26;}return s;
 }
 static int ColIndex(string s){
  int x=0;foreach(char c in s.ToUpperInvariant()){if(c<'A'||c>'Z')throw new InvalidDataException("Invalid column");x=checked(x*26+c-'A'+1);}return x;
 }
 static (int,int) Cell(string cell){
  string letters=new(cell.TakeWhile(char.IsLetter).ToArray()),numbers=new(cell.SkipWhile(char.IsLetter).ToArray());
  if(letters.Length==0||!int.TryParse(numbers,out int row)||row<1)throw new InvalidDataException("Invalid cell reference");
  return (row,ColIndex(letters));
 }
 static (int r1,int c1,int r2,int c2) Range(string spec){
  var a=spec.Split(':');var first=Cell(a[0]);var last=Cell(a.Length>1?a[1]:a[0]);
  if(first.Item1>last.Item1||first.Item2>last.Item2||last.Item1-first.Item1>999||last.Item2-first.Item2>99)throw new InvalidDataException("Range too large");
  return (first.Item1,first.Item2,last.Item1,last.Item2);
 }
 static (string sheet,XDocument xml) Sheet(ZipArchive z,string sheetName){
  var book=Load(z,"xl/workbook.xml");
  var sheets=book.Descendants(S+"sheet").ToArray();
  if(sheets.Length==0)throw new InvalidDataException("No worksheets");
  XElement sh;
  if(int.TryParse(sheetName,out var n)){
   if(n<0||n>=sheets.Length)throw new InvalidDataException("Worksheet index out of range");
   sh=sheets[n];
  }else sh=sheets.FirstOrDefault(x=>string.Equals((string?)x.Attribute("name"),sheetName,StringComparison.OrdinalIgnoreCase))??throw new InvalidDataException("Worksheet not found: "+sheetName);
  string relId=(string?)sh.Attribute(R+"id")??throw new InvalidDataException("Sheet relationship missing");
  var rels=Load(z,"xl/_rels/workbook.xml.rels");
  string target=(string?)(rels.Descendants(P+"Relationship").FirstOrDefault(x=>(string?)x.Attribute("Id")==relId)?.Attribute("Target"))??throw new InvalidDataException("Worksheet target missing");
  string path=target.TrimStart('/').Replace('\\','/');
  if(!path.StartsWith("xl/",StringComparison.OrdinalIgnoreCase))path="xl/"+path;
  if(path.Split('/').Any(x=>x==".."))throw new InvalidDataException("Invalid worksheet path");
  return (path,Load(z,path));
 }
 static (string sheet,string range) SplitSheetRange(string range,string sheet){
  int bang=range.LastIndexOf('!');
  if(bang<0)return (sheet,range);
  string prefix=range[..bang].Trim();
  if(prefix.StartsWith("'",StringComparison.Ordinal)&&prefix.EndsWith("'",StringComparison.Ordinal)&&prefix.Length>=2)prefix=prefix[1..^1].Replace("''","'",StringComparison.Ordinal);
  if(string.IsNullOrWhiteSpace(prefix))throw new InvalidDataException("Missing worksheet name in range");
  if(sheet!="0"&&!string.Equals(sheet,prefix,StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("Conflicting worksheet identifiers");
  return (prefix,range[(bang+1)..]);
 }
 static List<string> SharedStrings(ZipArchive z){
  if(z.GetEntry("xl/sharedStrings.xml")==null)return new();
  var doc=Load(z,"xl/sharedStrings.xml");
  return doc.Descendants(S+"si").Select(x=>string.Concat(x.Descendants(S+"t").Select(t=>t.Value))).ToList();
 }
 static string CellValue(XElement node,List<string> shared){
  string t=(string?)node.Attribute("t")??"";
  if(t=="inlineStr")return string.Concat(node.Descendants(S+"t").Select(x=>x.Value));
  string raw=(string?)node.Element(S+"v")??"";
  if(t=="s"&&int.TryParse(raw,out int k)&&k>=0&&k<shared.Count)return shared[k];
  return raw;
 }
 public static string ReadDocx(string path,JsonElement args){
  using var z=ZipFile.OpenRead(path);var doc=Load(z,"word/document.xml");
  int offset=Int(args,"offset",0),limit=Math.Clamp(Int(args,"length",1000),1,1000);
  bool requestedXml=args.TryGetProperty("options",out var opt)&&opt.ValueKind==JsonValueKind.Object&&opt.TryGetProperty("rawXml",out var raw)&&raw.ValueKind==JsonValueKind.True;
  if(requestedXml||offset!=0){
   var lines=doc.ToString().Replace("\r","",StringComparison.Ordinal).Split('\n');
   int start=offset>0?offset-1:offset<0?Math.Max(0,lines.Length+offset):0;
   string xml=string.Join("\n",lines.Skip(start).Take(limit));
   return xml.Length>60000?xml[..60000]:xml;
  }
  var body=doc.Root?.Element(W+"body")??throw new InvalidDataException("DOCX body missing");
  var elements=body.Elements().ToArray();
  var paragraphs=elements.Where(x=>x.Name==W+"p").ToArray();
  var tables=elements.Where(x=>x.Name==W+"tbl").ToArray();
  int images=z.Entries.Count(x=>x.FullName.StartsWith("word/media/",StringComparison.OrdinalIgnoreCase)&&!x.FullName.EndsWith("/"));
  var rows=new List<string>();
  rows.Add("DOCX Outline: "+elements.Length+" body children, "+paragraphs.Length+" paragraphs, "+tables.Length+" tables, "+images+" images");
  rows.Add("Edit with: edit_block(file, old_string, new_string); raw XML: offset=1 with length");
  for(int idx=0;idx<elements.Length;idx++){
   var el=elements[idx];
   if(el.Name==W+"p"){
    string content=string.Concat(el.Descendants(W+"t").Select(t=>t.Value));
    string style=(string?)el.Descendants(W+"pStyle").FirstOrDefault()?.Attribute(W+"val")??"";
    rows.Add("["+idx+"] w:p"+(style.Length>0?" style=\""+style+"\"":"")+"\n  <w:t xml:space=\"preserve\">"+content+"</w:t>");
   }else if(el.Name==W+"tbl"){
    var tableRows=el.Elements(W+"tr").Select(tr=>string.Join(" | ",tr.Elements(W+"tc").Select(tc=>string.Concat(tc.Descendants(W+"t").Select(t=>t.Value)))));
    rows.Add("["+idx+"] w:tbl rows="+el.Elements(W+"tr").Count()+"\n"+string.Join("\n",tableRows));
   }else if(el.Name==W+"sectPr")rows.Add("["+idx+"] w:sectPr (section properties)");
  }
  string output=string.Join("\n",rows);
  return output.Length>60000?output[..60000]:output;
 }
 public static string ReadXlsx(string path,JsonElement args){
  var (sheetName,range)=SplitSheetRange(Text(args,"range"),Text(args,"sheet","0"));
  using var z=ZipFile.OpenRead(path);var (_,sheet)=Sheet(z,sheetName);var shared=SharedStrings(z);
  var nodes=sheet.Descendants(S+"c").Where(c=>c.Attribute("r")!=null).ToDictionary(c=>(string)c.Attribute("r")!,c=>c,StringComparer.OrdinalIgnoreCase);
  if(range.Length==0){
   var populated=nodes.Keys.Select(Cell).ToArray();
   if(populated.Length==0)return "[]";
   int start=Math.Max(1,Int(args,"offset",0)+1),length=Math.Clamp(Int(args,"length",100),1,500);
   int lastRow=populated.Max(x=>x.Item1),lastCol=populated.Max(x=>x.Item2);
   if(start>lastRow)return "[]";
   range="A"+start+":"+ColName(Math.Min(lastCol,100))+(Math.Min(lastRow,start+length-1));
  }
  var (r1,c1,r2,c2)=Range(range);
  // Preserve native Excel cell types (numbers, booleans and strings) in JSON.
  using var output=new MemoryStream();
  using(var writer=new Utf8JsonWriter(output)){
   writer.WriteStartArray();
   for(int i=r1;i<=r2;i++){
    writer.WriteStartArray();
    for(int j=c1;j<=c2;j++){
     if(!nodes.TryGetValue(ColName(j)+i,out var cell)){writer.WriteStringValue("");continue;}
     string kind=(string?)cell.Attribute("t")??"";
     string raw=(string?)cell.Element(S+"v")??"";
     if(kind=="b"&&(raw=="0"||raw=="1"))writer.WriteBooleanValue(raw=="1");
     else if((kind==""||kind=="n")&&raw.Length>0&&decimal.TryParse(raw,System.Globalization.NumberStyles.Float,System.Globalization.CultureInfo.InvariantCulture,out _)){
      try{writer.WriteRawValue(raw,skipInputValidation:false);}catch{writer.WriteStringValue(raw);}
     }else writer.WriteStringValue(CellValue(cell,shared));
    }
    writer.WriteEndArray();
   }
   writer.WriteEndArray();
  }
  string json=System.Text.Encoding.UTF8.GetString(output.ToArray());
  if(json.Length>60000)throw new InvalidDataException("Range response too large");
  return json;
 }
 public static string CreateDocx(string path,string markdown){
  if(File.Exists(path))throw new IOException("Output exists");Directory.CreateDirectory(Path.GetDirectoryName(path)!);
  string body=string.Join("",markdown.Replace("\r","").Split('\n').Select(line=>{
   string style=line.StartsWith("### ")?"Heading3":line.StartsWith("## ")?"Heading2":line.StartsWith("# ")?"Heading1":null!;
   if(style!=null)line=line[(style=="Heading1"?2:style=="Heading2"?3:4)..];
   string ppr=style!=null?"<w:pPr><w:pStyle w:val=\""+style+"\"/></w:pPr>":"";
   return "<w:p>"+ppr+"<w:r><w:t xml:space=\"preserve\">"+XmlEscape(line)+"</w:t></w:r></w:p>";
  }));
  using(var z=ZipFile.Open(path,ZipArchiveMode.Create)){
   Add(z,"[Content_Types].xml","<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>");
   Add(z,"_rels/.rels","<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>");
   Add(z,"word/document.xml","<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>"+body+"<w:sectPr/></w:body></w:document>");
  }
  return "docx_created="+path;
 }
 public static string CreateXlsx(string path,JsonElement content){
  if(File.Exists(path))throw new IOException("Output exists");Directory.CreateDirectory(Path.GetDirectoryName(path)!);
  if(content.ValueKind!=JsonValueKind.Array)throw new InvalidDataException("Excel content must be a JSON 2D array");
  var rows=content.EnumerateArray().ToArray();if(rows.Length>1000)throw new InvalidDataException("1000 rows maximum");
  var body=new StringBuilder();
  for(int r=0;r<rows.Length;r++){
   if(rows[r].ValueKind!=JsonValueKind.Array)throw new InvalidDataException("Expected row array");
   var cells=rows[r].EnumerateArray().ToArray();if(cells.Length>100)throw new InvalidDataException("100 columns maximum");
   body.Append("<row r=\"").Append(r+1).Append("\">");
   for(int c=0;c<cells.Length;c++){string addr=ColName(c+1)+(r+1),v=cells[c].ToString();var kind=cells[c].ValueKind;
    if(kind==JsonValueKind.Number)body.Append("<c r=\"").Append(addr).Append("\"><v>").Append(XmlEscape(v)).Append("</v></c>");
    else if(kind==JsonValueKind.True||kind==JsonValueKind.False)body.Append("<c r=\"").Append(addr).Append("\" t=\"b\"><v>").Append(kind==JsonValueKind.True?"1":"0").Append("</v></c>");
    else body.Append("<c r=\"").Append(addr).Append("\" t=\"inlineStr\"><is><t>").Append(XmlEscape(v)).Append("</t></is></c>");
   }body.Append("</row>");
  }
  using(var z=ZipFile.Open(path,ZipArchiveMode.Create)){
   Add(z,"[Content_Types].xml","<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>");
   Add(z,"_rels/.rels","<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>");
   Add(z,"xl/workbook.xml","<?xml version=\"1.0\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>");
   Add(z,"xl/_rels/workbook.xml.rels","<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>");
   Add(z,"xl/worksheets/sheet1.xml","<?xml version=\"1.0\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>"+body+"</sheetData></worksheet>");
  }
  return "xlsx_created="+path;
 }
 // Edits text that Word has split across differently formatted w:r/w:t runs.
 // Keep every run and its formatting; only replace the visible characters.
 static void ReplaceDocxTextRuns(XDocument doc,string original,string replacement,int expected){
  if(original.Length==0)throw new InvalidDataException("Nonempty old_string required");
  var matches=new List<(List<XElement> texts,List<int> positions)>();
  int total=0;
  foreach(var paragraph in doc.Descendants(W+"p")){
   var texts=paragraph.Descendants(W+"t").ToList();
   if(texts.Count==0)continue;
   string combined=string.Concat(texts.Select(t=>t.Value));
   var positions=new List<int>();
   int start=0,index;
   while((index=combined.IndexOf(original,start,StringComparison.Ordinal))>=0){
    positions.Add(index);start=index+original.Length;
   }
   if(positions.Count>0){total+=positions.Count;matches.Add((texts,positions));}
  }
  if(total!=expected)throw new InvalidDataException("Expected "+expected+" replacements; found "+total);
  foreach(var (texts,positions) in matches){
   foreach(int start in positions.OrderByDescending(x=>x)){
    int finish=start+original.Length,offset=0,first=-1,last=-1,from=0,to=0;
    for(int i=0;i<texts.Count;i++){
     int next=offset+texts[i].Value.Length;
     if(first<0&&start<next){first=i;from=start-offset;}
     if(first>=0&&finish<=next){last=i;to=finish-offset;break;}
     offset=next;
    }
    if(first<0||last<0)throw new InvalidDataException("Could not align Word text runs");
    string left=texts[first].Value[..from],right=texts[last].Value[to..];
    if(first==last)texts[first].Value=left+replacement+right;
    else{
     texts[first].Value=left+replacement;
     for(int i=first+1;i<last;i++)texts[i].Value="";
     texts[last].Value=right;
    }
    // Preserve whitespace according to OOXML rules.
    foreach(var text in first==last?new[]{texts[first]}:new[]{texts[first],texts[last]}){
     if(text.Value.StartsWith(" ",StringComparison.Ordinal)||text.Value.EndsWith(" ",StringComparison.Ordinal))
      text.SetAttributeValue(XNamespace.Xml+"space","preserve");
    }
   }
  }
 }
 static int CountDocxVisibleMatches(XDocument doc,string target){
  int found=0;
  foreach(var paragraph in doc.Descendants(W+"p")){
   string text=string.Concat(paragraph.Descendants(W+"t").Select(t=>t.Value));
   int offset=0,index;
   while((index=text.IndexOf(target,offset,StringComparison.Ordinal))>=0){
    found++;offset=index+target.Length;
   }
  }
  return found;
 }
 static (string entry,XDocument doc) ResolveDocxTextPart(ZipArchive zip,XDocument body,string original,int expected){
  int bodyHits=CountDocxVisibleMatches(body,original);
  if(bodyHits!=0)return ("word/document.xml",body);
  // Equivalent to Desktop Commander: search headers and footers only if the document body has no match.
  var candidates=new List<(string name,XDocument document,int count)>();
  foreach(var item in zip.Entries){
   string name=item.FullName;
   if(!System.Text.RegularExpressions.Regex.IsMatch(name,@"^word/(?:header|footer)[0-9]+\.xml$",System.Text.RegularExpressions.RegexOptions.IgnoreCase))
    continue;
   var xml=Load(zip,name);
   int count=CountDocxVisibleMatches(xml,original);
   if(count>0)candidates.Add((name,xml,count));
  }
  if(candidates.Count==1)return (candidates[0].name,candidates[0].document);
  if(candidates.Count>1)throw new InvalidDataException("Ambiguous text across multiple Word header/footer parts");
  return ("word/document.xml",body);
 }
 public static string EditOffice(string path,JsonElement args){
  if(!File.Exists(path))throw new FileNotFoundException("Source missing");
  string extension=Path.GetExtension(path).ToLowerInvariant();
  string newXml,entry;
  using(var z=ZipFile.OpenRead(path)){
   if(extension==".docx"){
    entry="word/document.xml";var doc=Load(z,entry);
    string original=Text(args,"old_string"),replacement=Text(args,"new_string");
    if(original.Length==0)throw new InvalidDataException("Nonempty old_string required");
    int expected=Int(args,"expected_replacements",1);
    if(expected<1||expected>100)throw new InvalidDataException("Expected replacements must be between 1 and 100");
    if(original.TrimStart().StartsWith("<",StringComparison.Ordinal)){
     string xml=doc.ToString();
     int count=(xml.Length-xml.Replace(original,"",StringComparison.Ordinal).Length)/original.Length;
     if(count!=expected)throw new InvalidDataException("Expected "+expected+" XML fragments; found "+count);
     string edited=xml.Replace(original,replacement,StringComparison.Ordinal);
     var checkedXml=XDocument.Parse(edited,LoadOptions.PreserveWhitespace);
     if(checkedXml.Root?.Name!=W+"document")throw new InvalidDataException("Invalid document root after XML edit");
     newXml=checkedXml.ToString(SaveOptions.DisableFormatting);
    }else{
     (entry,doc)=ResolveDocxTextPart(z,doc,original,expected);
     ReplaceDocxTextRuns(doc,original,replacement,expected);
     newXml=doc.ToString(SaveOptions.DisableFormatting);
    }
   }else if(extension==".xlsx"||extension==".xlsm"){
    var (sheetName,range)=SplitSheetRange(Text(args,"range"),Text(args,"sheet","0"));
    (entry,var doc)=Sheet(z,sheetName);
    if(range.Length==0)throw new InvalidDataException("Excel range required");
    if(!args.TryGetProperty("content",out var content)||content.ValueKind!=JsonValueKind.Array)throw new InvalidDataException("Excel content must be a JSON 2D array");
    var (r1,c1,r2,c2)=Range(range);var rows=content.EnumerateArray().ToArray();
    if(rows.Length!=r2-r1+1)throw new InvalidDataException("Excel row count mismatch");
    var sheetData=doc.Descendants(S+"sheetData").First();
    for(int i=0;i<rows.Length;i++){
     var cells=rows[i].EnumerateArray().ToArray();if(cells.Length!=c2-c1+1)throw new InvalidDataException("Excel column count mismatch");
     int rowIndex=r1+i;
     var row=sheetData.Elements(S+"row").FirstOrDefault(x=>(int?)x.Attribute("r")==rowIndex);
     if(row==null){
     row=new XElement(S+"row",new XAttribute("r",rowIndex));
     var nextRow=sheetData.Elements(S+"row").FirstOrDefault(x=>(int?)x.Attribute("r")>rowIndex);
     if(nextRow==null)sheetData.Add(row);else nextRow.AddBeforeSelf(row);
    }
     for(int j=0;j<cells.Length;j++){
      string coord=ColName(c1+j)+rowIndex;var cell=row.Elements(S+"c").FirstOrDefault(x=>(string?)x.Attribute("r")==coord);
      if(cell==null){
       cell=new XElement(S+"c",new XAttribute("r",coord));
       var nextCell=row.Elements(S+"c").FirstOrDefault(x=>{
        string address=(string?)x.Attribute("r")??"";
        return address.Length>0&&Cell(address).Item2>c1+j;
       });
       if(nextCell==null)row.Add(cell);else nextCell.AddBeforeSelf(cell);
      }
      cell.RemoveNodes();cell.Attribute("t")?.Remove();
      var val=cells[j];if(val.ValueKind==JsonValueKind.Number)cell.Add(new XElement(S+"v",val.ToString()));
      else if(val.ValueKind==JsonValueKind.True||val.ValueKind==JsonValueKind.False){
       cell.SetAttributeValue("t","b");cell.Add(new XElement(S+"v",val.ValueKind==JsonValueKind.True?"1":"0"));
      }else{cell.SetAttributeValue("t","inlineStr");cell.Add(new XElement(S+"is",new XElement(S+"t",val.ToString())));}
     }
    }
    newXml=doc.ToString(SaveOptions.DisableFormatting);
   }else throw new InvalidDataException("Office edit supports DOCX/XLSX/XLSM only");
  }
  string tmp=path+"."+Guid.NewGuid().ToString("N")+".tmp";
  try{
   using(var src=ZipFile.OpenRead(path))using(var dst=ZipFile.Open(tmp,ZipArchiveMode.Create)){
    foreach(var e in src.Entries){
     if(e.FullName==entry)Add(dst,e.FullName,newXml);
     else{var output=dst.CreateEntry(e.FullName,CompressionLevel.Optimal);using var input=e.Open();using var target=output.Open();input.CopyTo(target);}
    }
   }
   File.Move(tmp,path,true);
  }finally{if(File.Exists(tmp))File.Delete(tmp);}
  return "office_edit_ok="+path;
 }
}
