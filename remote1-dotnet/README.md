> **Source-buildable unsigned QA preview, not production-ready.** Five Windows Native AOT executable source projects, the Chrome JavaScript extension, and owner-authorized native messaging host are now included. The native host's authentication and framing were tested against the installed legacy CLI, but a full clean install, enrollment, Chrome UI integration, update, uninstall, Windows 11 Smart App Control, SignPath signing and third-party rights review still require validation. Production installation must remain unchanged.

# Daiki Remote MCP

[![License: MIT](https://img.shields.io/badge/license-MIT-black.svg)](LICENSE)

Daiki Remote MCP is an independently maintained Windows remote-management
application that connects owner-authorized devices to an MCP-compatible assistant.
It provides local file and document operations, process diagnostics, permitted
commands, opt-in screen viewing, and file-transfer functionality.

**Official homepage and downloads:** https://daiki-remote-mcp-installer.vercel.app/

**Current distribution status:** The downloadable Windows application is
**unsigned**. A SignPath Foundation code-signing application is being prepared;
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
