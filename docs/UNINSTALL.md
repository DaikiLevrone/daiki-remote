# Uninstall

To remove the installed Windows agent, use Windows **Installed apps** when a signed installer is available. If an older service-based installation exists, an administrator can first stop and delete only the specific Daiki service and remove the software directory.

A reviewable PowerShell helper is included at `scripts/Uninstall-DaikiRemote.ps1`. Its default mode preserves local settings, keys, work folders and user data. Removing those requires a separate explicit data-retention decision.

The helper is **not automatically executed** and should be reviewed before use.
