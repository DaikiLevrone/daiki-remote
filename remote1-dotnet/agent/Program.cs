using System.Collections.Concurrent;
using System.Diagnostics;
using System.Security.Cryptography;
using System.ServiceProcess;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record AgentConfig(string Server,string DeviceId,string[] AllowedRoots,string[] AllowedExecutables,string JobRoot,string FileAccessMode="workdir_only",bool ScreenShareApproved=false);
internal sealed record Reply([property:JsonPropertyName("kind")] string Kind,[property:JsonPropertyName("request_id")] string RequestId,[property:JsonPropertyName("result")] string? Result,[property:JsonPropertyName("error")] string? Error);
[JsonSerializable(typeof(AgentConfig))]
[JsonSerializable(typeof(Reply))]
internal partial class AgentJsonContext : JsonSerializerContext { }

internal static partial class Program {
 static readonly JsonSerializerOptions JsonOptions=new(JsonSerializerDefaults.Web){TypeInfoResolver=AgentJsonContext.Default};
 static readonly ConcurrentDictionary<string,Process> Active=new();
 static readonly SemaphoreSlim Operations=new(4);
 // Four ordinary children; two reserved, bounded slots for the installed recovery helper.
 static readonly SemaphoreSlim NormalSlots=new(4,4),RecoverySlots=new(2,2);
 static readonly HashSet<string> RecoveryOperations=new(StringComparer.Ordinal){
  "get_config","get_agent_version","get_active_jobs","list_sessions","get_job_status",
  "get_tool_result","list_processes","get_system_metrics","get_disk_usage","get_services",
  "who_am_i","kill_process","force_terminate"
 };
 static bool IsRecoveryHelper(ProcessStartInfo info){
  string expected=Path.GetFullPath(Path.Combine(AppContext.BaseDirectory,"DaikiReadTools.exe"));
  if(!Path.IsPathFullyQualified(info.FileName)||!Path.GetFullPath(info.FileName).Equals(expected,StringComparison.OrdinalIgnoreCase))return false;
  var a=info.ArgumentList;
  return a.Count==4&&a[0]=="--operation"&&a[2]=="--json"&&RecoveryOperations.Contains(a[1]);
 }
 internal static readonly CancellationTokenSource Shutdown=new();
 static string[] Roots=[];
 static bool AllLocalVolumes=false;
 static string[] Executables=[];
 static string JobDirectory="";
 static async Task<int> Main(string[] args){
#if QA_MODE
  if(args.Length==1&&args[0]=="--qa-process-admission")return await ProcessAdmissionQa();
#endif
  if(args.Length>=2&&args[0]=="--service"){ServiceBase.Run(new DaikiWindowsService(args[1]));return 0;}
  if(args.Length==1&&args[0]=="--provision"){Provision();return 0;}
  if(args.Length==1&&args[0]=="--provision-machine"){Provision(true);return 0;}
  if(args.Length<1||!File.Exists(args[0])){Console.Error.WriteLine("Usage: DaikiRemoteAgent <agent.json>; set DAIKI_AGENT_TOKEN securely");return 2;}
  var conf=JsonSerializer.Deserialize(await File.ReadAllTextAsync(args[0]),AgentJsonContext.Default.AgentConfig);
  var token=Environment.GetEnvironmentVariable("DAIKI_AGENT_TOKEN")??ReadProtectedToken();
  if(conf is null||!Uri.TryCreate(conf.Server,UriKind.Absolute,out var server)||server.Scheme!="https"||token?.Length<32||conf.AllowedRoots.Length==0){Console.Error.WriteLine("Missing safe config/token");return 3;}
  Roots=conf.AllowedRoots.Select(x=>Path.GetFullPath(x).TrimEnd(Path.DirectorySeparatorChar)).ToArray();
  AllLocalVolumes=conf.FileAccessMode=="all_local_volumes";
  ScreenApprovedDeviceId=conf.DeviceId;
  ScreenHostOrigin=new UriBuilder(server){Scheme="wss",Port=-1,Path="",Query=""}.Uri.GetLeftPart(UriPartial.Authority);
  Executables=conf.AllowedExecutables.Select(x=>Path.GetFileName(x)??"").ToArray();
  JobDirectory=SafePath(conf.JobRoot);
  Directory.CreateDirectory(JobDirectory);
  var u=new Uri(server,"/api/agent/connect?device_id="+Uri.EscapeDataString(conf.DeviceId));
  var endpoint=new UriBuilder(u){Scheme="wss"}.Uri;
  var errors=0;
  while(true){
   try{
    using var ws=new ClientWebSocket();
    ws.Options.SetRequestHeader("Authorization","Bearer "+token);
    ws.Options.KeepAliveInterval=TimeSpan.FromSeconds(45);
    await ws.ConnectAsync(endpoint,Shutdown.Token);
    errors=0; Console.WriteLine("Connected "+conf.DeviceId);
    using var buffer=new MemoryStream(4096);
    var fragmentBuffer=new byte[16*1024];
    while(ws.State==WebSocketState.Open){
     var part=await ws.ReceiveAsync(fragmentBuffer,Shutdown.Token);
     if(part.MessageType==WebSocketMessageType.Close)break;
     if(part.MessageType!=WebSocketMessageType.Text)continue;
     if(buffer.Length+part.Count>262144)throw new InvalidDataException("Inbound message limit");
     buffer.Write(fragmentBuffer,0,part.Count);
     if(!part.EndOfMessage)continue;
     using var doc=JsonDocument.Parse(buffer.GetBuffer().AsMemory(0,(int)buffer.Length));
     buffer.SetLength(0);
     var message=doc.RootElement;
     if(!message.TryGetProperty("kind",out var kind)||kind.GetString()!="invoke")continue;
     string id=message.GetProperty("request_id").GetString()??"";
     string op=message.GetProperty("operation").GetString()??"";
     string? result=null,error=null;
     try{
      await Operations.WaitAsync();
      try{result=await Execute(op,message.GetProperty("arguments"));}
      finally{Operations.Release();}
     }catch(Exception ex){error=ex is UnauthorizedAccessException?"access_denied":ex.GetType().Name+": "+ex.Message;}
     var payload=JsonSerializer.Serialize(new Reply("result",id,result,error),AgentJsonContext.Default.Reply);
     await ws.SendAsync(Encoding.UTF8.GetBytes(payload),WebSocketMessageType.Text,true,Shutdown.Token);
    }
   }catch(OperationCanceledException)when(Shutdown.IsCancellationRequested){break;}
   catch(Exception ex){Console.Error.WriteLine("Reconnect: "+ex.GetType().Name);}
   errors=Math.Min(errors+1,7);
   try{await Task.Delay(TimeSpan.FromSeconds(Math.Min(120,1<<errors)+Random.Shared.Next(0,3)),Shutdown.Token);}catch(OperationCanceledException){break;}
  }
  return 0;
 }
 static string TokenPath=>Path.Combine(Environment.GetEnvironmentVariable("LOCALAPPDATA")??Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"DaikiRemoteMCP","agent-token.bin");
 static string MachineTokenPath=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),"DaikiRemoteMCP","agent-token-machine.bin");
 static void Provision(bool machine=false){
  byte[] raw=RandomNumberGenerator.GetBytes(32);
  string token=Convert.ToHexStringLower(raw);
  string path=machine?MachineTokenPath:TokenPath;
  var scope=machine?DataProtectionScope.LocalMachine:DataProtectionScope.CurrentUser;
  byte[] protectedData=ProtectedData.Protect(Encoding.UTF8.GetBytes(token),null,scope);
  Directory.CreateDirectory(Path.GetDirectoryName(path)!);
  File.WriteAllBytes(path,protectedData);
  Console.WriteLine("TOKEN_PATH="+path);
  Console.WriteLine("TOKEN_SHA256="+Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(token))));
  CryptographicOperations.ZeroMemory(raw);
 }
 static string? ReadProtectedToken(){
  string path=File.Exists(MachineTokenPath)?MachineTokenPath:TokenPath;
  if(!File.Exists(path))return null;
  var scope=path==MachineTokenPath?DataProtectionScope.LocalMachine:DataProtectionScope.CurrentUser;
  try{byte[] data=ProtectedData.Unprotect(File.ReadAllBytes(path),null,scope);string t=Encoding.UTF8.GetString(data);CryptographicOperations.ZeroMemory(data);return t;}
  catch(CryptographicException){return null;}
 }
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
 static readonly string[] BlockedSystemCommands={"mkfs","format","mount","umount","fdisk","dd","parted","diskpart","sudo","su","passwd","adduser","useradd","usermod","groupadd","chsh","visudo","shutdown","reboot","halt","poweroff","init","iptables","firewall","netsh","sfc","bcdedit","reg","net","sc","runas","cipher","takeown"};
 static bool AllowedReadOnlySystemQuery(string segment){
  // Allow only enumerative Windows diagnostics. Never accept shell substitution
  // or redirection; destructive invocations remain blocked by default.
  if(segment.Length>512 || segment.IndexOfAny(['$',(char)96,'<','>','%'])>=0)
   return false;
  var words=segment.Split(' ',StringSplitOptions.RemoveEmptyEntries|StringSplitOptions.TrimEntries);
  if(words.Length<2)return false;
  var command=Path.GetFileNameWithoutExtension(words[0]);
  var verb=words[1].ToLowerInvariant();
  return command.ToLowerInvariant() switch {
   "reg"=>verb=="query",
   "sc"=>verb is "query" or "queryex" or "qc",
   "sfc"=>verb=="/verifyonly",
   "bcdedit"=>verb=="/enum",
   "net"=>verb=="view",
   "netsh"=>words.Length>=3 &&
    ((verb=="interface"&&words[2].Equals("show",StringComparison.OrdinalIgnoreCase))||
     (verb=="wlan"&&words[2].Equals("show",StringComparison.OrdinalIgnoreCase))||
     (verb=="advfirewall"&&words[2].Equals("show",StringComparison.OrdinalIgnoreCase))),
   _=>false
  };
 }
 static void GuardCommandLaunch(string exe,JsonElement args){
  if(BlockedSystemCommands.Contains(Path.GetFileNameWithoutExtension(exe),StringComparer.OrdinalIgnoreCase))
   throw new UnauthorizedAccessException("Blocked system command");
  if(!args.TryGetProperty("args",out var arr)||arr.ValueKind!=JsonValueKind.Array)return;
  foreach(var value in arr.EnumerateArray()){
   if(value.ValueKind!=JsonValueKind.String)continue;
   var segments=System.Text.RegularExpressions.Regex.Split(value.GetString()??"",@"[;&|\r\n]|\s+(?:/c|-command)\s+",System.Text.RegularExpressions.RegexOptions.IgnoreCase);
   foreach(var segment in segments){
    var cleaned=segment.Trim(' ','\t','"','\'','(',')');
    var first=cleaned.Split(' ',StringSplitOptions.RemoveEmptyEntries).FirstOrDefault()??"";
    if(BlockedSystemCommands.Contains(Path.GetFileNameWithoutExtension(first),StringComparer.OrdinalIgnoreCase)&&!AllowedReadOnlySystemQuery(cleaned))
     throw new UnauthorizedAccessException("Blocked system command");
   }
  }
 }
 static string SafePath(string requested){
  if(string.IsNullOrWhiteSpace(requested)||!Path.IsPathFullyQualified(requested))throw new UnauthorizedAccessException("Absolute paths required");
  string path=Path.GetFullPath(requested);
  if(!Roots.Any(root=>path.Equals(root,StringComparison.OrdinalIgnoreCase)||path.StartsWith(root+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))&&!(AllLocalVolumes&&IsMountedLocalVolume(path)))throw new UnauthorizedAccessException("Outside allowed roots");
  var cursor=path;
  while(cursor is not null){
   if((File.Exists(cursor)||Directory.Exists(cursor))&&(File.GetAttributes(cursor)&FileAttributes.ReparsePoint)!=0)throw new UnauthorizedAccessException("Reparse points disabled");
   cursor=Path.GetDirectoryName(cursor);
  }
  return path;
 }
 static string Str(JsonElement args,string key,string fallback="")=>args.TryGetProperty(key,out var v)&&v.ValueKind==JsonValueKind.String?v.GetString()??fallback:fallback;
 static async Task<string> OfficeTool(string op,JsonElement args){
  string helper=Path.Combine(AppContext.BaseDirectory,"DaikiReadTools.exe");
  if(!File.Exists(helper))throw new FileNotFoundException("Office helper not installed",helper);
  var info=new ProcessStartInfo(helper){UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=new UTF8Encoding(false),StandardErrorEncoding=new UTF8Encoding(false)};
  info.ArgumentList.Add("--operation");info.ArgumentList.Add(op);
  info.ArgumentList.Add("--json");info.ArgumentList.Add(args.GetRawText());
  using var p=Process.Start(info)??throw new IOException("Office tool failed to start");
  using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(20));
  var stdout=p.StandardOutput.ReadToEndAsync();
  var stderr=p.StandardError.ReadToEndAsync();
  try{await p.WaitForExitAsync(timeout.Token);}catch(OperationCanceledException){p.Kill(true);throw new System.TimeoutException("Office processing timed out");}
  var result=await stdout;var error=await stderr;
  if(p.ExitCode!=0)throw new InvalidDataException(error[..Math.Min(error.Length,240)]);
  return result[..Math.Min(result.Length,65000)];
 }
 static async Task<string> Execute(string op,JsonElement args){
  switch(op){
   case "screen_start": return LaunchScreen(args);
   case "screen_stop": return StopScreen(Str(args,"room_id"));
   case "get_system_metrics":{
    using var p=Process.GetCurrentProcess();
    return $"computer={Environment.MachineName}; pid={Environment.ProcessId}; private_mb={p.PrivateMemorySize64/1048576.0:F2}; working_set_mb={p.WorkingSet64/1048576.0:F2}; cpu_ms={p.TotalProcessorTime.TotalMilliseconds:F0}; utc={DateTimeOffset.UtcNow:O}";
   }
   case "list_directory":{
    string root=SafePath(Str(args,"path"));
    int depth=Math.Clamp(args.TryGetProperty("depth",out var depthVal)&&depthVal.TryGetInt32(out int depthInt)?depthInt:1,1,5);
    var rows=new List<string>();
    var dirs=new Stack<(string Path,int Level)>();dirs.Push((root,1));
    while(dirs.Count>0&&rows.Count<1200){
     var (dir,level)=dirs.Pop();SafePath(dir);
     string[] entries;
     try{entries=Directory.GetFileSystemEntries(dir);}catch(UnauthorizedAccessException){rows.Add("[DENIED] "+Path.GetRelativePath(root,dir));continue;}
     foreach(string entry in entries.Take(300)){
      if(rows.Count>=1200)break;
      try{
       var attr=File.GetAttributes(entry);
       if((attr&FileAttributes.ReparsePoint)!=0)continue;
       bool isDir=(attr&FileAttributes.Directory)!=0;
       rows.Add((isDir?"[DIR] ":"[FILE] ")+Path.GetRelativePath(root,entry));
       if(isDir&&level<depth)dirs.Push((SafePath(entry),level+1));
      }catch(UnauthorizedAccessException){rows.Add("[DENIED] "+Path.GetRelativePath(root,entry));}
     }
     if(entries.Length>300)rows.Add("[TRUNCATED] "+Path.GetRelativePath(root,dir));
    }
    if(dirs.Count>0)rows.Add("[TRUNCATED] max_entries=1200");
    return string.Join("\n",rows);
   }
   case "read_file":{
    string path=SafePath(Str(args,"path"));
    if(new[]{".docx",".xlsx",".xlsm",".xls",".pdf"}.Contains(Path.GetExtension(path),StringComparer.OrdinalIgnoreCase))
     return await OfficeTool("read_document",args);
    var info=new FileInfo(path);
    if(!info.Exists)throw new FileNotFoundException("File missing");
    // Read-only, bounded transfer of authorized raster images for remote PDF rendering.
    // Normal read_file behavior is unchanged; this flag is used only by the PDF relay.
    if(args.TryGetProperty("imageBase64",out var imageFlag)&&imageFlag.ValueKind==JsonValueKind.True){
     string extension=info.Extension.ToLowerInvariant();
     string mime=extension switch {".png"=>"image/png",".jpg" or ".jpeg"=>"image/jpeg",
      ".gif"=>"image/gif",".webp"=>"image/webp",_=>throw new InvalidDataException("Only PNG, JPEG, GIF and WebP images are supported")};
     if(info.Length<12||info.Length>2*1024*1024)throw new InvalidDataException("Image must be between 12 bytes and 2 MiB");
     int start=0;
     if(args.TryGetProperty("byteOffset",out var imageStart)&&imageStart.TryGetInt32(out int imageByteOffset))start=imageByteOffset;
     if(start<0||start>=info.Length)throw new InvalidDataException("Image byte offset out of range");
     using var img=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read,4096,FileOptions.SequentialScan);
     var header=new byte[12];img.ReadExactly(header);
     bool imageValid=extension switch {
      ".png"=>header[0]==137&&header[1]==80&&header[2]==78&&header[3]==71&&header[4]==13&&header[5]==10,
      ".jpg" or ".jpeg"=>header[0]==255&&header[1]==216&&header[2]==255,
      ".gif"=>header[0]==71&&header[1]==73&&header[2]==70&&header[3]==56,
      ".webp"=>header[0]==82&&header[1]==73&&header[2]==70&&header[3]==70&&header[8]==87&&header[9]==69&&header[10]==66&&header[11]==80,
      _=>false
     };
     if(!imageValid)throw new InvalidDataException("Image content does not match its file type");
     img.Position=start;
     int count=(int)Math.Min(32768,info.Length-start);
     var slice=new byte[count];img.ReadExactly(slice);
     return "mime="+mime+";bytes="+info.Length+";offset="+start+";next="+(start+count)+";data="+Convert.ToBase64String(slice);
    }
    bool paged=args.TryGetProperty("offset",out _)||args.TryGetProperty("length",out _);
    if(!paged){
     if(info.Length>65536)throw new InvalidDataException("File exceeds 64 KiB; use offset and length");
     return await File.ReadAllTextAsync(path);
    }
    int offset=0,length=1000;
    if(args.TryGetProperty("offset",out var ov)&&ov.TryGetInt32(out var o))offset=o;
    if(args.TryGetProperty("length",out var lv)&&lv.TryGetInt32(out var l))length=Math.Clamp(l,1,1000);
    if(offset<0)offset=Math.Max(0,(int)Math.Min(int.MaxValue,File.ReadLines(path).LongCount())+offset);
    var lines=File.ReadLines(path).Skip(offset).Take(length).ToArray();
    string text=string.Join("\n",lines);
    if(Encoding.UTF8.GetByteCount(text)>60000)throw new InvalidDataException("Requested range exceeds 60 KiB; reduce length");
    return "offset="+offset+";lines="+lines.Length+";content:\n"+text;
   }
   case "write_file":{
    string path=SafePath(Str(args,"path"));
    if(new[]{".docx",".xlsx"}.Contains(Path.GetExtension(path),StringComparer.OrdinalIgnoreCase)){
     if(File.Exists(path))throw new IOException("Office document exists; use edit_block or a new file");
     return await OfficeTool("create_document",args);
    }
    string contents=Str(args,"content");
    if(Encoding.UTF8.GetByteCount(contents)>65536)throw new InvalidDataException("Max 64 KiB per write; use append chunks");
    string dir=Path.GetDirectoryName(path)??throw new InvalidDataException("No parent");
    SafePath(dir);Directory.CreateDirectory(dir);
    string mode=Str(args,"mode","rewrite");
    if(mode=="append"){
     await using(var stream=new FileStream(path,FileMode.Append,FileAccess.Write,FileShare.Read,4096,true)){
      var bytes=new UTF8Encoding(false).GetBytes(contents);await stream.WriteAsync(bytes);
     }
    }else if(mode=="rewrite"){
     string tmp=SafePath(path+"."+Guid.NewGuid().ToString("N")+".tmp");
     try{await File.WriteAllTextAsync(tmp,contents,new UTF8Encoding(false));File.Move(tmp,path,true);}
     finally{if(File.Exists(tmp))File.Delete(tmp);}
    }else throw new InvalidDataException("mode must be rewrite or append");
    return "written="+path+";mode="+mode+";bytes="+Encoding.UTF8.GetByteCount(contents);
   }
   case "start_process":{
    string exe=Str(args,"executable");var executableName=Path.GetFileName(exe);
    if(executableName.Length==0||!Executables.Contains(executableName,StringComparer.OrdinalIgnoreCase))throw new UnauthorizedAccessException("Executable not allowed");
    GuardCommandLaunch(exe,args);
    string wd=SafePath(Str(args,"working_directory"));
    string job=Guid.NewGuid().ToString("N");
    var process=new Process();process.StartInfo=new ProcessStartInfo(exe){UseShellExecute=false,CreateNoWindow=true,WorkingDirectory=wd,RedirectStandardOutput=true,RedirectStandardError=true};
    if(executableName.Equals("DaikiReadTools.exe",StringComparison.OrdinalIgnoreCase)){
     process.StartInfo.StandardOutputEncoding=new UTF8Encoding(false);
     process.StartInfo.StandardErrorEncoding=new UTF8Encoding(false);
    }
    if(args.TryGetProperty("args",out var av)&&av.ValueKind==JsonValueKind.Array){
     foreach(var a in av.EnumerateArray()){if(a.ValueKind!=JsonValueKind.String)throw new InvalidDataException("args must be strings");process.StartInfo.ArgumentList.Add(a.GetString()??"");}
    }
    string stdout=Path.Combine(JobDirectory,job+".out"),stderr=Path.Combine(JobDirectory,job+".err");
    bool recovery=IsRecoveryHelper(process.StartInfo);
    var slots=recovery?RecoverySlots:NormalSlots;
    if(!slots.Wait(0)){process.Dispose();throw new InvalidOperationException(recovery?"Recovery process capacity busy; retry shortly":"Too many active processes (4 ordinary jobs; recovery available)");}
    try{
     if(!process.Start())throw new InvalidOperationException("Process did not start");
    }catch{slots.Release();process.Dispose();throw;}
    int childPid=process.Id;
    Active[job]=process;
    var drain=new CancellationTokenSource();
    var outTask=PumpOutput(process.StandardOutput,stdout,drain.Token);
    var errTask=PumpOutput(process.StandardError,stderr,drain.Token);
    _=TrackProcess(job,process,slots,recovery,drain,outTask,errTask);
    // Metadata failure must never orphan a successfully launched child or retain a slot.
    try{await File.WriteAllTextAsync(Path.Combine(JobDirectory,job+".pid"),childPid.ToString(System.Globalization.CultureInfo.InvariantCulture));}
    catch(Exception e){Console.Error.WriteLine("Job pid: "+e.GetType().Name);}
    return "job_id="+job+";pid="+childPid+";status=running";
   }
   case "read_process_output":{
    string job=Str(args,"job_id");
    if(string.IsNullOrEmpty(job)&&args.TryGetProperty("pid",out var pidValue)&&pidValue.TryGetInt32(out var requestedPid)&&requestedPid>0){
     job=Active.FirstOrDefault(x=>{try{return x.Value.Id==requestedPid;}catch{return false;}}).Key??"";
     if(string.IsNullOrEmpty(job)){
      foreach(var f in Directory.EnumerateFiles(JobDirectory,"*.pid").TakeLast(500)){
       if(int.TryParse(File.ReadAllText(f),out var candidate)&&candidate==requestedPid){job=Path.GetFileNameWithoutExtension(f);break;}
      }
     }
    }
    if(!System.Text.RegularExpressions.Regex.IsMatch(job,"^[0-9a-f]{32}$"))throw new InvalidDataException("Bad or unknown job/PID");
    string suffix=Str(args,"stream","out");
    if(suffix!="out"&&suffix!="err")throw new InvalidDataException("Bad stream");
    long offset=0;if(args.TryGetProperty("offset",out var n)&&n.TryGetInt64(out var x))offset=Math.Max(0,x);
    string path=Path.Combine(JobDirectory,job+"."+suffix);
    int waitMs=0;if(args.TryGetProperty("timeout_ms",out var timeoutVal)&&timeoutVal.TryGetInt32(out var requestedWait))waitMs=Math.Clamp(requestedWait,0,3000);
    var waitTimer=Stopwatch.StartNew();
    while(waitTimer.ElapsedMilliseconds<waitMs){
     if(File.Exists(path)&&new FileInfo(path).Length>offset)break;
     if(File.Exists(Path.Combine(JobDirectory,job+".exit")))break;
     await Task.Delay(100);
    }
    if(!File.Exists(path))return "not_found_or_pending";
    using var fs=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
    fs.Position=Math.Min(offset,fs.Length);
    int requestedLength=65536;if(args.TryGetProperty("length",out var length)&&length.TryGetInt32(out var nbytes))requestedLength=Math.Clamp(nbytes,1,65536);
    byte[] bytes=new byte[Math.Min(requestedLength,(int)Math.Min(int.MaxValue,fs.Length-fs.Position))];
    int count=await fs.ReadAsync(bytes);
    string output=Encoding.UTF8.GetString(bytes,0,count);
    string exitPath=Path.Combine(JobDirectory,job+".exit");
    bool complete=File.Exists(exitPath);
    string status=complete?"finished":Active.ContainsKey(job)?"running":"unknown";
    string exitInfo=complete?";exit_code="+(await File.ReadAllTextAsync(exitPath)).Trim():"";
    return $"status={status}{exitInfo};next_offset={fs.Position};output:\n"+output;
   }
   default:throw new UnauthorizedAccessException("Unknown or disabled operation");
  }
 }
 static async Task PumpOutput(StreamReader reader,string path,CancellationToken token){
  const long limit=16L*1024*1024;
  FileStream? fs=null;
  try{
   try{fs=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite,4096,true);}
   catch(Exception e){Console.Error.WriteLine("Output file: "+e.GetType().Name);}
   char[] chars=new char[4096];long stored=0;
   while(true){
    int n=await reader.ReadAsync(chars.AsMemory(),token);
    if(n==0)break;
    if(fs is null||stored>=limit)continue; // drain even when the capture cap or disk error is reached
    var data=Encoding.UTF8.GetBytes(chars,0,n);
    try{
     int count=(int)Math.Min(data.Length,limit-stored);
     await fs.WriteAsync(data.AsMemory(0,count),token);stored+=count;
    }catch(Exception e)when(e is not OperationCanceledException){
     Console.Error.WriteLine("Output write: "+e.GetType().Name);
     try{await fs.DisposeAsync();}catch{}fs=null;
    }
   }
  }catch(OperationCanceledException)when(token.IsCancellationRequested){}
  catch(Exception e){Console.Error.WriteLine("Output capture: "+e.GetType().Name);}
  finally{if(fs is not null)try{await fs.DisposeAsync();}catch{}}
 }
 static async Task TrackProcess(string job,Process p,SemaphoreSlim slots,bool recovery,CancellationTokenSource drain,Task stdout,Task stderr){
  // The process lifetime, not output EOF or metadata persistence, owns the admission slot.
  int exitCode;
  try{
   var wait=p.WaitForExitAsync();
   if(recovery&&await Task.WhenAny(wait,Task.Delay(TimeSpan.FromSeconds(20)))!=wait){
    try{if(!p.HasExited)p.Kill(true);}catch(Exception e){Console.Error.WriteLine("Recovery timeout: "+e.GetType().Name);}
   }
   await wait;
   exitCode=p.ExitCode;
  }catch(Exception e){
   Console.Error.WriteLine("Job wait: "+e.GetType().Name);
   // Do not release capacity on a wait API failure while the owned child still runs.
   while(true){
    try{if(p.HasExited){exitCode=p.ExitCode;break;}}
    catch(Exception probe){Console.Error.WriteLine("Job probe: "+probe.GetType().Name);}
    await Task.Delay(250);
   }
  }
  slots.Release();
  try{
   var pumps=Task.WhenAll(stdout,stderr);
   if(await Task.WhenAny(pumps,Task.Delay(TimeSpan.FromSeconds(2)))!=pumps){
    drain.Cancel(); // a detached grandchild may still hold the original pipe
    await Task.WhenAny(pumps,Task.Delay(TimeSpan.FromSeconds(1)));
   }
   // Publish the exit marker atomically so a polling reader never sees a locked or partial file.
   string exitPath=Path.Combine(JobDirectory,job+".exit"),exitTemp=exitPath+".tmp";
   try{
    await File.WriteAllTextAsync(exitTemp,exitCode.ToString(System.Globalization.CultureInfo.InvariantCulture));
    File.Move(exitTemp,exitPath,true);
   }finally{if(File.Exists(exitTemp))File.Delete(exitTemp);}
  }catch(Exception e){Console.Error.WriteLine("Job exit: "+e.GetType().Name);}
  finally{Active.TryRemove(job,out _);drain.Cancel();drain.Dispose();p.Dispose();}
 }
 internal static Task<int> RunHosted(string path)=>Main(new[]{path});
}
internal sealed class DaikiWindowsService : ServiceBase {
 readonly string _config;
 Task<int>? _runner;
 public DaikiWindowsService(string config){_config=config;ServiceName="DaikiRemoteMCP";CanStop=true;CanShutdown=true;AutoLog=false;}
 protected override void OnStart(string[] args){_runner=Task.Run(()=>Program.RunHosted(_config));}
 protected override void OnStop(){Program.StopAllScreens();Program.Shutdown.Cancel();try{_runner?.Wait(TimeSpan.FromSeconds(12));}catch(AggregateException){}}
 protected override void OnShutdown()=>OnStop();
}
