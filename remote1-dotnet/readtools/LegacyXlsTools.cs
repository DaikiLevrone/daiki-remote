using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Globalization;
using ExcelDataReader;

// Read-only compatibility for compound binary BIFF XLS (1990s-2003).
// No Office installation or additional resident process is required.
internal static class LegacyXlsTools {
 static string Get(JsonElement obj,string name,string fallback="")=>
   obj.ValueKind==JsonValueKind.Object&&obj.TryGetProperty(name,out var value)&&value.ValueKind==JsonValueKind.String?
   value.GetString()??fallback:fallback;
 static int Int(JsonElement obj,string name,int fallback)=>
   obj.ValueKind==JsonValueKind.Object&&obj.TryGetProperty(name,out var value)&&value.TryGetInt32(out var i)?i:fallback;
 static (int row,int col) Cell(string text){
  string col=string.Concat(text.TakeWhile(char.IsLetter));
  string row=string.Concat(text.SkipWhile(char.IsLetter));
  if(col.Length==0||!int.TryParse(row,out var r)||r<1||r>1048576)
   throw new InvalidDataException("Invalid XLS cell reference");
  int c=0;
  foreach(var ch in col.ToUpperInvariant()){
   if(ch<'A'||ch>'Z')throw new InvalidDataException("Invalid XLS column");
   c=checked(c*26+(ch-'A'+1));
  }
  if(c>16384)throw new InvalidDataException("XLS column out of bounds");
  return (r,c);
 }
 static (int r1,int c1,int r2,int c2) Range(string value){
  var halves=value.Split(':');
  if(halves.Length>2)throw new InvalidDataException("Invalid XLS range");
  var a=Cell(halves[0]);var b=Cell(halves.Length==2?halves[1]:halves[0]);
  if(a.row>b.row||a.col>b.col||b.row-a.row>=1000||b.col-a.col>=100)
   throw new InvalidDataException("XLS range too large");
  return (a.row,a.col,b.row,b.col);
 }
 public static string Read(string path,JsonElement args){
  var f=new FileInfo(path);
  if(!f.Exists)throw new FileNotFoundException("XLS file not found",path);
  if(f.Length>25L*1024*1024)throw new InvalidDataException("Legacy XLS exceeds 25 MiB");
  string sheetName=Get(args,"sheet","0"),range=Get(args,"range");
  int bang=range.LastIndexOf('!');
  if(bang>=0){
   string named=range[..bang].Trim();
   if(named.StartsWith("'")&&named.EndsWith("'")&&named.Length>=2)
    named=named[1..^1].Replace("''","'",StringComparison.Ordinal);
   if(sheetName!="0"&&!string.Equals(sheetName,named,StringComparison.OrdinalIgnoreCase))
    throw new InvalidDataException("Conflicting XLS sheet identifiers");
   sheetName=named;range=range[(bang+1)..];
  }
  Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
  using var stream=File.OpenRead(path);
  using var reader=ExcelReaderFactory.CreateReader(stream);
  bool matched=false;
  int index=0;
  do{
   if((int.TryParse(sheetName,out int numeric)&&numeric==index)||
      (!int.TryParse(sheetName,out _)&&string.Equals(reader.Name,sheetName,StringComparison.OrdinalIgnoreCase))){
    matched=true;break;
   }
   index++;
  }while(reader.NextResult());
  if(!matched)throw new InvalidDataException("Legacy XLS worksheet not found");
  int r1,c1,r2,c2;
  if(range.Length==0){
   r1=Math.Max(1,Int(args,"offset",0)+1);
   r2=Math.Min(65536,r1+Math.Clamp(Int(args,"length",100),1,500)-1);
   c1=1;c2=Math.Clamp(reader.FieldCount,1,100);
  }else{(r1,c1,r2,c2)=Range(range);}
  using var output=new MemoryStream();
  using(var json=new Utf8JsonWriter(output)){
   json.WriteStartArray();
   int row=0;
   while(reader.Read()){
    row++;
    if(row<r1)continue;
    if(row>r2)break;
    json.WriteStartArray();
    for(int c=c1;c<=c2;c++){
     object? val=c-1<reader.FieldCount?reader.GetValue(c-1):null;
     switch(val){
      case null:json.WriteStringValue("");break;
      case bool v:json.WriteBooleanValue(v);break;
      case int v:json.WriteNumberValue(v);break;
      case long v:json.WriteNumberValue(v);break;
      case short v:json.WriteNumberValue(v);break;
      case double v when double.IsFinite(v):json.WriteNumberValue(v);break;
      case float v when float.IsFinite(v):json.WriteNumberValue(v);break;
      case decimal v:json.WriteNumberValue(v);break;
      case DateTime v:json.WriteStringValue(v.ToString("O",CultureInfo.InvariantCulture));break;
      case TimeSpan v:json.WriteStringValue(v.ToString("c",CultureInfo.InvariantCulture));break;
      default:json.WriteStringValue(Convert.ToString(val,CultureInfo.InvariantCulture)??"");break;
     }
    }
    json.WriteEndArray();
    if(output.Length>60000)throw new InvalidDataException("Legacy XLS response exceeds 60 KiB");
   }
   json.WriteEndArray();
  }
  if(output.Length>60000)throw new InvalidDataException("Legacy XLS response exceeds 60 KiB");
  return Encoding.UTF8.GetString(output.ToArray());
 }
}
