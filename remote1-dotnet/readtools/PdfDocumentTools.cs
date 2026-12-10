using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Collections.Generic;
using UglyToad.PdfPig;
using UglyToad.PdfPig.DocumentLayoutAnalysis.TextExtractor;
using UglyToad.PdfPig.Writer;
using UglyToad.PdfPig.Core;
using UglyToad.PdfPig.Content;
using UglyToad.PdfPig.Fonts.Standard14Fonts;

internal static class PdfDocumentTools {
 static int Number(JsonElement a,string name,int fallback) => a.TryGetProperty(name,out var x)&&x.ValueKind==JsonValueKind.Number&&x.TryGetInt32(out var value)?value:fallback;

 public static string ReadPdf(string path,JsonElement args){
  var file=new FileInfo(path);
  if(!file.Exists)throw new FileNotFoundException("PDF not found");
  if(file.Length>50L*1024*1024)throw new InvalidDataException("PDF exceeds 50 MiB; use a smaller document");
  using var doc=PdfDocument.Open(path);
  int total=doc.NumberOfPages;
  int offset=Number(args,"offset",0);
  int limit=Math.Clamp(Number(args,"length",total==0?1:Math.Min(total,25)),1,100);
  int from=offset<0?Math.Max(0,total+offset):offset;
  if(from>total)from=total;
  var sb=new StringBuilder();
  sb.Append("PDF file: ").Append(Path.GetFileName(path)).Append(" (").Append(total).Append(" pages)").AppendLine();
  for(int n=from;n<Math.Min(total,from+limit);n++){
   var page=doc.GetPage(n+1);
   string text=ContentOrderTextExtractor.GetText(page).Trim();
   string section="\n<!-- Page: "+(n+1)+" -->\n"+(text.Length>0?text:"[No extractable text on this page; it may be scanned or image-only.]")+"\n";
   if(Encoding.UTF8.GetByteCount(sb.ToString())+Encoding.UTF8.GetByteCount(section)>60000){
    sb.Append("\n[Output truncated at 60 KiB; narrow offset/length]\n");
    break;
   }
   sb.Append(section);
  }
  return sb.ToString();
 }

 static IEnumerable<string> Wrap(string value,int width){
  if(string.IsNullOrEmpty(value)){yield return "";yield break;}
  var words=value.Split(' ',StringSplitOptions.RemoveEmptyEntries);
  var line=new StringBuilder();
  foreach(var word in words){
   if(word.Length>width)throw new InvalidDataException("PDF text contains an unbreakable word exceeding the line width");
   if(line.Length+word.Length+1>width&&line.Length>0){yield return line.ToString();line.Clear();}
   if(line.Length>0)line.Append(' ');
   line.Append(word);
  }
  if(line.Length>0)yield return line.ToString();
 }

 public static string WriteMarkdown(string path,string markdown){
  if(!path.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("Output must end in .pdf");
  if(File.Exists(path))throw new IOException("Output PDF already exists");
  if(string.IsNullOrWhiteSpace(markdown)||markdown.Length>100000)throw new InvalidDataException("PDF content must be nonempty and at most 100000 characters");
  try{
  var builder=new PdfDocumentBuilder();
  var regular=builder.AddStandard14Font(Standard14Font.Helvetica);
  var bold=builder.AddStandard14Font(Standard14Font.HelveticaBold);
  var fallback=builder.AddStandard14Font(Standard14Font.TimesRoman);
  var fallbackBold=builder.AddStandard14Font(Standard14Font.TimesBold);
  var page=builder.AddPage(PageSize.A4);
  double y=page.PageSize.Top-55;
  int pages=1;
  void NewPage(){
   if(pages>=50)throw new InvalidDataException("Maximum 50 PDF pages per file");
   page=builder.AddPage(PageSize.A4);pages++;y=page.PageSize.Top-55;
  }
  foreach(var raw in markdown.Replace("\r","",StringComparison.Ordinal).Split('\n')){
   string line=raw.Trim();
   if(line=="\f"||line.Equals("---PAGEBREAK---",StringComparison.OrdinalIgnoreCase)||line.Contains("page-break-before: always",StringComparison.OrdinalIgnoreCase)){NewPage();continue;}
   if(line.StartsWith("![",StringComparison.Ordinal))throw new InvalidDataException("Embedded images are not supported by the portable PDF writer");
   int size=11;bool heavy=false;
   if(line.StartsWith("# ")){size=22;heavy=true;line=line[2..];}
   else if(line.StartsWith("## ")){size=17;heavy=true;line=line[3..];}
   else if(line.StartsWith("### ")){size=14;heavy=true;line=line[4..];}
   else if(line.StartsWith("- ")||line.StartsWith("* ")){line="  - "+line[2..];}
   line=line.Replace("**","",StringComparison.Ordinal).Replace("__","",StringComparison.Ordinal);
   if(line.Length==0){y-=size/2+3;continue;}
   foreach(var part in Wrap(line,size>16?48:size>12?65:89)){
    if(y<65)NewPage();
    try{page.AddText(part,size,new PdfPoint(46,y),heavy?bold:regular);}
    catch(Exception e)when(e is ArgumentException or InvalidOperationException){
     try{page.AddText(part,size,new PdfPoint(46,y),heavy?fallbackBold:fallback);}
     catch(Exception e2)when(e2 is ArgumentException or InvalidOperationException){
      throw new InvalidDataException("Unsupported PDF glyph; an embedded Unicode font is required",e2);
     }
    }
    y-=size+6;
   }
  }
  var data=builder.Build();
  if(data.Length>16*1024*1024)throw new InvalidDataException("Output PDF exceeds 16 MiB");
  Directory.CreateDirectory(Path.GetDirectoryName(path)??throw new InvalidDataException("Invalid PDF output directory"));
  File.WriteAllBytes(path,data);
  return "pdf_created="+path+";pages="+pages+";bytes="+data.Length;
  }catch(InvalidDataException ex)when(ex.Message.StartsWith("Unsupported PDF glyph",StringComparison.Ordinal)){
   return WriteUnicodePdf(path,markdown);
  }
 }
 static string WriteUnicodePdf(string path,string markdown){
  // Unicode fallback: Windows-installed Arial; no bundled font or resident process.
  PdfSharp.Fonts.GlobalFontSettings.UseWindowsFontsUnderWindows=true;
  using var document=new PdfSharp.Pdf.PdfDocument();
  PdfSharp.Drawing.XGraphics? graphics=null;
  var fonts=new Dictionary<int,PdfSharp.Drawing.XFont>();
  double y=55;int pages=0;
  void NewPage(){
   graphics?.Dispose();
   if(pages>=50)throw new InvalidDataException("Maximum 50 PDF pages per file");
   var next=document.AddPage();next.Size=PdfSharp.PageSize.A4;
   graphics=PdfSharp.Drawing.XGraphics.FromPdfPage(next);pages++;y=55;
  }
  try{
   NewPage();
   foreach(var raw in markdown.Replace("\r","",StringComparison.Ordinal).Split('\n')){
    string line=raw.Trim();
    if(line=="\f"||line.Equals("---PAGEBREAK---",StringComparison.OrdinalIgnoreCase)||
       line.Contains("page-break-before: always",StringComparison.OrdinalIgnoreCase)){NewPage();continue;}
    if(line.StartsWith("![",StringComparison.Ordinal))throw new InvalidDataException("Embedded images not supported by portable PDF writer");
    int size=11;bool heavy=false;
    if(line.StartsWith("# ")){size=22;heavy=true;line=line[2..];}
    else if(line.StartsWith("## ")){size=17;heavy=true;line=line[3..];}
    else if(line.StartsWith("### ")){size=14;heavy=true;line=line[4..];}
    else if(line.StartsWith("- ")||line.StartsWith("* ")){line="  - "+line[2..];}
    line=line.Replace("**","",StringComparison.Ordinal).Replace("__","",StringComparison.Ordinal);
    if(line.Length==0){y+=size/2+3;continue;}
    foreach(var part in Wrap(line,size>16?48:size>12?65:89)){
     if(y>750)NewPage();
     int fontKey=size*(heavy?-1:1);
     if(!fonts.TryGetValue(fontKey,out var font)){
      font=new PdfSharp.Drawing.XFont("Arial",size,heavy?PdfSharp.Drawing.XFontStyleEx.Bold:PdfSharp.Drawing.XFontStyleEx.Regular);
      fonts[fontKey]=font;
     }
     graphics!.DrawString(part,font,PdfSharp.Drawing.XBrushes.Black,new PdfSharp.Drawing.XPoint(46,y));
     y+=size+6;
    }
   }
  }finally{graphics?.Dispose();}
  Directory.CreateDirectory(Path.GetDirectoryName(path)??throw new InvalidDataException("Invalid PDF output directory"));
  document.Save(path);
  var sizeBytes=new FileInfo(path).Length;
  if(sizeBytes>16*1024*1024){File.Delete(path);throw new InvalidDataException("Output PDF exceeds 16 MiB");}
  return "pdf_created="+path+";pages="+pages+";bytes="+sizeBytes+";unicode=true";
 }
}
