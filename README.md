# Daiki Remote — owner-authorized Windows remote management (Remote 1 MCP)

> **Public open-source QA repository; not a trusted production installer.** A five-component Remote 1 source-built Windows QA release is published, including Chrome Bridge. **No Authenticode signature or SignPath Foundation approval exists.** A real Chrome extension/native-host consent, read-only query and revocation E2E test passed in a disposable GitHub-hosted Windows profile on December 14, 2026; production owner enrollment, backend integration, privacy/security audit, updates, and Windows 11 Smart App Control QA remain pending.

Daiki Remote provides owner-authorized remote management for Windows devices. The Rust workspace includes six crates: `daiki-contract`, `daiki-agent`, `daiki-readtools`, `daiki-screenhost`, `daiki-transfer`, and the legacy `daiki-installer` source. The installer crate requires archived private payloads and is excluded from public CI; it is **not** included in any public unsigned or signed release artifact. Capabilities in the source include service management, device commands, file operations/transfers, optional screen support and browser automation. These features can expose sensitive information and **must only be used on computers you own or are authorized to manage**.

## Signing application scope — Daiki Remote 1 (MCP) ONLY

The SignPath Foundation application and future signed distribution are scoped **only to Daiki Remote 1 (MCP)**. The complete target must retain Chrome Bridge integration, owner-authorized browser automation, service/agent commands, reading/file transfer and optional screen access with consent. The older `v0.1.0-qa.1` release was a partial Rust source snapshot and is **not equivalent to the installed Remote 1 components**. The newer [five-component .NET QA release](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3) includes source-built `DaikiChromeBridge.exe`, but is unsigned and has passed a real Chrome for Testing extension/native-host E2E on a disposable runner and Windows service lifecycle QA against a fake endpoint, but **has not passed real owner enrollment, production backend integration, service update and removal testing on an authorized production-like device**. See [current Remote 1 source/signing scope](docs/REMOTE1_SIGNING_SCOPE.md) and [installer QA](docs/INSTALLER_VERIFICATION.md).

## Current status

- **Latest complete five-binary source-built Remote 1 QA:** [v0.6.40-qa.3](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3). The new [remote1-dotnet](remote1-dotnet/) source directory builds DaikiRemoteAgent, DaikiReadTools, DaikiFileTransfer, DaikiScreenHost, and **DaikiChromeBridge**. It also contains 18 Chrome extension files, the native host template, installer source and local verification tools. [GitHub CI 48814790565](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565) passed five-component compilation, native messaging authentication, file hashes, fresh temporary offline install, ReadTools and FileTransfer smoke checks, and safe uninstall QA. This is **UNSIGNED QA**, not a tested one-click production installer.
- [Real Chrome for Testing E2E QA (December 14, 2026)](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907) passed explicit extension authorization, actual native messaging and read-only tab queries, revocation, and cleanup in an isolated temporary profile. This does not validate the deployed Vercel installer or backend. 
- **Only Daiki Remote 1 MCP is included in the SignPath application scope.** The separate Remote 2 edition is excluded.

- Source is staged from the maintainer-controlled Rust workspace and is **not** identical to previously distributed unsigned executables.
- Embedded bearer literals in two source files were replaced with required runtime configuration variables. The previous maintainer control endpoints and screen relay are replaced by **fail-closed, build-time configurable** placeholders. The sanitized Rust subset has passed independent Windows CI, but full production enrollment/integration testing has **not** been completed.
- Original Windows services and production code are not changed.
- [First public unsigned QA pre-release v0.1.0-qa.1](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1) is available with four Windows binaries and SHA-256 checksums. It has no production installer.
- The software is neither approved nor signed by SignPath Foundation; it is currently incompatible with Smart App Control on some Windows 11 installations.

## Documentation

- [Build from source](docs/BUILD.md)
- [Installation and enrollment](docs/INSTALL.md)
- [Uninstallation](docs/UNINSTALL.md)
- [Configuration requirements](docs/CONFIGURATION.md)
- [Privacy policy](PRIVACY.md)
- [Security reporting](SECURITY.md)
- [Responsible use](docs/RESPONSIBLE_USE.md)
- [Code signing policy](CODE_SIGNING_POLICY.md)
- [SignPath application draft](docs/SIGNPATH_APPLICATION_DRAFT.md)
- [SignPath readiness audit (December 14, 2026)](docs/SIGNPATH_READINESS_AUDIT_2026-12-14.md)
- [Exact SignPath application fields (December 14, 2026)](docs/SIGNPATH_FORM_FIELDS_2026-12-14.md)
- [Release checklist](docs/RELEASE_CHECKLIST.md)
- [Chrome Bridge security and QA](docs/CHROME_BRIDGE_SECURITY.md)
- [Current source-built Remote 1 QA release](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3)
- [Unsigned Windows QA download](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1)

## Code signing policy

See [Code signing policy](CODE_SIGNING_POLICY.md). The current public pre-release is **UNSIGNED**. Any future signed release must be built from reviewed GitHub Actions and manually approved. If the project is accepted by SignPath Foundation, it will acknowledge: **Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).**

## License

The maintainer-controlled source is publicly distributed under the MIT license. Individual third-party dependencies retain their licenses. Independent source-rights and privacy reviews are still recommended before claiming a production-ready release.

## Maintainer

GitHub: [@DaikiLevrone](https://github.com/DaikiLevrone). An unsigned public QA preview is now available; independent security review, a production-ready release and trusted code signing remain pending.
