# Uninstall Daiki Remote MCP

Only a device owner or authorized administrator should perform removal.

Open PowerShell as administrator and run the reviewed
`installer/uninstall.ps1` script from this repository:

```powershell
powershell.exe -NoProfile -File .\installer\uninstall.ps1
```

This stops and removes the `DaikiRemoteMCP` Windows service, removes its
scheduled update task and deletes the installed application binaries.
The default operation **preserves** local device configuration, authorization
state and operational logs in `C:\ProgramData\DaikiRemoteMCP`.

To remove those Daiki-specific state files too, review the script and run
`-PurgeDaikiState` explicitly. It never deletes arbitrary user documents,
the configured allowed roots, files outside its own installation directories,
or any files held by external providers.

Uninstalling a local agent does not automatically remove remote-side
account records. Contact the maintainer for deletion requests:
https://github.com/DaikiLevrone.
