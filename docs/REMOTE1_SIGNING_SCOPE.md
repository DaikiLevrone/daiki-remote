# Daiki Remote 1 (MCP) — SignPath signing scope

**Only Daiki Remote 1 (MCP) is in scope.** Daiki Remote 2 (Personal) is outside this SignPath project request. This does not affect any currently installed Windows service or existing private installation. No trusted code-signing certificate has been issued.

## Features that must remain functional

The public release must preserve the owner-authorized remote-administration workflow, including:

- Native agent and command/service management: `DaikiRemoteAgent.exe`.
- Reading and file/data operations: `DaikiReadTools.exe`.
- File transfers: `DaikiFileTransfer.exe`.
- Optional screen display with separate consent: `DaikiScreenHost.exe`.
- **Chrome Bridge and browser integration** (tabs, background automation, form detection/filling and browser dialogs where authorized): `DaikiChromeBridge.exe`.
- The Remote 1 PowerShell installer, owner/device enrollment, version verification, update, revocation and uninstall functions.
- Any other directly distributed helper DLL/EXE/script the supported Remote 1 release depends on.

**Chrome Bridge is a mandatory release acceptance item, not an optional afterthought.** A release is incomplete if browser integration stops working or its executable is omitted.

## What is public now versus what remains

The GitHub `v0.1.0-qa.1` pre-release contains four unsigned Rust executables: `daiki-agent.exe`, `daiki-readtools.exe`, `daiki-screenhost.exe`, and `daiki-transfer.exe`. These are **not** proven to be exact builds of the installed Remote 1 components. The current publicly released ZIP contains **no** `DaikiChromeBridge.exe` or working Remote 1 installer. Do not claim that signing this ZIP would sign or enable Chrome Bridge.

The existing maintainer-controlled Vercel Remote 1 installer was checked on HP: it served HTTP 200, had valid PowerShell syntax, and its non-installing `-CompatibilityCheck -Quiet` passed for the helper and native agent preflight. That is **not** a clean-install test, a Windows 11 Smart App Control test, or Authenticode signing. This private deployment cannot be treated as a publicly reproducible SignPath build without integrating the exact source, build scripts, provenance and dependencies.

## Mandatory gates before requesting full Remote 1 signing

1. Identify the exact owned source and version for each of the five production Remote 1 executable names, especially `DaikiChromeBridge.exe`, and all installation/update scripts.
2. Review all files for secrets, hardcoded private URLs, backend authorization, consent handling, third-party licensing and legal redistributability. Never publish device credentials, tokens or keys.
3. Rebuild the complete Remote 1 distribution from publicly auditable source in trusted GitHub Actions. Preserve Chrome integration and required remote features, with safe installation and owner authorization.
4. Run tests for Chrome tabs, form scanning/filling, browser dialogs, reading, transfer, screen consent, service control, enrollment, update and uninstall against authorized, isolated QA devices. Preserve existing production services.
5. Publish a versioned complete installer and all five release binaries with SHA-256 hashes tied to the source commit. GitHub Releases is the authoritative source; Vercel should only serve matching verified artifacts.
6. If SignPath Foundation accepts the project, configure an artifact policy covering **only the reviewed Remote 1 release files**. Require manual approval for each signing request, verify signed files with Authenticode and run Windows 11 Smart App Control QA without disabling protection.
7. Existing unsigned files do not become signed retroactively. Release a verified signed update/reinstall once eligible.

## Accurate application statement

> Daiki Remote 1 (MCP) is an open-source Windows remote-management project for computers owned by or explicitly authorized for the operator. Its intended signing scope includes the main Windows agent, reading tools, file transfer, optional consent-based screen access, Chrome Bridge/browser automation, and the installer and update components. The current public GitHub release is a partial unsigned QA snapshot and **does not yet include the complete Chrome Bridge and installer**. We plan to apply for trusted code signing only after integrating those components into a publicly verifiable GitHub Actions build, documenting security/privacy controls, and validating the full authorized installation workflow. No certificate or approval is claimed.

The Foundation decides eligibility and may require additional security, provenance, reputation or project evidence.
