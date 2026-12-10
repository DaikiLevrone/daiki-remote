using System.ComponentModel;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

internal static partial class Program {
 static string ScreenHostOrigin="";
 static string ScreenApprovedDeviceId="";
 static readonly object ScreenGuard=new();
 static Process? ScreenChild;
 static string? ScreenRoom;

 [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
 struct WtsSession { public int SessionID; public IntPtr Station; public int State; }
 [DllImport("wtsapi32.dll",EntryPoint="WTSEnumerateSessionsW",SetLastError=true)]
 static extern bool EnumerateSessions(IntPtr server,int reserved,int version,out IntPtr rows,out int count);
 [DllImport("wtsapi32.dll")] static extern void WTSFreeMemory(IntPtr memory);
 [DllImport("wtsapi32.dll",SetLastError=true)] static extern bool WTSQueryUserToken(uint session,out IntPtr token);
 [DllImport("wtsapi32.dll",EntryPoint="WTSSendMessageW",CharSet=CharSet.Unicode,SetLastError=true)]
 [return:MarshalAs(UnmanagedType.Bool)] static extern bool WTSSendMessage(IntPtr server,uint session,
  string title,int titleLength,string message,int messageLength,int style,int seconds,out int response,bool wait);
 [DllImport("kernel32.dll",SetLastError=true)] static extern bool CloseHandle(IntPtr handle);
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
 struct STARTUPINFO {
  public int cb; public string? reserved; public string? desktop; public string? title;
  public int x,y,xSize,ySize,xCountChars,yCountChars,fillAttribute,flags;
  public ushort showWindow,cbReserved2;
  public IntPtr reserved2,stdInput,stdOutput,stdError;
 }
 [StructLayout(LayoutKind.Sequential)]
 struct PROCESS_INFORMATION { public IntPtr process,thread; public int processId,threadId; }
 [DllImport("advapi32.dll",EntryPoint="CreateProcessAsUserW",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern bool CreateProcessAsUser(IntPtr userToken,string? exe,StringBuilder commandLine,
  IntPtr processAttributes,IntPtr threadAttributes,bool inheritHandles,uint flags,IntPtr environment,
  string? currentDirectory,ref STARTUPINFO startup,out PROCESS_INFORMATION info);

 static uint FindActiveUserSession() {
  if(!EnumerateSessions(IntPtr.Zero,0,1,out var ptr,out int count))
   throw new Win32Exception(Marshal.GetLastWin32Error(),"Cannot enumerate Windows sessions");
  try {
   int size=Marshal.SizeOf<WtsSession>();
   for(int i=0;i<count;i++){
    var s=Marshal.PtrToStructure<WtsSession>(IntPtr.Add(ptr,i*size));
    // WTSActive=0. Never capture in session 0 or from a disconnected user.
    if(s.SessionID>0 && s.State==0)return (uint)s.SessionID;
   }
  }finally{WTSFreeMemory(ptr);}
  throw new InvalidOperationException("No active interactive Windows desktop");
 }
 static string ScreenConsentPath=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),"DaikiRemoteMCP","screen-consent.dat");
 static bool HasStoredScreenConsent(){
  if(string.IsNullOrEmpty(ScreenApprovedDeviceId))return false;
  try{
   var encrypted=File.ReadAllBytes(ScreenConsentPath);
   // New installation consent is bound to the device and machine, not to
   // whichever Windows user happens to run the installer.
   try{
    var saved=Encoding.UTF8.GetString(ProtectedData.Unprotect(encrypted,null,DataProtectionScope.LocalMachine));
    if(saved=="screen-consent-v1:"+ScreenApprovedDeviceId)return true;
   }catch(CryptographicException){}
   // Preserve previously accepted opt-in records created by the SYSTEM service.
   try{
    var legacy=Encoding.UTF8.GetString(ProtectedData.Unprotect(encrypted,null,DataProtectionScope.CurrentUser));
    if(legacy==ScreenApprovedDeviceId)return true;
   }catch(CryptographicException){}
  }catch(IOException){}catch(UnauthorizedAccessException){}
  return false;
 }
 static void RequireScreenConsent(uint session){
  // Consent is explicit and collected exactly once in the interactive
  // installer. Never open a Windows Yes/No dialog during a screen request.
  // A declined or headless installation remains unable to share its screen.
  if(HasStoredScreenConsent())return;
  throw new UnauthorizedAccessException("screen_consent_required_during_installer");
 }
 static string LaunchScreen(JsonElement args) {
  string room=Str(args,"room_id"), token=Str(args,"host_token");
  if(!Regex.IsMatch(room,"^[a-f0-9]{32}$")||!Regex.IsMatch(token,"^[a-f0-9]{64}$"))
   throw new InvalidDataException("Invalid authorized screen session");
  if(!Uri.TryCreate(ScreenHostOrigin,UriKind.Absolute,out var uri) || uri.Scheme!="wss")
   throw new InvalidOperationException("Untrusted screen relay");
  var exe=Path.Combine(AppContext.BaseDirectory,"DaikiScreenHost.exe");
  if(!File.Exists(exe))throw new FileNotFoundException("Screen helper not installed",exe);
  lock(ScreenGuard) {
   if(ScreenChild is { HasExited:false })throw new InvalidOperationException("A screen session is already active");
   var session=FindActiveUserSession();
   RequireScreenConsent(session);
   if(!WTSQueryUserToken(session,out var tokenHandle))
    throw new Win32Exception(Marshal.GetLastWin32Error(),"Cannot access active user session");
   try{
    var startup=new STARTUPINFO{cb=Marshal.SizeOf<STARTUPINFO>(),desktop=@"winsta0\default"};
    // The new interactive console is the persistent visible sharing indicator.
    // Closing its window immediately ends screen transmission.
    var line=new StringBuilder($"\"{exe}\" --host \"{ScreenHostOrigin}\" {room} {token}");
    if(!CreateProcessAsUser(tokenHandle,exe,line,IntPtr.Zero,IntPtr.Zero,false,0x10,IntPtr.Zero,
       Path.GetDirectoryName(exe),ref startup,out var pi))
     throw new Win32Exception(Marshal.GetLastWin32Error(),"Cannot launch visible screen indicator");
    try{ScreenChild=Process.GetProcessById(pi.processId);ScreenRoom=room;}
    finally{if(pi.process!=IntPtr.Zero)CloseHandle(pi.process);if(pi.thread!=IntPtr.Zero)CloseHandle(pi.thread);}
    return "screen_start_accepted;session="+session+";indicator=visible;timeout_seconds=1800";
   }finally{CloseHandle(tokenHandle);}
  }
 }
 static string StopScreen(string room) {
  if(!Regex.IsMatch(room,"^[a-f0-9]{32}$"))throw new InvalidDataException("Invalid screen session");
  lock(ScreenGuard) {
   if(ScreenRoom!=room)return "screen_not_active";
   if(ScreenChild is { HasExited:false })ScreenChild.Kill(true);
   ScreenChild?.Dispose();ScreenChild=null;ScreenRoom=null;
   return "screen_stopped";
  }
 }
 internal static void StopAllScreens(){
  lock(ScreenGuard){
   try{if(ScreenChild is { HasExited:false })ScreenChild.Kill(true);}catch{}
   ScreenChild?.Dispose();ScreenChild=null;ScreenRoom=null;
  }
 }
}
