using System;
using System.IO;
using System.Text.Json;

// Single source of truth for the version actually installed on this computer.
// This reads the already existing release metadata; it never modifies device policy.
internal static class ReleaseIdentity {
 public static string VersionLabel(string prefix,string? releasePath=null){
  releasePath??=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
   "DaikiRemoteMCP","release.json");
  try{
   using var json=JsonDocument.Parse(File.ReadAllText(releasePath));
   var root=json.RootElement;
   if(root.ValueKind!=JsonValueKind.Object ||
      !root.TryGetProperty("version",out var ver) || ver.ValueKind!=JsonValueKind.String ||
      !root.TryGetProperty("build_number",out var build) || !build.TryGetInt32(out var number) ||
      number<1)return prefix+" version unavailable";
   var version=ver.GetString()??"";
   if(version.Length<3||version.Length>80||!version.All(c=>char.IsLetterOrDigit(c)||c is '.' or '-' or '_' or '+'))
    return prefix+" version unavailable";
   return prefix+" "+version+" (build "+number+")";
  }catch(Exception ex) when(ex is IOException or UnauthorizedAccessException or JsonException or ArgumentException){
   return prefix+" version unavailable";
  }
 }
}
