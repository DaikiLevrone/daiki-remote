using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Text.Json;
using UglyToad.PdfPig;
using UglyToad.PdfPig.Writer;

internal static class PdfPageEditor {
 internal static string Edit(string path,string output,JsonElement operations,Func<string,string> safe){
  path=safe(path);output=safe(output);
  if(!path.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase)||!output.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase))
   throw new InvalidDataException("PDF paths must end in .pdf");
  if(string.Equals(path,output,StringComparison.OrdinalIgnoreCase)||File.Exists(output))
   throw new IOException("Output must be a new PDF file; original document remains unchanged");
  if(!File.Exists(path))throw new FileNotFoundException("Source PDF missing");
  if(operations.ValueKind!=JsonValueKind.Array||operations.GetArrayLength()<1||operations.GetArrayLength()>60)
   throw new InvalidDataException("Expected 1 to 60 PDF edit operations");
  var sources=new Dictionary<string,PdfDocument>(StringComparer.OrdinalIgnoreCase);
  var temporaries=new List<string>();
  try {
   PdfDocument Open(string source){
    source=safe(source);
    if(!source.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase)||new FileInfo(source).Length>50L*1024*1024)
     throw new InvalidDataException("Invalid source PDF (maximum 50 MiB)");
    if(!sources.TryGetValue(source,out var doc)){doc=PdfDocument.Open(source);sources[source]=doc;}
    return doc;
   }
   var sourceDoc=Open(path);
   var pages=Enumerable.Range(1,sourceDoc.NumberOfPages).Select(i=>(source:path,page:i)).ToList();
   foreach(var op in operations.EnumerateArray()){
    if(op.ValueKind!=JsonValueKind.Object||!op.TryGetProperty("type",out var t)||t.ValueKind!=JsonValueKind.String)
     throw new InvalidDataException("Missing operation type");
    string type=t.GetString()??"";
    if(type=="delete"){
     if(!op.TryGetProperty("pageIndexes",out var indexes)||indexes.ValueKind!=JsonValueKind.Array)
      throw new InvalidDataException("Delete requires pageIndexes");
     var selected=indexes.EnumerateArray().Select(x=>x.GetInt32()).ToArray();
     if(selected.Length==0||selected.Distinct().Count()!=selected.Length||selected.Any(i=>i<0||i>=pages.Count))
      throw new InvalidDataException("Invalid delete page indexes");
     foreach(int i in selected.OrderByDescending(i=>i))pages.RemoveAt(i);
    }else if(type=="insert"){
     if(!op.TryGetProperty("pageIndex",out var at)||!at.TryGetInt32(out int index)||index<0||index>pages.Count)
      throw new InvalidDataException("Invalid insert pageIndex");
     bool md=op.TryGetProperty("markdown",out var markdown)&&markdown.ValueKind==JsonValueKind.String;
     bool pdf=op.TryGetProperty("sourcePdfPath",out var pdfpath)&&pdfpath.ValueKind==JsonValueKind.String;
     bool rendered=op.TryGetProperty("renderedPdfBase64",out var pdfData)&&pdfData.ValueKind==JsonValueKind.String;
     if((md?1:0)+(pdf?1:0)+(rendered?1:0)!=1)throw new InvalidDataException("Provide exactly one of markdown, sourcePdfPath or renderedPdfBase64");
     string insertPath;
     if(rendered){
      insertPath=safe(Path.Combine(Path.GetDirectoryName(output)!,".daiki-pdf-"+Guid.NewGuid().ToString("N")+".pdf"));
      string encoded=pdfData.GetString()??"";
      if(encoded.Length>20*1024*1024)throw new InvalidDataException("Rendered PDF exceeds 15 MiB");
      byte[] bytes;
      try{bytes=Convert.FromBase64String(encoded);}catch(FormatException){throw new InvalidDataException("Invalid rendered PDF encoding");}
      if(bytes.Length<8||bytes.Length>15*1024*1024||bytes[0]!=37||bytes[1]!=80||bytes[2]!=68||bytes[3]!=70||bytes[4]!=45)
       throw new InvalidDataException("Invalid rendered PDF bytes");
      temporaries.Add(insertPath);
      using(var dest=new FileStream(insertPath,FileMode.CreateNew,FileAccess.Write,FileShare.None))dest.Write(bytes);
     }else if(md){
      insertPath=safe(Path.Combine(Path.GetDirectoryName(output)!,".daiki-pdf-"+Guid.NewGuid().ToString("N")+".pdf"));
      temporaries.Add(insertPath);
      PdfDocumentTools.WriteMarkdown(insertPath,markdown.GetString()??"");
     }else{
      insertPath=safe(pdfpath.GetString()??"");
     }
     var insert=Open(insertPath);
     if(insert.NumberOfPages<1)throw new InvalidDataException("Empty inserted PDF");
     pages.InsertRange(index,Enumerable.Range(1,insert.NumberOfPages).Select(i=>(source:insertPath,page:i)));
    }else{
     throw new InvalidDataException("Unsupported PDF edit operation: "+type);
    }
    if(pages.Count>100)throw new InvalidDataException("Edited PDF would exceed 100 pages");
   }
   if(pages.Count==0)throw new InvalidDataException("Edited PDF must retain at least one page");
   var builder=new PdfDocumentBuilder();
   foreach(var item in pages)builder.AddPage(Open(item.source),item.page);
   var outputBytes=builder.Build();
   if(outputBytes.Length>50*1024*1024)throw new InvalidDataException("Resulting PDF exceeds 50 MiB");
   Directory.CreateDirectory(Path.GetDirectoryName(output)!);
   string pending=Path.Combine(Path.GetDirectoryName(output)!,".daiki-pdf-out-"+Guid.NewGuid().ToString("N")+".tmp");
   try{
    using(var dest=new FileStream(pending,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
     dest.Write(outputBytes);
     dest.Flush(true);
    }
    // Atomic publish without overwriting a file created in the meantime.
    File.Move(pending,output);
   }finally{if(File.Exists(pending))File.Delete(pending);}
   return "pdf_edited="+output+";pages="+pages.Count+";bytes="+outputBytes.Length;
  }finally {
   foreach(var doc in sources.Values)doc.Dispose();
   foreach(var pathTemp in temporaries){try{if(File.Exists(pathTemp))File.Delete(pathTemp);}catch{}}
  }
 }
}
