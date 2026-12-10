# SignPath Foundation — Daiki Remote 1 (MCP) only

**Current status, December 10, 2026:** public source and an unsigned five-component Windows QA release are available. There is **no SignPath Foundation approval, certificate, trusted installer or signed binary**.

## Requested product scope

This project requests source-based signing for **Daiki Remote 1 (MCP)** only. The Personal/Remote 2 edition is excluded. The source-controlled Windows release consists of:

1. `DaikiRemoteAgent.exe` — owner-authorized Windows agent and service commands.
2. `DaikiReadTools.exe` — reading and document tools.
3. `DaikiFileTransfer.exe` — file transfer.
4. `DaikiScreenHost.exe` — screen support with separate consent.
5. `DaikiChromeBridge.exe` — authenticated local Chrome native messaging integration.

The associated JavaScript Chrome extension has 18 source files. The product also includes installation, native-host registration, update, removal, and verification scripts. All executable/script signing is subject to the Foundation's supported artifact configurations.

## Provenance and tests

Public code: [remote1-dotnet](../remote1-dotnet). Public QA release: [v0.6.40-qa.1](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.1), sourced from audited commit `79a8254e45d1b601398a6b48b3a0b0e8a1c52ec0`.

[Windows CI run 48609721183](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48609721183) successfully built all five Native AOT executables, parsed seven PowerShell installer/verification scripts, checked fifteen JavaScript scripts, validated package hashes, copied and removed the package in an isolated sandbox and passed native-host authentication/framing QA. On the maintainer HP, the new host also successfully answered an existing legacy Chrome CLI command in a separate QA pipe without replacing production binaries.

The source scanner reported zero high-risk credential matches. Build-time endpoint defaults are fail-closed. The Chrome host verifies the local restricted token, strips it before passing commands to the browser, and relies on Chrome native-messaging allowed origins and separate extension authorization.

## Required before a *production signed release*

- Independently validate source rights, NuGet dependencies, privacy/retention and security policies.
- Complete fresh-install, authenticated owner enrollment, live Chrome UI operations, screen-consent revocation, update and uninstall on disposable authorized Windows test computers.
- Verify maintainer MFA and protected GitHub source/release workflow.
- Obtain SignPath Foundation eligibility and project acceptance; configure SignPath policy for all approved release artifacts and approve each signing request manually.
- Validate final signed EXEs, scripts/packages and Windows 11 Smart App Control behavior without changing Windows security settings.
- Publish only hash-verified signed bytes from the approved workflow on GitHub Releases; make any Vercel installer mirror those exact bytes.

The manual signing workflow deliberately **fails closed** until a stable release includes `release/remote1-artifacts.json` with complete five-binary provenance and explicit clean-install/Chrome QA approvals. The QA tag cannot be signed via the production workflow.

**No current signed build is being claimed.**
