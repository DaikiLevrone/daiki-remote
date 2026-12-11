# Daiki Remote 1 (MCP) installer and QA evidence

**December 11, 2026 — no production installations or services changed by these tests.**

## New publicly built unsigned QA distribution

- Public release: https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3
- Source commit: `3144757de420a4834a9c2a4a1bbb556afaab8b90`
- GitHub Windows CI: https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565
- **5** source-built Windows Native AOT executables; **18** Chrome extension files; **9** installation/registration/verification PowerShell scripts; source manifest and native-host template.
- CI passed source checks, .NET restore/build, Chrome JS syntax, PowerShell syntax, SHA-256 verification, isolated offline installation and strict uninstall (unknown-file and production-path rejection), clean ReadTools startup and owner-configuration fixture, FileTransfer smoke checks and Chrome native messaging authentication tests.
- Downloaded GitHub artifact was verified independently on HP: 33 manifest-recorded files passed SHA-256 checks; the GitHub ZIP contained 34 entries including the manifest.
- New native host exchanged a simulated read-only Chrome response with the existing old local CLI using a unique QA alias. Wrong local credentials were rejected; the authentication token was not forwarded to the browser.
- All released executables remain **NotSigned**. It is an unsigned QA package, **not a production-ready one-click installer**.

## Disposable GitHub-hosted Windows installation QA

[GitHub Actions run 48814790565](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565) completed successfully with a newly built Windows Server 2022 runner and an unpacked source-derived QA package. It checked nine PowerShell script syntaxes, all five PE versions, 15 JavaScript files, secure native-host messaging, file checksums and temporary installation/removal. ReadTools passed both an unconfigured version check and a real operation against a temporary owner-config fixture with a deliberately nonfunctional server URL; FileTransfer passed its self-test. The temporary uninstaller rejected an extra unknown file and a request to delete a production path. No Windows service or Chrome registry change was made.

The QA scripts only copy files into a new GUID-named Windows temporary folder. This is an installation **simulation** (not a real service enrollment, privilege-changing setup or full Chrome extension installation).

## Existing privately distributed Vercel installer (separate bytes)

The existing Remote 1 bootstrap `https://daiki-remote-mcp-installer.vercel.app/install.ps1` returned HTTP 200, parsed without PowerShell errors and passed its non-installing `-CompatibilityCheck -Quiet` preflight on HP; the existing service remained running. It uses different binary hashes from the new GitHub source-built artifact.

**Passing a Vercel preflight does not prove installation of the new GitHub release and does not establish SignPath or Microsoft Authenticode signatures.** Do not silently substitute the unsigned QA package for a production installation.

## Still not tested on a clean Windows owner device

A real fresh installation, secure device enrollment, live Chrome extension UI/tab and form operations using the rebuilt host, service update, uninstall, consent revocation and Windows 11 Smart App Control trust are pending. No security bypasses or production upgrades have been performed.

Future release process: approve complete public source, validate a production installer on authorized isolated devices, obtain SignPath Foundation acceptance, build and sign from trusted GitHub Actions, verify all signatures and hashes, and only then distribute identical signed bytes from GitHub/Vercel.
