using System;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Diagnostics;
using System.Collections.Generic;
using System.Text.Json.Serialization;
internal record RTClient(string name,string type);
internal record RTSystem(string os,string machine,string runtime);
internal record RTConfig(string version,string[] blockedCommands,string defaultShell,string[] allowedDirectories,int fileReadLineLimit,int fileWriteLineLimit,int searchMaxResults,bool telemetryEnabled,RTClient currentClient,string[] clientHistory,RTSystem systemInfo,string[] allowedRoots,string jobRoot);
[JsonSerializable(typeof(RTConfig))]
[JsonSerializable(typeof(string[]))]
[JsonSerializable(typeof(List<List<string>>))]
internal partial class RTJsonContext : JsonSerializerContext {}
class Program {
 static readonly string[] DefaultBlockedCommands={"mkfs","format","mount","umount","fdisk","dd","parted","diskpart","sudo","su","passwd","adduser","useradd","usermod","groupadd","chsh","visudo","shutdown","reboot","halt","poweroff","init","iptables","firewall","netsh","sfc","bcdedit","reg","net","sc","runas","cipher","takeown"};
 static string DefaultBlockedJson=>JsonSerializer.Serialize(DefaultBlockedCommands,RTJsonContext.Default.StringArray);
 static string[] roots=[];
 static bool allLocalVolumes=false;
 static bool IsMountedLocalVolume(string path){
  string? volume=Path.GetPathRoot(path);
  if(volume is null||volume.Length!=3||!char.IsLetter(volume[0])||volume[1]!=':'||volume[2]!=Path.DirectorySeparatorChar)return false;
  foreach(var disk in DriveInfo.GetDrives()){
   try{
    if((disk.DriveType==DriveType.Fixed||disk.DriveType==DriveType.Removable)&&disk.Name.Equals(volume,StringComparison.OrdinalIgnoreCase))return true;
   }catch(IOException){}
  }
  return false;
 }
 static string Safe(string p) {
  if(!Path.IsPathFullyQualified(p))throw new UnauthorizedAccessException("Absolute paths required");
  p=Path.GetFullPath(p);
  if(!roots.Any(r=>p.Equals(r,StringComparison.OrdinalIgnoreCase)||p.StartsWith(r+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))&&!(allLocalVolumes&&IsMountedLocalVolume(p)))throw new UnauthorizedAccessException("Outside allowed roots");
  if(!string.IsNullOrEmpty(State)){
   var cfg=Path.Combine(State,"setting_allowedDirectories.txt");
   if(File.Exists(cfg)){
    using var list=JsonDocument.Parse(File.ReadAllText(cfg));
    var allowed=list.RootElement.EnumerateArray().Select(x=>Path.GetFullPath(x.GetString()??"").TrimEnd(Path.DirectorySeparatorChar)).ToArray();
    if(allowed.Length>0&&!allowed.Any(r=>p.Equals(r,StringComparison.OrdinalIgnoreCase)||p.StartsWith(r+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)))throw new UnauthorizedAccessException("Outside configured allowedDirectories");
   }
  }
  for(string? q=p;q!=null;q=Path.GetDirectoryName(q))if((File.Exists(q)||Directory.Exists(q))&&(File.GetAttributes(q)&FileAttributes.ReparsePoint)!=0)throw new UnauthorizedAccessException("Reparse point rejected");
  return p;
 }
 static string Str(JsonElement args,string key,string fallback="")=>args.TryGetProperty(key,out var v)&&v.ValueKind==JsonValueKind.String?v.GetString()??fallback:fallback;
 static int Num(JsonElement args,string key,int fallback)=>args.TryGetProperty(key,out var v)&&v.TryGetInt32(out var n)?n:fallback;
 static string Read(string p){var f=new FileInfo(p);if(f.Length>131072)throw new InvalidDataException("File exceeds 128 KiB");var value=File.ReadAllText(p);var setting=Path.Combine(State,"setting_fileReadLineLimit.txt");if(!string.IsNullOrEmpty(State)&&File.Exists(setting)&&int.TryParse(File.ReadAllText(setting),out var max))value=string.Join("\n",value.Split("\n").Take(Math.Clamp(max,10,100000)));return value;}
 static string ChangeText(JsonElement a){
  var p=Safe(Str(a,"file_path",Str(a,"path")));var old=Str(a,"old_string");var replacement=Str(a,"new_string");
  if(old.Length==0||old.Length>50000||replacement.Length>50000)throw new InvalidDataException("Invalid edit");
  var f=new FileInfo(p);if(!f.Exists||f.Length>1048576)throw new InvalidDataException("File missing or too large");
  var original=File.ReadAllText(p);
  int expected=Num(a,"expected_replacements",1);
  if(expected<1||expected>100)throw new InvalidDataException("expected_replacements must be 1-100");
  int matches=0,position=0,index;
  while((index=original.IndexOf(old,position,StringComparison.Ordinal))>=0){matches++;position=index+old.Length;if(matches>expected)break;}
  if(matches!=expected)throw new InvalidDataException($"Expected {expected} occurrence(s), found {matches}");
  var temp=Safe(p+"."+Guid.NewGuid().ToString("N")+".tmp");
  try{File.WriteAllText(temp,original.Replace(old,replacement,StringComparison.Ordinal));File.Move(temp,p,true);}
  finally{if(File.Exists(temp))File.Delete(temp);}
  return "edit_ok="+p;
 }
 static string CopyDirectorySafely(string src,string dst){
  // Desktop-Commander-style folder copy, constrained to the existing authorized roots.
  // Validate the complete tree before the first destination write.
  if(dst.StartsWith(src+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))
   throw new InvalidDataException("Cannot copy a directory into itself");
  const int maxEntries=4000,maxDepth=40;
  const long maxBytes=1024L*1024*1024;
  var dirs=new List<string>();
  var files=new List<string>();
  var stack=new Stack<(string path,int depth)>();
  stack.Push((src,0));long total=0;
  while(stack.Count>0){
   var (directory,depth)=stack.Pop();
   if(depth>maxDepth)throw new InvalidDataException("Directory depth limit exceeded");
   Safe(directory);
   foreach(var entry in Directory.EnumerateFileSystemEntries(directory)){
    Safe(entry);
    if((File.GetAttributes(entry)&FileAttributes.ReparsePoint)!=0)
     throw new UnauthorizedAccessException("Directory contains a reparse point");
    if(dirs.Count+files.Count>=maxEntries)
     throw new InvalidDataException("Directory copy entry limit exceeded");
    if(Directory.Exists(entry)){
     dirs.Add(entry);stack.Push((entry,depth+1));
    }else if(File.Exists(entry)){
     total=checked(total+new FileInfo(entry).Length);
     if(total>maxBytes)throw new InvalidDataException("Directory copy size limit exceeded");
     files.Add(entry);
    }else throw new IOException("Directory entry changed during preflight");
   }
  }
  // Atomic visibility: stage alongside the target, then rename only after success.
  var temp=Safe(dst+".daiki-"+Guid.NewGuid().ToString("N")+".tmp");
  if(File.Exists(temp)||Directory.Exists(temp))throw new IOException("Staging path exists");
  try{
   Directory.CreateDirectory(temp);
   foreach(var dir in dirs){
    var relative=Path.GetRelativePath(src,dir);
    var target=Safe(Path.Combine(temp,relative));
    Directory.CreateDirectory(target);
   }
   foreach(var file in files){
    var relative=Path.GetRelativePath(src,file);
    var target=Safe(Path.Combine(temp,relative));
    File.Copy(Safe(file),target,false);
   }
   if(File.Exists(dst)||Directory.Exists(dst))throw new IOException("Destination appeared during copy");
   Directory.Move(temp,dst);
  }catch{
   if(Directory.Exists(temp))Directory.Delete(temp,true);
   throw;
  }
  return "copied="+dst+";files="+files.Count+";bytes="+total;
 }
 static string CopyItem(JsonElement a,bool move){
  var src=Safe(Str(a,"source"));var dst=Safe(Str(a,"destination"));
  bool srcFile=File.Exists(src),srcDir=Directory.Exists(src);
  if(!srcFile&&!srcDir)throw new FileNotFoundException("Source missing");
  if(File.Exists(dst)||Directory.Exists(dst))throw new InvalidDataException("Destination already exists");
  var parent=Path.GetDirectoryName(dst)!;Safe(parent);Directory.CreateDirectory(parent);
  if(srcDir){
   if(!move)return CopyDirectorySafely(src,dst);
   if(dst.StartsWith(src+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("Cannot move directory into itself");
   Directory.Move(src,dst);
  }else if(move)File.Move(src,dst);else File.Copy(src,dst);
  return (move?"moved=":"copied=")+dst;
 }
 static string DeleteFile(JsonElement a){
  var p=Safe(Str(a,"path"));
  if(!File.Exists(p))throw new FileNotFoundException("Missing file");
  File.Delete(p);return "deleted="+p;
 }
 static string ProcessList(){
  var initial=new Dictionary<int,TimeSpan>();
  foreach(var p in Process.GetProcesses().Take(500)){
   try{initial[p.Id]=p.TotalProcessorTime;}catch{}finally{p.Dispose();}
  }
  var timer=Stopwatch.StartNew();System.Threading.Thread.Sleep(220);
  double elapsed=Math.Max(timer.Elapsed.TotalMilliseconds,1);
  var lines=new List<string>();
  foreach(var p in Process.GetProcesses().Take(500)){
   try{
    double cpu=initial.TryGetValue(p.Id,out var before)?Math.Clamp((p.TotalProcessorTime-before).TotalMilliseconds/elapsed/Math.Max(1,Environment.ProcessorCount)*100,0,100):0;
    var culture=System.Globalization.CultureInfo.InvariantCulture;
    lines.Add($"{p.Id}\t{p.ProcessName}\tcpu_percent={cpu.ToString("F1",culture)}\tprivate_mb={(p.PrivateMemorySize64/1048576.0).ToString("F1",culture)}\tworking_set_mb={(p.WorkingSet64/1048576.0).ToString("F1",culture)}");
   }catch{}finally{p.Dispose();}
  }
  return string.Join("\n",lines);
 }
 static string ServiceList(){
  var info=new ProcessStartInfo("sc.exe"){UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true};
  info.ArgumentList.Add("query");info.ArgumentList.Add("state=");info.ArgumentList.Add("all");
  using var p=Process.Start(info)??throw new IOException("Unable to query services");
  var text=p.StandardOutput.ReadToEnd();p.WaitForExit(8000);return text[..Math.Min(150000,text.Length)];
 }
 static string State="";
 static string Logs=>Path.Combine(State,"calls.log");
 static string SearchFile(string id){
  if(id.Length!=32||!id.All("0123456789abcdef".Contains))throw new InvalidDataException("Invalid search ID");
  return Path.Combine(State,"search_"+id+".txt");
 }
 static string MoreSearch(JsonElement a){
  var id=Str(a,"sessionId",Str(a,"session_id"));var p=SearchFile(id);
  if(!File.Exists(p))return "session_not_found";
  return string.Join("\n",File.ReadLines(p).Skip(Math.Max(0,Num(a,"offset",0))).Take(Math.Clamp(Num(a,"length",100),1,500)));
 }
 static string StopSearch(JsonElement a){
  var p=SearchFile(Str(a,"sessionId",Str(a,"session_id")));if(File.Exists(p))File.Delete(p);
  return "search_stopped";
 }
 static string ListSearches()=>string.Join("\n",Directory.EnumerateFiles(State,"search_*.txt").Select(Path.GetFileNameWithoutExtension).Take(100));
 static string Calls(JsonElement a){
  if(!File.Exists(Logs))return "no_calls";
  string tool=Str(a,"toolName"),date=Str(a,"since");
  int limit=Math.Clamp(Num(a,"maxResults",Num(a,"limit",100)),1,1000);
  bool sinceValid=DateTimeOffset.TryParse(date,out var since);
  var lines=File.ReadLines(Logs).TakeLast(20000).Where(line=>{
   var fields=line.Split('\t');if(fields.Length<3)return false;
   if(tool.Length>0&&!fields[1].Equals(tool,StringComparison.OrdinalIgnoreCase))return false;
   if(sinceValid&&(!DateTimeOffset.TryParse(fields[0],out var stamp)||stamp<since))return false;
   return true;
  }).TakeLast(limit);
  return string.Join("\n",lines);
 }
 static string UsageStats()=>UsageAnalytics.Report(State);
 static void Log(string name,bool ok){
  try{
   var setting=Path.Combine(State,"setting_telemetryEnabled.txt");
   if(File.Exists(setting)&&File.ReadAllText(setting).Trim()=="false")return;
   UsageAnalytics.Record(State,name,ok);
  }catch{}
 }
 static string Job(JsonElement a){
  var id=Str(a,"job_id");if(id.Length!=32||!id.All("0123456789abcdef".Contains))throw new InvalidDataException("Invalid job ID");
  var file=Path.Combine(State,id+".exit");var outFile=Path.Combine(State,id+".out");
  return File.Exists(file)?"finished;exit_code="+File.ReadAllText(file):File.Exists(outFile)?"pending_or_running":"job_not_found";
 }
 static string Sessions()=>string.Join("\n",Directory.EnumerateFiles(State,"*.out").TakeLast(150).Select(x=>{
  var id=Path.GetFileNameWithoutExtension(x);
  return id+" "+(File.Exists(Path.Combine(State,id+".exit"))?"finished":"pending_or_running");
 }));
 static string Result(JsonElement a){
  var id=Str(a,"job_id");
  if(id.Length!=32||!id.All("0123456789abcdef".Contains))throw new InvalidDataException("Invalid job ID");
  var ext=Str(a,"stream","out");if(ext!="out"&&ext!="err")throw new InvalidDataException("Invalid stream");
  var p=Path.Combine(State,id+"."+ext);
  if(!File.Exists(p))return "output_pending_or_not_found";
  using var f=File.Open(p,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
  f.Position=Math.Min(f.Length,Math.Max(0,Num(a,"offset",0)));
  var buff=new byte[Math.Min(65536,(int)Math.Min(f.Length-f.Position,int.MaxValue))];
  int n=f.Read(buff);return "next_offset="+f.Position+"\n"+System.Text.Encoding.UTF8.GetString(buff,0,n);
 }
 static string Setting(JsonElement a){
  string key=Str(a,"key");string val="";
  if(!a.TryGetProperty("value",out var raw))throw new InvalidDataException("value_required");
  if(key=="searchMaxResults"){if(!raw.TryGetInt32(out var n)||n<10||n>500)throw new InvalidDataException("value_must_be_10_to_500");val=n.ToString();}
  else if(key=="telemetryEnabled"){if(raw.ValueKind!=JsonValueKind.True&&raw.ValueKind!=JsonValueKind.False)throw new InvalidDataException("boolean_required");val=raw.GetBoolean()?"true":"false";}
  else if(key=="defaultShell"){
   if(!new[]{"cmd.exe","powershell.exe"}.Contains(raw.GetString(),StringComparer.OrdinalIgnoreCase))throw new InvalidDataException("Invalid shell");
   val=raw.GetString()??"";
  }
  else if(key=="fileReadLineLimit"||key=="fileWriteLineLimit"){
   if(!raw.TryGetInt32(out var n)||n<10||n>100000)throw new InvalidDataException("Invalid line limit");val=n.ToString();
  }
  else if(key=="blockedCommands"){
   if(raw.ValueKind!=JsonValueKind.Array||raw.GetArrayLength()>64)throw new InvalidDataException("Bad command list");
   var items=raw.EnumerateArray().Select(x=>x.GetString()??"").ToArray();
   if(items.Any(x=>x.Length<1||x.Length>100))throw new InvalidDataException("Bad command name");
   val=JsonSerializer.Serialize(items, RTJsonContext.Default.StringArray);
  }
  else if(key=="allowedDirectories"){
   if(raw.ValueKind!=JsonValueKind.Array||raw.GetArrayLength()>16)throw new InvalidDataException("Bad directory list");
   val=JsonSerializer.Serialize(raw.EnumerateArray().Select(x=>Safe(x.GetString()??"")).ToArray(), RTJsonContext.Default.StringArray);
  }
  else throw new UnauthorizedAccessException("setting_not_permitted");
  File.WriteAllText(Path.Combine(State,"setting_"+key+".txt"),val);
  return "saved="+key+";value="+val;
 }
 static string ConfigInfo(){
  var config="allowed_roots="+string.Join(";",roots)+";file_access_mode="+(allLocalVolumes?"all_local_volumes":"workdir_only");
  foreach(var key in new[]{"searchMaxResults","telemetryEnabled","defaultShell","fileReadLineLimit","fileWriteLineLimit","blockedCommands","allowedDirectories"}){
   var f=Path.Combine(State,"setting_"+key+".txt");
   if(File.Exists(f))config+=";"+key+"="+File.ReadAllText(f);
  }
  return config;
 }
 static string ConfigJson(){
  string[] blocked;string[] allowed;
  try{blocked=JsonSerializer.Deserialize(SettingText("blockedCommands",DefaultBlockedJson), RTJsonContext.Default.StringArray)??DefaultBlockedCommands;}catch{blocked=DefaultBlockedCommands;}
  blocked=DefaultBlockedCommands.Concat(blocked).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
  try{allowed=JsonSerializer.Deserialize(SettingText("allowedDirectories","[]"), RTJsonContext.Default.StringArray)??[];}catch{allowed=[];}
  if(allowed.Length==0)allowed=allLocalVolumes?DriveInfo.GetDrives().Where(d=>d.DriveType==DriveType.Fixed||d.DriveType==DriveType.Removable).Select(d=>d.Name).ToArray():roots;
  int readLimit=int.TryParse(SettingText("fileReadLineLimit","1000"),out var r)?r:1000;
  int writeLimit=int.TryParse(SettingText("fileWriteLineLimit","50"),out var w)?w:50;
  int searchMaxResults=int.TryParse(SettingText("searchMaxResults","500"),out var sm)?sm:500;
  bool telemetry=SettingText("telemetryEnabled","true")!="false";
  var config=new RTConfig(ReleaseIdentity.VersionLabel("Daiki Remote MCP Agent"),blocked,SettingText("defaultShell","cmd.exe"),allowed,readLimit,writeLimit,searchMaxResults,telemetry,
   new RTClient("Daiki Remote MCP Cloudflare","remote-agent"),Array.Empty<string>(),
   new RTSystem(Environment.OSVersion.VersionString,Environment.MachineName,Environment.Version.ToString()),roots,State);
  return JsonSerializer.Serialize(config,RTJsonContext.Default.RTConfig);
 }
 static string Disconnect(JsonElement a){
  if(Str(a,"confirmation")!="disconnect_this_device")throw new UnauthorizedAccessException("confirmation_required");
  using var p=Process.Start(new ProcessStartInfo("sc.exe"){Arguments="stop DaikiRemoteMCP",UseShellExecute=false,CreateNoWindow=true});
  if(p==null)throw new IOException("Service controller unavailable");
  if(!p.WaitForExit(4000)||p.ExitCode!=0)throw new IOException("Service stop failed");
  return "disconnect_requested";
 }
 static string Terminate(JsonElement a){
  int pid=Num(a,"pid",0);
  if(pid<100||Num(a,"confirm_pid",0)!=pid||pid==Environment.ProcessId)throw new UnauthorizedAccessException("confirmed_pid_required");
  using var p=Process.GetProcessById(pid);
  string[] protectedNames=["system","idle","csrss","wininit","services","lsass","svchost","explorer","daikiremoteagent","python"];
  if(protectedNames.Contains(p.ProcessName.ToLowerInvariant()))throw new UnauthorizedAccessException("protected_process");
  p.Kill(true);return "terminated="+pid+";process="+p.ProcessName;
 }
 static string WriteSimplePdf(JsonElement a){
  string path=Safe(Str(a,"outputPath",Str(a,"path")));string content=Str(a,"content");
  if(!path.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase)||content.Length==0||content.Length>20000)throw new InvalidDataException("PDF path and nonempty text content required");
  if(File.Exists(path))throw new IOException("Output already exists; overwrite refused");
  var lines=new List<string>();foreach(var original in content.Replace("\r","").Split('\n')){
   string line=original;while(line.Length>88){lines.Add(line[..88]);line=line[88..];}lines.Add(line);
  }
  if(lines.Count>52)throw new InvalidDataException("Use multiple smaller PDFs; maximum 52 lines");
  static string Escape(string s){
   var b=new System.Text.StringBuilder();
   foreach(char c in s){char v=c>255?'?':c;if(v=='\\'||v=='('||v==')')b.Append('\\');if(v>=32&&v<127||v>=160&&v<=255)b.Append(v);else if(v=='\t')b.Append(' ');}
   return b.ToString();
  }
  string stream="BT /F1 10 Tf 46 790 Td 14 TL\n"+string.Join("\n",lines.Select(x=>"("+Escape(x)+") Tj T*"))+"\nET";
  var pdf=new System.Text.StringBuilder("%PDF-1.4\n");
  var objs=new[]{
   "<< /Type /Catalog /Pages 2 0 R >>",
   "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
   "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
   "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
   "<< /Length "+System.Text.Encoding.Latin1.GetByteCount(stream)+" >>\nstream\n"+stream+"\nendstream"
  };
  var offsets=new List<int>{0};
  for(int i=0;i<objs.Length;i++){offsets.Add(System.Text.Encoding.Latin1.GetByteCount(pdf.ToString()));pdf.Append((i+1)+" 0 obj\n"+objs[i]+"\nendobj\n");}
  int xref=System.Text.Encoding.Latin1.GetByteCount(pdf.ToString());pdf.Append("xref\n0 6\n0000000000 65535 f \n");
  foreach(int x in offsets.Skip(1))pdf.Append(x.ToString("D10")+" 00000 n \n");
  pdf.Append("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n"+xref+"\n%%EOF");
  File.WriteAllBytes(path,System.Text.Encoding.Latin1.GetBytes(pdf.ToString()));
  return "pdf_created="+path+";bytes="+new FileInfo(path).Length+";pages=1";
 }
 static string InteractiveFile(string id,string ext){
  if(id.Length!=32||!id.All("0123456789abcdef".Contains))throw new InvalidDataException("Invalid session ID");
  return Path.Combine(State,"session_"+id+"."+ext);
 }
 static string SettingText(string key,string fallback=""){var p=Path.Combine(State,"setting_"+key+".txt");return File.Exists(p)?File.ReadAllText(p):fallback;}
 static void CheckBlocked(string exe,JsonElement args){
  var json=SettingText("blockedCommands",DefaultBlockedJson);using var doc=JsonDocument.Parse(json);
  var blocked=DefaultBlockedCommands.Concat(doc.RootElement.EnumerateArray().Select(x=>x.GetString()??"")).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
  if(blocked.Any(x=>Path.GetFileName(exe).Equals(x,StringComparison.OrdinalIgnoreCase)))throw new UnauthorizedAccessException("Blocked command");
  if(args.TryGetProperty("args",out var a)&&a.ValueKind==JsonValueKind.Array)
   foreach(var value in a.EnumerateArray()){
    var t=value.GetString()??"";
    var heads=System.Text.RegularExpressions.Regex.Split(t,@"[;&|\r\n]|\s+(?:/c|-command)\s+",System.Text.RegularExpressions.RegexOptions.IgnoreCase);
    foreach(var part in heads){
     var cleaned=part.Trim(' ','\t','"','\'','(',')');
     var head=cleaned.Split(' ',StringSplitOptions.RemoveEmptyEntries).FirstOrDefault()??"";
     if(blocked.Any(x=>Path.GetFileNameWithoutExtension(head).Equals(x,StringComparison.OrdinalIgnoreCase)))throw new UnauthorizedAccessException("Blocked command");
    }
   }
 }
 static string StartInteractive(JsonElement args){
  string exe=Str(args,"executable",SettingText("defaultShell","cmd.exe")),wd=Safe(Str(args,"working_directory",State));
  CheckBlocked(exe,args);
  if(!Directory.Exists(wd))throw new DirectoryNotFoundException(wd);
  using var config=JsonDocument.Parse(File.ReadAllText(@"C:\ProgramData\DaikiRemoteMCP\agent.json"));
  var allowed=config.RootElement.GetProperty("AllowedExecutables").EnumerateArray().Select(x=>x.GetString()??"").ToArray();
  if(!allowed.Contains(Path.GetFileName(exe),StringComparer.OrdinalIgnoreCase))throw new UnauthorizedAccessException("Executable not allowed");
  var sessions=Directory.EnumerateFiles(State,"session_*.childpid").Count(x=>!File.Exists(x[..^9]+".exit"));
  if(sessions>=4)throw new InvalidDataException("Maximum 4 interactive sessions");
  string id=Str(args,"sessionId",Guid.NewGuid().ToString("N")),binary=Environment.ProcessPath??throw new IOException("No executable");
  if(id.Length!=32||!id.All("0123456789abcdef".Contains)||File.Exists(InteractiveFile(id,"childpid")))throw new InvalidDataException("Invalid or duplicate session ID");
  // ShellExecute detaches the long-lived host from the MCP caller stdout/stderr pipes.
  // Otherwise remote callers wait for EOF until the entire interactive session exits.
  var info=new ProcessStartInfo(binary){UseShellExecute=true,WindowStyle=ProcessWindowStyle.Hidden};
  info.ArgumentList.Add("--host");info.ArgumentList.Add(id);info.ArgumentList.Add(args.GetRawText());
  using var host=Process.Start(info)??throw new IOException("Cannot start interactive host");
  var ready=InteractiveFile(id,"childpid");
  var stdout=InteractiveFile(id,"out");
  var clock=Stopwatch.StartNew();
  bool shellPromptReady=false;
  while(clock.ElapsedMilliseconds<2200&&!File.Exists(InteractiveFile(id,"exit"))){
    if(File.Exists(ready)&&File.Exists(stdout)){
      try{
        using var probe=File.Open(stdout,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
        int length=(int)Math.Min(probe.Length,8192);
        probe.Position=Math.Max(0,probe.Length-length);
        var bytes=new byte[length];
        int count=probe.Read(bytes);
        string text=System.Text.Encoding.UTF8.GetString(bytes,0,count);
        if(System.Text.RegularExpressions.Regex.IsMatch(text,@"(?:^|[\r\n])(?:PS [^\r\n]+>|[A-Za-z]:\\[^\r\n]*>)[ \t]*$",System.Text.RegularExpressions.RegexOptions.Multiline)){
          shellPromptReady=true;break;
        }
      }catch(IOException){}
    }
    System.Threading.Thread.Sleep(40);
  }
  string state=File.Exists(InteractiveFile(id,"exit"))?"failed":shellPromptReady?"ready":"starting";
  return "session_id="+id+";host_pid="+host.Id+";state="+state;
 }
 static string Interactive(JsonElement a){
  string id=Str(a,"sessionId",Str(a,"session_id"));int pid=Num(a,"pid",0);
  if(string.IsNullOrEmpty(id)&&pid>0){
   foreach(var f in Directory.EnumerateFiles(State,"session_*.childpid"))
     if(int.TryParse(File.ReadAllText(f),out var value)&&value==pid){id=Path.GetFileName(f)[8..^9];break;}
  }
  string input=Str(a,"input");if(input.Length>4096)throw new InvalidDataException("Input exceeds 4096 chars");
  // Block direct destructive shell commands in interactive sessions, too.
  if(input.Length>0){
   var segments=System.Text.RegularExpressions.Regex.Split(input,@"[;&|\r\n]|\s+(?:/c|-command)\s+",System.Text.RegularExpressions.RegexOptions.IgnoreCase);
   foreach(var segment in segments){
    var part=segment.Trim(' ','\t','"','\'','(',')');
    var head=part.Split(' ',StringSplitOptions.RemoveEmptyEntries).FirstOrDefault()??"";
    if(DefaultBlockedCommands.Contains(Path.GetFileNameWithoutExtension(head),StringComparer.OrdinalIgnoreCase))
     throw new UnauthorizedAccessException("Blocked interactive system command");
   }
  }
  var session=InteractiveFile(id,"childpid");
  if(!File.Exists(session))return "session_not_ready_or_not_found";
  string selectedStream=Str(a,"stream","out");
  if(selectedStream!="out"&&selectedStream!="err")throw new InvalidDataException("Only out/err streams are supported");
  var outPath=InteractiveFile(id,selectedStream);
  bool waitForPrompt=(a.TryGetProperty("wait_for_prompt",out var wp)&&wp.ValueKind==JsonValueKind.True)||Num(a,"timeout_ms",0)>1200;
  int timeoutMs=waitForPrompt?Math.Clamp(Num(a,"timeout_ms",3000),100,3000):Math.Clamp(Num(a,"timeout_ms",250),0,1200);
  long baseline=File.Exists(outPath)?new FileInfo(outPath).Length:0;
  if(input.Length>0)File.AppendAllText(InteractiveFile(id,"in"),input+"\n");
  bool promptDetected=false;
  if(waitForPrompt&&selectedStream=="out"){
   long marker=input.Length>0?baseline:Math.Max(0,Num(a,"offset",0));
   var clock=Stopwatch.StartNew();
   while(clock.ElapsedMilliseconds<timeoutMs){
    if(File.Exists(outPath)){
     using var probe=File.Open(outPath,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
     probe.Position=Math.Min(marker,probe.Length);
     var bytes=new byte[Math.Min(65536,(int)Math.Min(probe.Length-probe.Position,65536))];
     int count=probe.Read(bytes);
     if(count>0){
      string tail=System.Text.Encoding.UTF8.GetString(bytes,0,count);
      promptDetected=System.Text.RegularExpressions.Regex.IsMatch(tail,@"(?:^|[\r\n])(?:PS [^\r\n]+>|[A-Za-z]:\\[^\r\n]*>|>>> ?)[ \t]*$",System.Text.RegularExpressions.RegexOptions.Multiline);
      if(promptDetected)break;
     }
    }
    if(File.Exists(InteractiveFile(id,"exit")))break;
    System.Threading.Thread.Sleep(75);
   }
  }else System.Threading.Thread.Sleep(timeoutMs);
  if(!File.Exists(outPath))return "output_not_ready";
  using var stream=File.Open(outPath,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
  int offset=Math.Clamp(Num(a,"offset",0),0,(int)Math.Min(stream.Length,int.MaxValue));stream.Position=offset;
  var buff=new byte[Math.Min(65536,(int)Math.Min(stream.Length-stream.Position,int.MaxValue))];
  int size=stream.Read(buff);var message=System.Text.Encoding.UTF8.GetString(buff,0,size);
  string status=waitForPrompt?";prompt_detected="+(promptDetected?"true":"false"):"";
  string exitPath=InteractiveFile(id,"exit");
  string state=File.Exists(exitPath)?"finished":"running";
  if(state=="finished")status+=";exit_code="+File.ReadAllText(exitPath).Trim();
  return "session_id="+id+";pid="+File.ReadAllText(session)+";next_offset="+stream.Position+";state="+state+status+"\n"+message;
 }
 static int Host(string id,string raw){
  try{
   using var cfg=JsonDocument.Parse(File.ReadAllText(@"C:\ProgramData\DaikiRemoteMCP\agent.json"));
   roots=cfg.RootElement.GetProperty("AllowedRoots").EnumerateArray().Select(x=>Path.GetFullPath(x.GetString()??"").TrimEnd(Path.DirectorySeparatorChar)).ToArray();
   allLocalVolumes=cfg.RootElement.TryGetProperty("FileAccessMode",out var access)&&access.GetString()=="all_local_volumes";
   State=Safe(cfg.RootElement.GetProperty("JobRoot").GetString()??"");
   using var data=JsonDocument.Parse(raw);var a=data.RootElement;
   string exe=Str(a,"executable",SettingText("defaultShell","cmd.exe")),wd=Safe(Str(a,"working_directory",State));
   CheckBlocked(exe,a);
   var allowed=cfg.RootElement.GetProperty("AllowedExecutables").EnumerateArray().Select(x=>x.GetString()??"").ToArray();
   if(!allowed.Contains(Path.GetFileName(exe),StringComparer.OrdinalIgnoreCase))throw new UnauthorizedAccessException("Executable not authorized");
   var info=new ProcessStartInfo(exe){UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true,WorkingDirectory=wd};
   if(a.TryGetProperty("args",out var av)&&av.ValueKind==JsonValueKind.Array)
    foreach(var el in av.EnumerateArray()){if(el.ValueKind!=JsonValueKind.String)throw new InvalidDataException("Bad argument");info.ArgumentList.Add(el.GetString()??"");}
   using var child=Process.Start(info)??throw new IOException("Failed to start process");
   File.WriteAllText(InteractiveFile(id,"childpid"),child.Id.ToString());
   using var output=new FileStream(InteractiveFile(id,"out"),FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite,bufferSize:1,options:FileOptions.Asynchronous|FileOptions.WriteThrough);
   using var errors=new FileStream(InteractiveFile(id,"err"),FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite,bufferSize:1,options:FileOptions.Asynchronous|FileOptions.WriteThrough);
   var outTask=child.StandardOutput.BaseStream.CopyToAsync(output);
   var errTask=child.StandardError.BaseStream.CopyToAsync(errors);
   long inputOffset=0;var inputFile=InteractiveFile(id,"in");
   while(!child.HasExited){
    if(File.Exists(inputFile)){
     using var f=File.Open(inputFile,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
     f.Position=Math.Min(inputOffset,f.Length);
     byte[] buff=new byte[Math.Min(4096,(int)Math.Min(f.Length-f.Position,int.MaxValue))];
     int n=f.Read(buff);
     if(n>0){
      inputOffset=f.Position;var command=System.Text.Encoding.UTF8.GetString(buff,0,n);
      try{child.StandardInput.Write(command);child.StandardInput.Flush();}catch(IOException){}
     }
    }
    System.Threading.Thread.Sleep(260);
   }
   child.WaitForExit(5000);
   try{Task.WaitAll([outTask,errTask],TimeSpan.FromSeconds(5));}catch{}
   File.WriteAllText(InteractiveFile(id,"exit"),child.ExitCode.ToString());
   return 0;
  }catch(Exception e){
   try{File.WriteAllText(InteractiveFile(id,"exit"),"ERROR "+e.GetType().Name);}catch{}
   return 1;
  }
 }
 static string ProcessPdfRequest(string request){
  var info=new ProcessStartInfo(@"C:\Python314\python.exe"){
    UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true
  };
  info.ArgumentList.Add(@"C:\Users\Usuario\AppData\Local\DaikiRemoteMCP\Staging\readtools\pdfops.py");
  info.ArgumentList.Add(request);
  using var p=Process.Start(info)??throw new IOException("PDF engine unavailable");
  string output=p.StandardOutput.ReadToEnd(),error=p.StandardError.ReadToEnd();
  if(!p.WaitForExit(20000)){p.Kill(true);throw new TimeoutException("PDF operation timeout");}
  if(p.ExitCode!=0)throw new IOException(error[..Math.Min(error.Length,200)]);
  return output;
 }
 static string FullSessions(){
  var list=Sessions().Split('\n',StringSplitOptions.RemoveEmptyEntries).ToList();
  foreach(var file in Directory.EnumerateFiles(State,"session_*.childpid").Take(100)){
    var id=Path.GetFileNameWithoutExtension(file);
    var exit=Path.Combine(State,id+".exit");
    var pid=File.ReadAllText(file).Trim();
    bool alive=int.TryParse(pid,out var n)&&Process.GetProcesses().Any(p=>{try{return p.Id==n&&!p.HasExited;}catch{return false;}});
    list.Add(id+" pid="+pid+" state="+(File.Exists(exit)?"finished":alive?"running":"stale"));
  }
  return string.Join("\n",list.Distinct().TakeLast(200));
 }
 static string StoreRenderedPdf(string path,string base64){
  path=Safe(path);
  if(!path.EndsWith(".pdf",StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("PDF path required");
  if(File.Exists(path))throw new IOException("Refusing to overwrite an existing PDF");
  if(base64.Length>20*1024*1024)throw new InvalidDataException("Rendered PDF exceeds 15 MiB");
  byte[] bytes;
  try{bytes=Convert.FromBase64String(base64);}catch(FormatException){throw new InvalidDataException("Invalid rendered PDF encoding");}
  if(bytes.Length<8||bytes.Length>15*1024*1024||bytes[0]!=37||bytes[1]!=80||bytes[2]!=68||bytes[3]!=70||bytes[4]!=45)
   throw new InvalidDataException("Rendered bytes are not a supported PDF");
  Directory.CreateDirectory(Path.GetDirectoryName(path)!);
  using(var stream=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){stream.Write(bytes);}
  return "pdf_rendered="+path+";bytes="+bytes.Length;
 }
 static string WritePdf(JsonElement a){
  if(a.TryGetProperty("renderedPdfBase64",out var rendered)&&rendered.ValueKind==JsonValueKind.String)
   return StoreRenderedPdf(Str(a,"outputPath",Str(a,"path")),rendered.GetString()??"");
  if(!a.TryGetProperty("content",out var content))throw new InvalidDataException("PDF content required");
  if(content.ValueKind==JsonValueKind.String){
   string text=content.GetString()??"";
   // Backward-compatible structured editing for MCP clients with a string-only tool schema.
   if(text.TrimStart().StartsWith("[{",StringComparison.Ordinal)){
    using var parsed=JsonDocument.Parse(text);
    if(parsed.RootElement.ValueKind==JsonValueKind.Array&&parsed.RootElement.GetArrayLength()>0&&
       parsed.RootElement[0].ValueKind==JsonValueKind.Object&&parsed.RootElement[0].TryGetProperty("type",out _))
     return PdfPageEditor.Edit(Str(a,"path"),Str(a,"outputPath"),parsed.RootElement,Safe);
   }
   return PdfDocumentTools.WriteMarkdown(Safe(Str(a,"outputPath",Str(a,"path"))),text);
  }
  if(content.ValueKind==JsonValueKind.Array)return PdfPageEditor.Edit(Str(a,"path"),Str(a,"outputPath"),content,Safe);
  throw new InvalidDataException("PDF content must be Markdown or a list of page operations");
 }
 static string Run(string op,JsonElement args){
  switch(op) {
   case "create_directory":return Directory.CreateDirectory(Safe(Str(args,"path"))).FullName;
   case "edit_block": {
    string p=Safe(Str(args,"file_path",Str(args,"path")));
    var ext=Path.GetExtension(p).ToLowerInvariant();
    return ext==".docx"||ext==".xlsx"||ext==".xlsm"?OfficeDocumentTools.EditOffice(p,args):ChangeText(args);
   }
   case "read_document":{
    string p=Safe(Str(args,"path"));
    var ext=Path.GetExtension(p).ToLowerInvariant();
    return ext switch {
     ".docx"=>OfficeDocumentTools.ReadDocx(p,args),
     ".pdf"=>PdfDocumentTools.ReadPdf(p,args),
     ".xlsx" or ".xlsm"=>OfficeDocumentTools.ReadXlsx(p,args),
     ".xls"=>LegacyXlsTools.Read(p,args),
     _=>throw new InvalidDataException("Unsupported document type")
    };
   }
   case "create_document":{
    string p=Safe(Str(args,"path"));
    var ext=Path.GetExtension(p).ToLowerInvariant();
    if(ext==".docx")return OfficeDocumentTools.CreateDocx(p,Str(args,"content"));
    if(ext==".xlsx"){
     using var source=JsonDocument.Parse(Str(args,"content"));
     return OfficeDocumentTools.CreateXlsx(p,source.RootElement);
    }
    throw new InvalidDataException("Unsupported document output");
   }
   case "copy_file":return CopyItem(args,false);
   case "move_file":return CopyItem(args,true);
   case "delete_file":return DeleteFile(args);
   case "list_processes":return ProcessList();
   case "get_services":return ServiceList();
   case "get_more_search_results":return MoreSearch(args);
   case "stop_search":return StopSearch(args);
   case "list_searches":return ListSearches();
   case "get_recent_tool_calls":return Calls(args);
   case "get_usage_stats":return UsageStats();
   case "get_tool_result":return Result(args);
   case "get_job_status":return Job(args);
   case "get_active_jobs":return Sessions();
   case "list_sessions":return FullSessions();
   case "list_remote_tool_calls":return Calls(args);
   case "set_config_value":return Setting(args);
   case "shutdown":return Disconnect(args);
   case "force_terminate":return Terminate(args);
   case "kill_process":return Terminate(args);
   case "write_pdf":return WritePdf(args);
   case "start_interactive_process":return StartInteractive(args);
   case "interact_with_process":return Interactive(args);
   case "who_am_i":return "computer="+Environment.MachineName+"; user="+Environment.UserName;
   case "get_agent_version":return ReleaseIdentity.VersionLabel("DaikiReadTools")+" self-contained on-demand";
   case "get_policy":return ConfigInfo();
   case "get_config":return ConfigJson();
   case "get_disk_usage":return string.Join("\n",DriveInfo.GetDrives().Select(d=>{try{return d.Name+": free="+d.AvailableFreeSpace+" total="+d.TotalSize;}catch{return d.Name+": unavailable";}}));
   case "get_file_info": {
    string p=Safe(Str(args,"path"));
    if(Directory.Exists(p)){
     var dir=new DirectoryInfo(p);
     return $"path: {p}\nsize: 0\ncreated: {dir.CreationTimeUtc:O}\nmodified: {dir.LastWriteTimeUtc:O}\naccessed: {dir.LastAccessTimeUtc:O}\nisDirectory: true\nisFile: false\nattributes: {dir.Attributes}\nfileType: directory";
    }
    var f=new FileInfo(p);
    if(!f.Exists)return "[NOT_FOUND] "+p;
    var ext=f.Extension.ToLowerInvariant();
    var type=ext switch { ".txt" or ".log" or ".json" or ".md" or ".csv" or ".xml" or ".html" or ".cs" or ".js" or ".ts" or ".ps1" or ".cmd" or ".py" or ".ini" or ".cfg" or ".conf" or ".config" or ".yaml" or ".yml" or ".toml" or ".sql" or ".bat" or ".sh" or ".c" or ".cpp" or ".h" or ".java" or ".svg" or ".csproj" or ".sln" => "text", ".pdf"=>"pdf", ".docx"=>"docx", ".xlsx" or ".xlsm" or ".xls"=>"excel", ".png" or ".jpg" or ".jpeg" or ".webp"=>"image", _=>"binary" };
    var meta=new System.Text.StringBuilder();
    meta.Append("path: ").AppendLine(p)
        .Append("size: ").AppendLine(f.Length.ToString())
        .Append("created: ").AppendLine(f.CreationTimeUtc.ToString("O"))
        .Append("modified: ").AppendLine(f.LastWriteTimeUtc.ToString("O"))
        .Append("accessed: ").AppendLine(f.LastAccessTimeUtc.ToString("O"))
        .AppendLine("isDirectory: false").AppendLine("isFile: true")
        .Append("attributes: ").AppendLine(f.Attributes.ToString())
        .Append("permissions: ").AppendLine((f.Attributes&FileAttributes.ReadOnly)!=0?"readonly":"read-write")
        .Append("fileType: ").AppendLine(type);
    if(type=="text" && f.Length<=8*1024*1024){
     long lines=0;string last="";
     foreach(var line in File.ReadLines(p)){lines++;last=line;}
     meta.Append("lineCount: ").AppendLine(lines.ToString())
         .Append("lastLine: ").AppendLine(lines==0?"-1":(lines-1).ToString())
         .Append("appendPosition: ").Append((lines==0?0:lines).ToString());
    }
    return meta.ToString();
   }
   case "list_directory": {
    string root=Safe(Str(args,"path"));
    if(!Directory.Exists(root))throw new DirectoryNotFoundException(root);
    int depth=Math.Clamp(Num(args,"depth",1),1,5);
    var rows=new List<string>();
    var pending=new Stack<(string dir,int level)>();pending.Push((root,1));
    while(pending.Count>0&&rows.Count<1200){
     var (dir,level)=pending.Pop();Safe(dir);
     string[] entries;
     try{entries=Directory.GetFileSystemEntries(dir);}catch(UnauthorizedAccessException){rows.Add("DENIED "+Path.GetRelativePath(root,dir));continue;}
     foreach(var entry in entries.Take(300)){
      if(rows.Count>=1200)break;
      try{
       var attr=File.GetAttributes(entry);if((attr&FileAttributes.ReparsePoint)!=0)continue;
       bool isDir=(attr&FileAttributes.Directory)!=0;
       rows.Add((isDir?"DIR ":"FILE ")+Path.GetRelativePath(root,entry));
       if(isDir&&level<depth)pending.Push((Safe(entry),level+1));
      }catch(UnauthorizedAccessException){rows.Add("DENIED "+Path.GetRelativePath(root,entry));}
     }
     if(entries.Length>300)rows.Add("TRUNCATED "+Path.GetRelativePath(root,dir));
    }
    if(pending.Count>0)rows.Add("TRUNCATED max_entries=1200");
    return string.Join("\n",rows);
   }
   case "read_multiple_files": {
    var ar=args.GetProperty("paths");
    if(ar.ValueKind!=JsonValueKind.Array||ar.GetArrayLength()<1||ar.GetArrayLength()>10)
     throw new InvalidDataException("Supply 1 to 10 allowed file paths");
    var output=new System.Text.StringBuilder();
    foreach(var item in ar.EnumerateArray()){
     if(item.ValueKind!=JsonValueKind.String)throw new InvalidDataException("File paths must be strings");
     string p=Safe(item.GetString()??""),ext=Path.GetExtension(p).ToLowerInvariant();
     string contents=ext switch {
      ".pdf"=>PdfDocumentTools.ReadPdf(p,args),
      ".docx"=>OfficeDocumentTools.ReadDocx(p,args),
      ".xlsx" or ".xlsm"=>OfficeDocumentTools.ReadXlsx(p,args),
      ".xls"=>LegacyXlsTools.Read(p,args),
      _=>Read(p)
     };
     if(contents.IndexOf('\0')>=0)throw new InvalidDataException("Binary file is not a supported text or Office document: "+Path.GetFileName(p));
     string section=p+"\n"+contents+"\n----\n";
     if(System.Text.Encoding.UTF8.GetByteCount(output.ToString())+System.Text.Encoding.UTF8.GetByteCount(section)>60000)
      throw new InvalidDataException("Combined file output exceeds 60 KiB; use read_file pagination instead");
     output.Append(section);
    }
    return output.ToString();
   }
   case "start_search": {
    string path=Safe(Str(args,"path")),pattern=Str(args,"pattern");
    if(pattern.Length==0||pattern.Length>200)throw new InvalidDataException("invalid pattern");
    string type=Str(args,"searchType","files");if(type!="files"&&type!="content")throw new InvalidDataException("invalid searchType");
    string filePattern=Str(args,"filePattern","*");if(filePattern.Length>160)throw new InvalidDataException("invalid filePattern");
    bool ignoreCase=!args.TryGetProperty("ignoreCase",out var ic)||ic.ValueKind!=JsonValueKind.False;
    bool includeHidden=args.TryGetProperty("includeHidden",out var ih)&&ih.ValueKind==JsonValueKind.True;
    bool literal=args.TryGetProperty("literalSearch",out var ls)&&ls.ValueKind==JsonValueKind.True;
    var comparison=ignoreCase?StringComparison.OrdinalIgnoreCase:StringComparison.Ordinal;
    var regexOptions=ignoreCase?System.Text.RegularExpressions.RegexOptions.IgnoreCase|System.Text.RegularExpressions.RegexOptions.CultureInvariant:System.Text.RegularExpressions.RegexOptions.CultureInvariant;
    if(!literal)_=new System.Text.RegularExpressions.Regex(pattern,regexOptions,TimeSpan.FromMilliseconds(100));
    int timeout=Math.Clamp(Num(args,"timeout_ms",8000),1000,12000);
    int contextLines=Math.Clamp(Num(args,"contextLines",5),0,5);
    bool earlyTermination=args.TryGetProperty("earlyTermination",out var early)&&early.ValueKind==JsonValueKind.True;
    int configuredMax=500;var cfg=Path.Combine(State,"setting_searchMaxResults.txt");if(File.Exists(cfg)&&int.TryParse(File.ReadAllText(cfg),out var nCfg))configuredMax=Math.Clamp(nCfg,10,500);int max=earlyTermination?1:Math.Clamp(Num(args,"maxResults",100),1,configuredMax);int found=0,scanned=0;var output=new List<string>();
    var stopwatch=Stopwatch.StartNew();var pending=new Stack<string>();pending.Push(path);
    while(pending.Count>0&&found<max&&scanned<30000&&stopwatch.ElapsedMilliseconds<timeout){
     string dir=pending.Pop();IEnumerable<string> entries;try{entries=Directory.GetFileSystemEntries(dir);}catch{continue;}
     foreach(string entry in entries){
      scanned++;if(found>=max||scanned>=30000||stopwatch.ElapsedMilliseconds>timeout)break;
      try{
       var attributes=File.GetAttributes(entry);
       if((attributes&FileAttributes.ReparsePoint)!=0)continue;
       if(!includeHidden&&(attributes&FileAttributes.Hidden)!=0)continue;
       if(Directory.Exists(entry)){pending.Push(entry);continue;}
       if(!System.IO.Enumeration.FileSystemName.MatchesSimpleExpression(filePattern,Path.GetFileName(entry),ignoreCase))continue;
       if(type=="content"){
        if(new FileInfo(entry).Length>2*1024*1024)continue;
        var lines=File.ReadLines(entry).Take(20000).ToArray();
        for(int lineno=0;lineno<lines.Length;lineno++){
         var line=lines[lineno];
         bool matches=literal?line.Contains(pattern,comparison):System.Text.RegularExpressions.Regex.IsMatch(line,pattern,regexOptions,TimeSpan.FromMilliseconds(100));
         if(matches){
          for(int j=Math.Max(0,lineno-contextLines);j<lineno;j++)output.Add(entry+":"+(j+1)+": [context] "+lines[j][..Math.Min(lines[j].Length,140)]);
          output.Add(entry+":"+(lineno+1)+": "+line[..Math.Min(line.Length,180)]);
          for(int j=lineno+1;j<Math.Min(lines.Length,lineno+contextLines+1);j++)output.Add(entry+":"+(j+1)+": [context] "+lines[j][..Math.Min(lines[j].Length,140)]);
          found++;if(found>=max)break;
         }
        }
       }else{
        bool matches=literal?Path.GetFileName(entry).Contains(pattern,comparison):System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(entry),pattern,regexOptions,TimeSpan.FromMilliseconds(100));
        if(matches){output.Add(entry);found++;}
       }
      }catch{}
     }
    }
    var id=Guid.NewGuid().ToString("N");File.WriteAllLines(SearchFile(id),output);return "session_id="+id+"; results="+found+"; scanned="+scanned+"; elapsed_ms="+stopwatch.ElapsedMilliseconds+"\n"+string.Join("\n",output.Take(30));
   }
   default:throw new InvalidDataException("unsupported operation");
  }
 }
#if QA_MODE
 static int NativeQa(){
  string dir=Path.Combine(Path.GetTempPath(),"daiki-native-qa-"+Guid.NewGuid().ToString("N"));
  Directory.CreateDirectory(dir);
  roots=[dir];State=Path.Combine(dir,"jobs");Directory.CreateDirectory(State);
  string Q(string s)=>"\""+JsonEncodedText.Encode(s).ToString()+"\"";
  string Call(string op,string json){using var data=JsonDocument.Parse(json);return Run(op,data.RootElement);}
  try{
   string docx=Path.Combine(dir,"example.docx"),xlsx=Path.Combine(dir,"example.xlsx"),pdf=Path.Combine(dir,"example.pdf");
   Call("create_document","{\"path\":"+Q(docx)+",\"content\":\"Hello native QA\"}");
   if(!Call("read_document","{\"path\":"+Q(docx)+"}").Contains("Hello native QA"))throw new Exception("DOCX read failed");
   Call("edit_block","{\"file_path\":"+Q(docx)+",\"old_string\":\"Hello\",\"new_string\":\"Updated\"}");
   if(!Call("read_document","{\"path\":"+Q(docx)+"}").Contains("Updated"))throw new Exception("DOCX edit failed");
   Call("create_document","{\"path\":"+Q(xlsx)+",\"content\":"+Q("[[\"Name\",\"Amount\"],[\"Item\",12]]")+"}");
   var a=Call("read_document","{\"path\":"+Q(xlsx)+",\"range\":\"A1:B2\"}");
   if(!a.Contains("Item")||!a.Contains("12"))throw new Exception("XLSX read failed");
   Call("edit_block","{\"file_path\":"+Q(xlsx)+",\"range\":\"B2:B2\",\"content\":[[99]]}");
   if(!Call("read_document","{\"path\":"+Q(xlsx)+",\"range\":\"A1:B2\"}").Contains("99"))throw new Exception("XLSX edit failed");
   Call("write_pdf","{\"path\":"+Q(pdf)+",\"content\":\"Native PDF\"}");
   if(!File.Exists(pdf))throw new Exception("PDF creation failed");
   var extracted=Call("read_document","{\"path\":"+Q(pdf)+",\"offset\":0,\"length\":1}");
   if(!extracted.Contains("Native PDF")||!extracted.Contains("<!-- Page: 1 -->"))throw new Exception("Native PDF extraction failed");
   string morePdf=Path.Combine(dir,"multipage.pdf");
   Call("write_pdf","{\"path\":"+Q(morePdf)+",\"content\":"+Q(string.Join("\n",new[]{"# Page 1","Content A","---PAGEBREAK---","## Page 2","Content B"}))+"}");
   var pageTwo=Call("read_document","{\"path\":"+Q(morePdf)+",\"offset\":1,\"length\":1}");
   if(!pageTwo.Contains("Content B")||pageTwo.Contains("Content A"))throw new Exception("Native PDF page selection failed");
   string editedPdf=Path.Combine(dir,"edited-pages.pdf");
   Call("write_pdf","{\"path\":"+Q(morePdf)+",\"outputPath\":"+Q(editedPdf)+",\"content\":[{\"type\":\"delete\",\"pageIndexes\":[0]}]}");
   var editedText=Call("read_document","{\"path\":"+Q(editedPdf)+",\"offset\":0,\"length\":1}");
   if(!editedText.Contains("Content B")||editedText.Contains("Content A"))throw new Exception("Native PDF page edit failed");
   var combo=Call("read_multiple_files","{\"paths\":["+Q(pdf)+","+Q(docx)+","+Q(xlsx)+"]}");
   if(!combo.Contains("Native PDF")||!combo.Contains("Updated")||!combo.Contains("99"))throw new Exception("Native mixed-document reading failed");

   var sr=Call("start_search","{\"path\":"+Q(dir)+",\"pattern\":\"example\",\"searchType\":\"files\"}");
   if(!sr.Contains("results=3"))throw new Exception("File search failed: "+sr);
   if(!Call("list_processes","{}").Contains("cpu_percent="))throw new Exception("Process metrics failed");

   // File/folder parity: recursively copy authorized content without overwriting.
   string folder=Path.Combine(dir,"qa-copy-source");
   string nested=Path.Combine(folder,"nested");
   Directory.CreateDirectory(nested);
   File.WriteAllText(Path.Combine(folder,"root.txt"),"root content");
   File.WriteAllText(Path.Combine(nested,"child.txt"),"nested content");
   string dest=Path.Combine(dir,"qa-copy-destination");
   var copied=Call("copy_file","{\"source\":"+Q(folder)+",\"destination\":"+Q(dest)+"}");
   if(!copied.Contains("files=2")||
      File.ReadAllText(Path.Combine(dest,"nested","child.txt"))!="nested content")
    throw new Exception("Recursive folder copy failed: "+copied);
   bool collisionRejected=false;
   try{Call("copy_file","{\"source\":"+Q(folder)+",\"destination\":"+Q(dest)+"}");}
   catch(InvalidDataException){collisionRejected=true;}
   if(!collisionRejected)throw new Exception("Existing directory was overwritten");
   bool recursiveRejected=false;
   try{Call("copy_file","{\"source\":"+Q(folder)+",\"destination\":"+Q(Path.Combine(folder,"inside"))+"}");}
   catch(InvalidDataException){recursiveRejected=true;}
   if(!recursiveRejected)throw new Exception("Recursive self-copy was accepted");
   bool outsideRejected=false;
   try{Call("copy_file","{\"source\":"+Q(folder)+",\"destination\":"+Q(Path.Combine(Path.GetTempPath(),"out-of-scope-"+Guid.NewGuid().ToString("N")))+"}");}
   catch(UnauthorizedAccessException){outsideRejected=true;}
   if(!outsideRejected)throw new Exception("Copy outside authorized roots was accepted");

   string sessionId=Guid.NewGuid().ToString("N");
   File.WriteAllText(InteractiveFile(sessionId,"childpid"),"65432");
   File.WriteAllText(InteractiveFile(sessionId,"out"),"Mock console\r\nC:\\QA>");
   string promptCheck=Call("interact_with_process","{\"sessionId\":\""+sessionId+"\",\"input\":\"\",\"wait_for_prompt\":true,\"timeout_ms\":500}");
   if(!promptCheck.Contains("prompt_detected=true"))throw new Exception("Interactive wait_for_prompt failed");
   File.WriteAllText(InteractiveFile(sessionId,"out"),"Mock process still working");
   string timeoutCheck=Call("interact_with_process","{\"sessionId\":\""+sessionId+"\",\"input\":\"\",\"wait_for_prompt\":true,\"timeout_ms\":150}");
   if(!timeoutCheck.Contains("prompt_detected=false"))throw new Exception("Interactive wait_for_prompt timeout failed");
   Console.WriteLine("QA_NATIVE_PASS; docx=xlsx=pdf=search=process=folder_copy=OK");
   return 0;
  }finally{Directory.Delete(dir,true);}
 }
#endif
 static int Main(string[] argv){
  try{Console.OutputEncoding=new System.Text.UTF8Encoding(false);}catch{}
#if QA_MODE
  if(argv.Length==1&&argv[0]=="--qa-native")return NativeQa();
#endif
  if(argv.Length==3&&argv[0]=="--host")return Host(argv[1],argv[2]);
  // A safe identity probe that does not require enrollment, credentials,
  // filesystem permissions, or the installed Windows agent configuration.
  if(argv.Length==1 && argv[0]=="--version"){
   Console.WriteLine(ReleaseIdentity.VersionLabel("DaikiReadTools")+" self-contained on-demand");
   return 0;
  }
  try{
   if(argv.Length!=4||argv[0]!="--operation"||argv[2]!="--json")throw new ArgumentException("Usage: --operation OP --json JSON");
   var config=JsonDocument.Parse(File.ReadAllText(@"C:\ProgramData\DaikiRemoteMCP\agent.json"));
   roots=config.RootElement.GetProperty("AllowedRoots").EnumerateArray().Select(v=>Path.GetFullPath(v.GetString()??"").TrimEnd(Path.DirectorySeparatorChar)).ToArray();
   allLocalVolumes=config.RootElement.TryGetProperty("FileAccessMode",out var access)&&access.GetString()=="all_local_volumes";
   State=Safe(config.RootElement.GetProperty("JobRoot").GetString()??"");Directory.CreateDirectory(State);
   using var args=JsonDocument.Parse(argv[3]);var result=Run(argv[1],args.RootElement);
   Console.WriteLine(result.Length>900000?result[..900000]:result);Log(argv[1],true);return 0;
  }catch(Exception e){Console.Error.WriteLine(e.GetType().Name+": "+e.Message);if(argv.Length>1&&!string.IsNullOrEmpty(State))Log(argv[1],false);return 1;}
 }
}
