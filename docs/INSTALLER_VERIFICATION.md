# Daiki Remote 1 (MCP) installer and QA evidence

**December 11, 2026 — no production installations or services changed by these tests.**

## December 14, 2026: disposable real-Chrome E2E QA (passed)

The same QA workflow also passed on the merged `main` branch: [run 49325278598](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49325278598).

- [Successful GitHub-hosted Windows CI run 49324479907](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907); Chrome and CI improvements were merged to `main` by [PR #4](https://github.com/DaikiLevrone/daiki-remote/pull/4).
- Uses **Chrome for Testing** and a fresh temporary profile; the ordinary user-installed branded Chrome is not touched. Temporary HKCU native-host registration uses a QA-only token and is removed after testing.
- Logs confirm `CHROME_UNPACKED_POPUP_INITIALIZED_PASS`, `CHROME_FRESH_PROFILE_REQUIRES_OWNER_AUTH_PASS`, `CHROME_OWNER_PROFILE_EXPLICITLY_AUTHORIZED_PASS`, `CHROME_NATIVE_MESSAGE_CONNECTED_PASS`, `CHROME_REAL_NATIVE_CLI_ROUNDTRIP_PASS`, `CHROME_REAL_READONLY_TAB_QUERY_PASS`, `CHROME_OWNER_REVOKES_PROFILE_ACCESS_PASS`, and `QA_CHROME_PROFILE_AND_REGISTRY_CLEANUP_PASS`.
- Windows service lifecycle with DPAPI, create/start/stop/delete passed on disposable CI against a deliberately fake endpoint; **live backend enrollment was not attempted**.
- The test proves the source-built QA host and unpacked extension can communicate in an isolated browser, **not** that all write-capable Chrome automations, production pairing, user-screen consent, the private Vercel installer, update pathways, or Windows 11 Smart App Control work.
- All artifacts remain **unsigned**. These tests are not SignPath approval.

### Additional local form and modal Chrome integration QA (December 14, 2026)

[Successful GitHub Actions run 49328995971](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49328995971) passed real Chrome for Testing E2E using a temporary HTTP fixture served solely on localhost. The source-built native host and extension passed `CHROME_LOCAL_FORM_SCAN_PASS`, `CHROME_LOCAL_FORM_FILL_VERIFIED_WITHOUT_SUBMIT_PASS`, `CHROME_LOCAL_DIALOG_SCOPED_SCAN_PASS` and `CHROME_LOCAL_DIALOG_FILL_AND_CLOSE_PASS`. All fields were fictional QA values; the form submission count remained zero. The tests were merged as [PR #6](https://github.com/DaikiLevrone/daiki-remote/pull/6). This **does not** validate real third-party forms, production enrollment, screen consent, full auto-update or a signed installer.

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

A production-like fresh installer installation, real backend device enrollment, Chrome write-capable form operations, screen consent revocation, service update/uninstall of an enrolled device and Windows 11 Smart App Control trust remain pending. Isolated Chrome UI authorization, read-only tab operation, revocation and service lifecycle with a fake endpoint **passed on December 14**. No security bypasses or production upgrades have been performed.

Future release process: approve complete public source, validate a production installer on authorized isolated devices, obtain SignPath Foundation acceptance, build and sign from trusted GitHub Actions, verify all signatures and hashes, and only then distribute identical signed bytes from GitHub/Vercel.
