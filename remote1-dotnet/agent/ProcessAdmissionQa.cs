#if QA_MODE
using System.Diagnostics;
using System.Text.Json;
internal static partial class Program {
 static async Task<int> ProcessAdmissionQa(){
  string root=Path.Combine(Path.GetTempPath(),"DaikiAdmissionQA-"+Guid.NewGuid().ToString("N"));
  Directory.CreateDirectory(root);Roots=[root];AllLocalVolumes=false;JobDirectory=root;
  Executables=["cmd.exe","powershell.exe","DaikiReadTools.exe","Daiki_No_Such_Executable_640.exe"];
  int checks=0;
  void Check(bool value,string name){if(!value)throw new Exception("FAIL "+name);checks++;Console.WriteLine("PASS "+name);}
  string Q(string x)=>"\""+JsonEncodedText.Encode(x).ToString()+"\"";
  string helper=Path.Combine(AppContext.BaseDirectory,"DaikiReadTools.exe");
  async Task<string> Start(string exe,params string[] argv){
   using var d=JsonDocument.Parse("{\"executable\":"+Q(exe)+",\"working_directory\":"+Q(root)+",\"args\":["+string.Join(",",argv.Select(Q))+"]}");
   var r=await Execute("start_process",d.RootElement);
   return r.Split(';')[0]["job_id=".Length..];
  }
  async Task<int> Wait(string id,int seconds=30){
   string path=Path.Combine(root,id+".exit");var sw=Stopwatch.StartNew();
   while(sw.Elapsed.TotalSeconds<seconds){if(File.Exists(path)){var text=await File.ReadAllTextAsync(path);if(int.TryParse(text,out int code))return code;}await Task.Delay(50);}
   throw new TimeoutException("Missing exit marker "+id);
  }
  async Task<string> Read(string id){
   using var d=JsonDocument.Parse("{\"job_id\":"+Q(id)+",\"length\":65536}");
   return await Execute("read_process_output",d.RootElement);
  }
  ProcessStartInfo Spec(string file,string op){var p=new ProcessStartInfo(file);p.ArgumentList.Add("--operation");p.ArgumentList.Add(op);p.ArgumentList.Add("--json");p.ArgumentList.Add("{}");return p;}
  try{
   Check(IsRecoveryHelper(Spec(helper,"get_config")),"exact trusted helper recovery route");
   Check(!IsRecoveryHelper(Spec(Path.Combine(root,"DaikiReadTools.exe"),"get_config")),"imitation helper excluded");
   Check(!IsRecoveryHelper(Spec(helper,"start_interactive_process")),"long-lived launch excluded");
   Check(!IsRecoveryHelper(Spec(helper,"set_config_value")),"settings changes excluded");

   // PowerShell parity: permit bounded read-only diagnostics, not mutations.
   void PolicyCheck(string line,bool expected){
    using var request=JsonDocument.Parse("{\"args\":[\"-Command\","+Q(line)+"]}");
    bool admitted;
    try{GuardCommandLaunch("powershell.exe",request.RootElement);admitted=true;}
    catch(UnauthorizedAccessException){admitted=false;}
    Check(admitted==expected,"safe system query policy: "+line);
   }
   PolicyCheck("reg query HKLM\\SOFTWARE\\Microsoft",true);
   PolicyCheck("sc query",true);
   PolicyCheck("netsh interface show interface",true);
   PolicyCheck("bcdedit /enum",true);
   PolicyCheck("sfc /verifyonly",true);
   PolicyCheck("reg add HKLM\\SOFTWARE\\Microsoft",false);
   PolicyCheck("sc stop WinDefend",false);
   PolicyCheck("netsh interface set interface Ethernet disable",false);
   PolicyCheck("reg query HKLM\\SOFTWARE\\Microsoft $('unsafe')",false);

   for(int i=0;i<40;i++){var id=await Start("cmd.exe","/d","/c","exit /b 0");if(await Wait(id)!=0)throw new Exception("short job");}
   Check(NormalSlots.CurrentCount==4,"40 actual dispatcher jobs release capacity");
   try{await Start("Daiki_No_Such_Executable_640.exe");throw new Exception("unexpected start");}catch(System.ComponentModel.Win32Exception){}
   Check(NormalSlots.CurrentCount==4,"dispatcher failed start releases capacity");
   var jobs=new List<string>();
   for(int i=0;i<4;i++)jobs.Add(await Start("powershell.exe","-NoProfile","-NonInteractive","-Command","Start-Sleep -Seconds 30"));
   Check(NormalSlots.CurrentCount==0,"four real processes fill normal lane");
   try{await Start("cmd.exe","/d","/c","exit /b 0");throw new Exception("normal limit not enforced");}
   catch(InvalidOperationException ex)when(ex.Message.Contains("Too many active")){}
   Check(NormalSlots.CurrentCount==0,"fifth normal process refused");
   var recovery=await Start(helper,"--operation","get_agent_version","--json","{}");
   Check(await Wait(recovery)==0&&(await Read(recovery)).Contains("DaikiReadTools"),"actual helper works at full normal capacity");
   int target=int.Parse(File.ReadAllText(Path.Combine(root,jobs[0]+".pid")));
   var kill=await Start(helper,"--operation","kill_process","--json","{\"pid\":"+target+",\"confirm_pid\":"+target+"}");
   Check(await Wait(kill)==0,"actual confirmed recovery kill succeeds");
   await Wait(jobs[0]);Check(NormalSlots.CurrentCount>=1,"recovery frees normal capacity");
   foreach(var id in jobs.Skip(1)){if(Active.TryGetValue(id,out var p)&&!p.HasExited)p.Kill(true);await Wait(id);}
   Check(NormalSlots.CurrentCount==4&&RecoverySlots.CurrentCount==2,"both lanes recovered");
   var large=await Start("powershell.exe","-NoProfile","-NonInteractive","-Command","[Console]::Out.Write(('X'*17825792)); [Console]::Error.Write('done')");
   Check(await Wait(large,60)==0,"output beyond cap drains without deadlock");
   Check(new FileInfo(Path.Combine(root,large+".out")).Length==16L*1024*1024,"output file capped at 16 MiB");
   Check(File.ReadAllText(Path.Combine(root,large+".err")).Contains("done"),"stderr retained");
   Check(NormalSlots.CurrentCount==4,"no slot leak after large output");
   Console.WriteLine("AGENT_PROCESS_QA_PASS="+checks);return 0;
  }catch(Exception e){Console.Error.WriteLine(e);return 1;}
  finally{
   foreach(var p in Active.Values){try{if(!p.HasExited)p.Kill(true);}catch{}}
   await Task.Delay(1000);try{Directory.Delete(root,true);}catch{}
  }
 }
}
#endif
