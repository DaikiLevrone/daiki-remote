# Installer compatibility verification (read-only QA)

**Date:** December 10, 2026. **No production installation or reinstall was performed for this assessment.**

## GitHub pre-release — v0.1.0-qa.1

Public download: https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1

- Four Windows executables were produced successfully from GitHub-hosted Rust tests and a Windows release build.
- The released files have valid Windows PE headers and checksums.
- All four binaries have **Authenticode status: NotSigned**.
- There is **no installable EXE/MSI/MSIX** in this pre-release. It is a QA binary archive, not a deployment installer.
- Therefore, it must not be described to the Foundation as proof of a functional fresh-install experience.

## Existing private installation channels

Two existing installer endpoints hosted on Vercel were examined without changing the installed Windows services.

| Check | Remote 1 PowerShell bootstrap | Remote 2 PowerShell bootstrap |
|---|---|---|
| HTTP availability | 200 OK | 200 OK |
| PowerShell syntax errors | 0 | 0 |
| Script Authenticode | NotSigned | NotSigned |
| Supported read-only test option | `-CompatibilityCheck -Quiet` | `-CheckOnly`, `-VerifyAssets` |
| Observed result on maintainer HP | `-CompatibilityCheck -Quiet`: verified all distributed components, completed executable preflight for agent, transfer and screen host; emitted `DAIKI_COMPATIBILITY_CHECK_OK; no_installed_changes`. | `-CheckOnly`: compatible; `-VerifyAssets`: downloaded assets and release hashes verified; `installed=false`. |
| Full fresh-install, enrollment and uninstall test | **Not verified** | **Not verified** |

The current Remote 2 manifest uses its own RSA/SHA-256 integrity verification. This is **not** a Microsoft Authenticode signature and should not be described as one.

## Requirements for a production-ready, signed installer

- Fully auditable installer source and no opaque private EXE archives required to build the package.
- Publish complete binaries for Remote 1 and Remote 2; include the desktop GUI, file transfer, screen host, browser bridge and updater files intended for distribution.
- User-visible installation notice, explicit enrollment, separate screen-access permission and revocation.
- Fresh clean Windows machine QA: install, start service, enroll a disposable device, check authorization, update, uninstall and remove only owned resources. Preserve existing deployments.
- Build signed artifacts from the approved source tag in GitHub Actions and verify the exact signed bytes at GitHub Releases and the Vercel download URL.
- Windows 11 Smart App Control compatibility confirmed without modifying the security policy.
- Publish a production installer only after these gates pass.

**Current recommendation for SignPath:** use the GitHub repository as the **source URL** and the GitHub QA release page as the **current download URL**, with an explicit statement that it is an unsigned QA preview. Do not replace the official source/build-provenance link with the existing private Vercel installation endpoint.
