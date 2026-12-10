# Daiki Remote — owner-authorized Windows remote management (Remote 1 MCP)

> **Pre-release source snapshot.** This repository is being prepared for a public open-source release and independent security review. **No public Authenticode signature or SignPath Foundation approval exists.** Do not use these binaries on production machines until the privacy and integration review, build tests, and authorized enrollment flow have passed.

Daiki Remote provides owner-authorized remote management for Windows devices. The Rust workspace includes six crates: `daiki-contract`, `daiki-agent`, `daiki-readtools`, `daiki-screenhost`, `daiki-transfer`, and the legacy `daiki-installer` source. The installer crate requires archived private payloads and is excluded from public CI; it is **not** included in any public unsigned or signed release artifact. Capabilities in the source include service management, device commands, file operations/transfers, optional screen support and browser automation. These features can expose sensitive information and **must only be used on computers you own or are authorized to manage**.

## Signing application scope — Daiki Remote 1 (MCP) ONLY

The SignPath Foundation application and future signed distribution are scoped **only to Daiki Remote 1 (MCP)**. The complete target must retain Chrome Bridge integration, owner-authorized browser automation, service/agent commands, reading/file transfer and optional screen access with consent. The current GitHub QA executables were built from a partial Rust workspace and are **not verified substitutes** for the installed Remote 1 agent, helpers or `DaikiChromeBridge.exe`. There is no complete public installer yet. See [current Remote 1 source/signing scope](docs/REMOTE1_SIGNING_SCOPE.md) and [installer QA](docs/INSTALLER_VERIFICATION.md).

## Current status

- **Latest complete five-binary source-built Remote 1 QA:** [v0.6.40-qa.1](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.1). The new [remote1-dotnet](remote1-dotnet/) source directory builds DaikiRemoteAgent, DaikiReadTools, DaikiFileTransfer, DaikiScreenHost, and **DaikiChromeBridge**. It also contains 18 Chrome extension files, the native host template, installer source and local verification tools. [GitHub CI 48609721183](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48609721183) passed five-component compilation, native messaging authentication, file hashes and sandbox-copy QA. This is **UNSIGNED QA**, not a tested one-click production installer.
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
- [Release checklist](docs/RELEASE_CHECKLIST.md)
- [Chrome Bridge security and QA](docs/CHROME_BRIDGE_SECURITY.md)
- [Current source-built Remote 1 QA release](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.1)
- [Unsigned Windows QA download](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1)

## Code signing policy

See [Code signing policy](CODE_SIGNING_POLICY.md). The current public pre-release is **UNSIGNED**. Any future signed release must be built from reviewed GitHub Actions and manually approved. If the project is accepted by SignPath Foundation, it will acknowledge: **Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).**

## License

The maintainer-controlled source is publicly distributed under the MIT license. Individual third-party dependencies retain their licenses. Independent source-rights and privacy reviews are still recommended before claiming a production-ready release.

## Maintainer

GitHub: [@DaikiLevrone](https://github.com/DaikiLevrone). An unsigned public QA preview is now available; independent security review, a production-ready release and trusted code signing remain pending.
