# Daiki Remote 1 (MCP) — installer verification (non-mutating)

**Observed on HP-SERVIDOR-WOL December 10, 2026.** No new installation, service upgrade or reinstall was performed.

## Public GitHub QA release

https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1

- GitHub Actions built and tested four **unsigned Rust QA executables**.
- The ZIP includes no production Remote 1 installer and no `DaikiChromeBridge.exe`.
- These files are **not** established as exact rebuilds of the five installed Remote 1 executables.
- They should not be described as a complete working installer, an approved SignPath artifact or proof of Chrome integration.

## Existing Remote 1 installer distributed through Vercel

Public bootstrap script: https://daiki-remote-mcp-installer.vercel.app/install.ps1

| Check | Observed result |
|---|---|
| HTTP response | 200 |
| PowerShell parse errors | 0 |
| Bootstrap Authenticode signature | NotSigned |
| Read-only compatibility test | `-CompatibilityCheck -Quiet` passed |
| Native executable preflight | Agent, transfer and screen host passed; helper preflight also completed |
| Installation changes | Script reported `DAIKI_COMPATIBILITY_CHECK_OK; no_installed_changes` |
| Existing Remote 1 Windows service | Still running after read-only QA |
| Fresh installation and owner pairing on a clean machine | **Not tested** |
| Chrome Bridge functional end-to-end QA on a fresh install | **Not tested** |
| Windows 11 Smart App Control with a complete signed release | **Not tested** |

The maintainer-controlled existing Vercel installer is a separate distribution channel and does **not** establish a public source-to-binary correspondence for SignPath.

## Next checks

Publish complete Remote 1 source, including Chrome Bridge, build every actual production artifact through reviewed GitHub Actions, then verify fresh install, authorized Chrome tabs/forms/dialogs, safe file operations, consent, update, revocation, uninstall and Windows security compatibility.

See [Remote 1 scope](REMOTE1_SIGNING_SCOPE.md). **Do not sign or present a partial QA ZIP as the complete product.**
