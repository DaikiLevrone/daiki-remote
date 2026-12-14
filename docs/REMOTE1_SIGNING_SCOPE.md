# SignPath Foundation — Daiki Remote 1 (MCP) only

**Current status, December 14, 2026:** public source and an unsigned five-component Windows QA release are available. There is **no SignPath Foundation approval, certificate, trusted installer or signed binary**.

## Requested product scope

This project requests source-based signing for **Daiki Remote 1 (MCP)** only. The Personal/Remote 2 edition is excluded. The source-controlled Windows release consists of:

1. `DaikiRemoteAgent.exe` — owner-authorized Windows agent and service commands.
2. `DaikiReadTools.exe` — reading and document tools.
3. `DaikiFileTransfer.exe` — file transfer.
4. `DaikiScreenHost.exe` — screen support with separate consent.
5. `DaikiChromeBridge.exe` — authenticated local Chrome native messaging integration.

The associated JavaScript Chrome extension has 18 source files. The product also includes installation, native-host registration, update, removal, and verification scripts. All executable/script signing is subject to the Foundation's supported artifact configurations.

## Provenance and tests

Public code: [remote1-dotnet](../remote1-dotnet). Public QA release: [v0.6.40-qa.3](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3), sourced from audited commit `3144757de420a4834a9c2a4a1bbb556afaab8b90`.

[Windows CI run 48814790565](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565) successfully built all five Native AOT executables, parsed seven PowerShell installer/verification scripts, checked fifteen JavaScript scripts, validated package hashes, copied and removed the package in an isolated sandbox and passed native-host authentication/framing QA. On the maintainer HP, the new host also successfully answered an existing legacy Chrome CLI command in a separate QA pipe without replacing production binaries.

The current source-built QA has also passed a fresh offline installation, command-line smoke checks and strict safe uninstall on a GitHub-hosted disposable Windows 2022 runner. This DOES NOT mean a full device-enrolled Windows service has been installed or tested.

The source scanner reported zero high-risk credential matches. Build-time endpoint defaults are fail-closed. The Chrome host verifies the local restricted token, strips it before passing commands to the browser, and relies on Chrome native-messaging allowed origins and separate extension authorization.

An additional [real Chrome extension/native-messaging E2E run 49324479907](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907) passed on December 14, 2026 in a disposable GitHub Windows Chrome for Testing profile. It verified initial no-consent state, explicit local authorization, host connectivity, native CLI health check and read-only tab listing, revocation and sandbox cleanup. A disposable Windows service lifecycle against a fake endpoint also passed. These tests do not establish production enrollment, complete form/dialog automation, external-service privacy compliance or Smart App Control.

## Required before a *production signed release*

- Independently validate source rights, NuGet dependencies, privacy/retention and security policies.
- Complete **production-like** fresh installer installation, authenticated owner enrollment against a reviewed endpoint, full Chrome tab/form/dialog authorization workflows (read-only isolated E2E is already proven), screen-consent revocation, updates and uninstall on disposable authorized Windows test computers.
- Verify maintainer MFA and protected GitHub source/release workflow.
- Obtain SignPath Foundation eligibility and project acceptance; configure SignPath policy for all approved release artifacts and approve each signing request manually.
- Validate final signed EXEs, scripts/packages and Windows 11 Smart App Control behavior without changing Windows security settings.
- Publish only hash-verified signed bytes from the approved workflow on GitHub Releases; make any Vercel installer mirror those exact bytes.

The manual signing workflow deliberately **fails closed** until a stable release includes `release/remote1-artifacts.json` with complete five-binary provenance and explicit clean-install/Chrome QA approvals. The QA tag cannot be signed via the production workflow.

**No current signed build is being claimed.**
