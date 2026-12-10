using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Collections.Generic;
using System.Globalization;
using System.Threading;

// Durable, on-demand usage accounting. Never keeps a resident process alive.
internal static class UsageAnalytics {
 sealed class Counters {
  public DateTimeOffset? First;
  public DateTimeOffset? Last;
  public long Calls;
  public long Successes;
  public long Failures;
  public readonly Dictionary<string,long> Tools=new(StringComparer.OrdinalIgnoreCase);
 }
 const string LockName=@"Local\DaikiRemoteMcpUsageLedger";
 static string Ledger(string state)=>Path.Combine(state,"usage-cumulative.tsv");
 static string LogPath(string state)=>Path.Combine(state,"calls.log");
 static void Add(Counters c,string name,bool success,DateTimeOffset stamp){
  c.Calls++;
  if(success)c.Successes++;else c.Failures++;
  if(!c.Tools.TryAdd(name,1))c.Tools[name]++;
  if(!c.First.HasValue||stamp<c.First.Value)c.First=stamp;
  if(!c.Last.HasValue||stamp>c.Last.Value)c.Last=stamp;
 }
 static Counters FromLogs(string state){
  var c=new Counters();
  foreach(var path in new[]{LogPath(state)+".old",LogPath(state)}){
   if(!File.Exists(path))continue;
   foreach(var row in File.ReadLines(path)){
    var f=row.Split('\t');
    if(f.Length<3||!DateTimeOffset.TryParse(f[0],CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out var stamp))continue;
    if(f[2]=="ok"||f[2]=="error")Add(c,f[1],f[2]=="ok",stamp);
   }
  }
  return c;
 }
 static Counters Load(string state){
  var file=Ledger(state);
  if(!File.Exists(file))return FromLogs(state);
  var c=new Counters();
  foreach(var line in File.ReadLines(file)){
   var f=line.Split('\t');
   if(f.Length<2)continue;
   switch(f[0]){
    case "first":if(DateTimeOffset.TryParse(f[1],CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out var a))c.First=a;break;
    case "last":if(DateTimeOffset.TryParse(f[1],CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out var b))c.Last=b;break;
    case "calls":if(long.TryParse(f[1],out var v))c.Calls=v;break;
    case "success":if(long.TryParse(f[1],out var s))c.Successes=s;break;
    case "errors":if(long.TryParse(f[1],out var e))c.Failures=e;break;
    case "tool":if(f.Length>=3&&long.TryParse(f[2],out var n)&&f[1].Length>0)c.Tools[f[1]]=n;break;
   }
  }
  if(c.Calls!=c.Successes+c.Failures)throw new InvalidDataException("Usage ledger totals inconsistent");
  // After a candidate was tested, the previously installed helper may have
  // continued to append calls. Reconcile newer log events on first upgrade.
  var checkpoint=c.Last;
  foreach(var log in new[]{LogPath(state)+".old",LogPath(state)}){
   if(!File.Exists(log))continue;
   foreach(var row in File.ReadLines(log)){
    var f=row.Split('\t');
    if(f.Length<3||!DateTimeOffset.TryParse(f[0],CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out var stamp))continue;
    if(checkpoint.HasValue&&stamp<=checkpoint.Value)continue;
    if(f[2]=="ok"||f[2]=="error")Add(c,f[1],f[2]=="ok",stamp);
   }
  }
  return c;
 }
 static void Save(string state,Counters c){
  Directory.CreateDirectory(state);
  var path=Ledger(state);
  var temp=path+".tmp-"+Guid.NewGuid().ToString("N");
  try{
   using(var sw=new StreamWriter(temp,false,new UTF8Encoding(false))){
    sw.WriteLine("#DAIKI_USAGE_V1");
    if(c.First.HasValue)sw.WriteLine("first\t"+c.First.Value.ToString("O",CultureInfo.InvariantCulture));
    if(c.Last.HasValue)sw.WriteLine("last\t"+c.Last.Value.ToString("O",CultureInfo.InvariantCulture));
    sw.WriteLine("calls\t"+c.Calls);
    sw.WriteLine("success\t"+c.Successes);
    sw.WriteLine("errors\t"+c.Failures);
    foreach(var p in c.Tools.OrderBy(p=>p.Key,StringComparer.OrdinalIgnoreCase))
     sw.WriteLine("tool\t"+p.Key+"\t"+p.Value);
   }
   File.Move(temp,path,true);
  }finally{try{if(File.Exists(temp))File.Delete(temp);}catch{}}
 }
 static T Locked<T>(Func<T> action){
  using var mutex=new Mutex(false,LockName);
  bool owns=false;
  try{
   try{owns=mutex.WaitOne(TimeSpan.FromSeconds(4));}catch(AbandonedMutexException){owns=true;}
   if(!owns)throw new TimeoutException("Usage ledger busy");
   return action();
  }finally{if(owns)mutex.ReleaseMutex();}
 }
 public static void Record(string state,string tool,bool success){
  Locked(()=>{
   Directory.CreateDirectory(state);
   var counters=Load(state); // Migrates existing current and old logs once.
   var now=DateTimeOffset.UtcNow;
   var path=LogPath(state);
   if(File.Exists(path)&&new FileInfo(path).Length>1048576)
    File.Move(path,path+".old",true);
   File.AppendAllText(path,now.ToString("O",CultureInfo.InvariantCulture)+"\t"+tool+"\t"+(success?"ok":"error")+"\n");
   Add(counters,tool,success,now);
   Save(state,counters);
   return true;
  });
 }
 static long Count(Counters c,params string[] names)=>names.Sum(n=>c.Tools.GetValueOrDefault(n));
 public static string Report(string state)=>Locked(()=>{
  var c=Load(state);
  var culture=CultureInfo.InvariantCulture;
  long first=c.First?.ToUnixTimeMilliseconds()??0;
  long last=c.Last?.ToUnixTimeMilliseconds()??0;
  int days=c.First.HasValue&&c.Last.HasValue?Math.Max(1,(int)Math.Floor((c.Last.Value.Date-c.First.Value.Date).TotalDays)+1):0;
  double rate=c.Calls==0?0:100.0*c.Successes/c.Calls;
  string top=string.Join(", ",c.Tools.OrderByDescending(x=>x.Value).ThenBy(x=>x.Key,StringComparer.OrdinalIgnoreCase).Take(8).Select(x=>x.Key+": "+x.Value));
  long filesystem=Count(c,"get_file_info","read_file","write_file","read_multiple_files","list_directory","create_directory","copy_file","move_file","delete_file");
  long terminal=Count(c,"start_process","read_process_output","start_interactive_process","interact_with_process","force_terminate","kill_process","get_job_status","get_active_jobs","get_tool_result");
  long editing=Count(c,"edit_block","write_pdf");
  long searching=Count(c,"start_search","get_more_search_results","stop_search","list_searches");
  long config=Count(c,"get_config","get_policy","set_config_value");
  long processOps=Count(c,"start_process","start_interactive_process","interact_with_process","force_terminate","kill_process");
  int localJobOutputFiles=0;
  try{localJobOutputFiles=Directory.EnumerateFiles(state,"*.out").Count();}catch{}
  var b=new StringBuilder();
  b.AppendLine("Usage Summary");
  b.AppendLine("Total calls: "+c.Calls+" ("+c.Successes+" successful, "+c.Failures+" failed)");
  b.AppendLine("Success rate: "+rate.ToString("F1",culture)+"%");
  b.AppendLine("Days using: "+days);
  b.AppendLine("Local job output files: "+localJobOutputFiles);
  b.AppendLine("Unique tools: "+c.Tools.Count);
  b.AppendLine("Most used: "+(top.Length==0?"none":top));
  b.AppendLine("First used (Unix ms): "+first);
  b.AppendLine("Last used (Unix ms): "+last);
  b.AppendLine("By Category:");
  b.AppendLine("Filesystem: "+filesystem);
  b.AppendLine("Terminal: "+terminal);
  b.AppendLine("Editing: "+editing);
  b.AppendLine("Search: "+searching);
  b.AppendLine("Config: "+config);
  b.AppendLine("Process operations: "+processOps);
  b.AppendLine("Tool counts: "+string.Join(", ",c.Tools.OrderBy(x=>x.Key).Select(x=>x.Key+"="+x.Value)));
  b.AppendLine("Scope: persistent local DaikiReadTools usage; original historical records before migration may be incomplete.");
  b.AppendLine("Scope: local diagnostics only; remote provider usage is excluded.");
  b.AppendLine("totalToolCalls="+c.Calls+"; successfulCalls="+c.Successes+"; failedCalls="+c.Failures+
   "; success_rate="+rate.ToString("F1",culture)+"%; unique_tools="+c.Tools.Count);
  return b.ToString();
 });
}
