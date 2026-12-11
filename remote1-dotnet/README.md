> **Source-buildable unsigned QA preview, not production-ready.** Five Windows Native AOT executable source projects, the Chrome JavaScript extension, and owner-authorized native messaging host are now included. The native host's authentication and framing were tested against the installed legacy CLI, but a full clean install, enrollment, Chrome UI integration, update, uninstall, Windows 11 Smart App Control, SignPath signing and third-party rights review still require validation. Production installation must remain unchanged.

# Daiki Remote MCP

[![License: MIT](https://img.shields.io/badge/license-MIT-black.svg)](LICENSE)

Daiki Remote MCP is an independently maintained Windows remote-management
application that connects owner-authorized devices to an MCP-compatible assistant.
It provides local file and document operations, process diagnostics, permitted
commands, opt-in screen viewing, and file-transfer functionality.

**Latest source-built QA release (GitHub):** https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3

**Legacy hosted Vercel installer:** https://daiki-remote-mcp-installer.vercel.app/ — uses different private deployment bytes and is **not** a trusted mirror of this source-built preview.

**Current distribution status:** The downloadable Windows application is
**unsigned**. A SignPath Foundation code-signing application is drafted but has **not** been submitted;
approval is **not** yet granted. A SHA-256 digest proves downloaded-file integrity,
but does not confer Windows Smart App Control trust.

## Source code layout

- `agent/`: Windows service and authorized MCP operation handler.
- `readtools/`: document and file tools (including PDF, DOCX, XLSX/XLS).
- `transfer/`: file-transfer module.
- `screenhost/`: consent-dependent, visible screen host.
- `installer/`: published Windows installer, updater and bootstrap scripts.
- `tools/`: clean source checks and source-derived release builds.
- `.github/workflows/`: GitHub-hosted Windows CI workflow.

The private infrastructure configuration, device enrollment secrets, customer
data and deploy credentials are intentionally excluded. Do not submit these via
issues or pull requests.

## Build from public source

Requirements: Windows x64, .NET 10 SDK and the native C++ build tools required
by .NET Native AOT. Run in PowerShell:

```powershell
pwsh -File tools/check-public-source.ps1
pwsh -File tools/build-release.ps1
```

The source build emits five EXEs, 18 Chrome extension files, a SHA-256 manifest and an unsigned QA archive under
`.artifacts/`. GitHub Actions runs the same commands on a Windows-hosted runner.
No token or signing credential is required for the unsigned build.

## Isolated offline install and removal QA

The source-built unsigned archive includes `install-offline-qa.ps1` and `uninstall-offline-qa.ps1`. They install only into a newly generated `daiki-remote1-qa-<GUID>` folder directly under the Windows temporary directory; they do **not** install or start services, register Chrome, enroll a device, alter permissions, disable Windows security, or change existing installations.

For an owner-authorized QA test on Windows, unpack the GitHub QA ZIP and run:

```powershell
$folder = Join-Path ([IO.Path]::GetTempPath()) ("daiki-remote1-qa-" + [guid]::NewGuid().ToString("N"))
./install-offline-qa.ps1 -PackageRoot . -SandboxRoot $folder
./uninstall-offline-qa.ps1 -SandboxRoot $folder
```

To check without writing any files, pass `-CheckOnly` to either command. The removal script refuses paths outside the temporary QA directory and refuses deletion when it finds unexpected files. GitHub Actions tests the complete copy, binary smoke checks, Chrome-registration dry run, deletion and service/registry non-mutation. **This is not a one-click production installer or a Windows 11 Smart App Control approval.**

## Authorization and safety

Use only with computers that you own or have explicit authorization to manage.
The agent restricts operations to configured roots and allowed commands.
Screen sharing is optional and requires installer consent, with a visible stop
indicator. Windows Smart App Control and Defender are not disabled by the
installer or update process.

## Removal

See [UNINSTALL.md](UNINSTALL.md) for administrator-controlled removal. An
uninstaller script is provided that preserves unrelated user files.

## Third-party packages

This project uses NuGet packages listed in the individual `.csproj` files.
They retain their own copyrights and licenses. Check those package licenses
and notices before redistribution. No proprietary package binaries are
committed to this repository.

## Project governance and policies

- [MIT license](LICENSE)
- [Third-party license notices](THIRD_PARTY_NOTICES.md)
- [Privacy Policy](https://daiki-remote-mcp-installer.vercel.app/privacy.html)
- [Code signing policy](CODE_SIGNING_POLICY.md)
- [Security reporting](SECURITY.md)
- [Contribution guidelines](CONTRIBUTING.md)
- [Reputation evidence](REPUTATION.md)

The associated managed relay service is operated separately. Its private
credentials, user-specific configuration and production state are not part
of this Windows client source tree. Source availability here is not a claim
that every hosted service is independently audited.

Copyright (c) 2026 Daiki Remote contributors.
