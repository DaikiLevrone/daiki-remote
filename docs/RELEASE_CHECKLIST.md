# Release checklist — SignPath Foundation (Daiki Remote 1 MCP ONLY)

The signing target is **Daiki Remote 1 (MCP)** with Chrome Bridge, not any other edition. The historic Rust-only QA preview is not the full Remote 1 product. The current Remote 1 .NET QA archive contains all five source-buildable executable projects, while production installer/enrollment readiness remains unverified. See [the authoritative scope](REMOTE1_SIGNING_SCOPE.md).

- [x] Publish source-buildable projects for the five Remote 1 Windows binaries including **DaikiChromeBridge.exe**. Exact source equivalence to previously deployed binaries remains unproven; the QA source build is a separate reviewed release.
- [x] Build and verify all five Remote 1 QA Windows binaries in [GitHub Actions run 48814790565](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565), including native messaging auth and package hash/sandbox QA.
- [x] Pass isolated real Chrome extension popup authorization, native messaging, read-only `health_check`/`tabs`, revocation, and cleanup in Chrome for Testing on a disposable GitHub Windows runner ([run 49324479907](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907)).
- [x] Test actual `form_scan`, verified `fill_batch`, local modal scope and fill/click with no final form submission in isolated Chrome for Testing ([run 49328995971](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49328995971), [merged PR #6](https://github.com/DaikiLevrone/daiki-remote/pull/6)). These exercise only a temporary localhost fixture.
- [ ] Validate the complete owner-authorized Chrome tab/background/form/dialog feature set on real supported websites, screen consent and production backend integration on an authorized clean test device. The local fixture QA does not establish full production compatibility.
- [x] Exercise Windows service create/start/stop/delete and machine DPAPI provisioning against a fake endpoint on disposable CI ([run 49324479907](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907)); real enrollment and production upgrades remain untested.
- [x] Add and test a **temporary offline QA installation and strict uninstall**, including smoke tests on a disposable GitHub-hosted Windows machine. No production service or Chrome registry changes.
- [ ] Rebuild and test the Remote 1 installer, updater and enrollment without altering existing deployed devices.
- [x] Publish the complete **unsigned, source-built five-component QA archive** with extension and SHA-256 checksums: [v0.6.40-qa.3](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3).
- [ ] Publish a production-ready **signed** installer with identical GitHub and Vercel distributed bytes after SignPath acceptance and clean installation/consent QA.


- [x] Locate original Rust workspace and six crates.
- [x] Create separate source staging folder; do not modify production code.
- [x] Change only the *staging copy* to MIT in the Cargo workspace.
- [x] Write MIT LICENSE, README, privacy, security, build/install/uninstall and signing policy drafts.
- [x] Remove four candidate credential literals from the staged source (two test URLs, two bearer constants).
- [x] Run automated source credential scan: zero **high-risk pattern matches** after sanitization.
- [x] Remove the two maintainer-specific control endpoints and personal screen relay domain as hardcoded build defaults; replaced by build-time variables with invalid fail-closed defaults.
- [ ] Review remaining infrastructure suffix/test fixtures and 8 local path findings in the Rust source.
- [ ] Independently audit all data flows, source rights and third-party license notices.
- [x] Run successful `cargo test --workspace --exclude daiki-installer --locked` and `cargo build --workspace --exclude daiki-installer --release --locked` ([GitHub Actions 48593806713](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48593806713)).
- [ ] Replace the legacy installer which embeds private archive payloads with an independently auditable public installer before claiming a complete setup release.
- [ ] Configure `DAIKI_HUB_HOST` and `DAIKI_PERSONAL_WSS_ENDPOINT` for a real release and document the backend owner, retention and revocation controls.
- [ ] Complete runtime pairing/authentication/screen-consent QA after sanitization.
- [ ] Verify no source-only changes break the existing control-service protocol.
- [ ] Verify third-party license ownership and the maintainer's right to publish all code under MIT.
- [x] Create a **public** GitHub repository, commit the audited source and verify GitHub Actions.
- [ ] Set/verify 2FA for every maintainer and configure review/branch protection.
- [x] Publish a documented **unsigned QA preview** with four Windows binaries and SHA-256 checksums: [v0.1.0-qa.1](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1).
- [ ] Publish a functional production-ready release with a consent-tested installer; the QA preview does not satisfy this.
- [ ] Confirm SignPath Foundation eligibility for an authorized remote-management agent (terms exclude hacking/security-bypass tools).
- [ ] Submit an accurate SignPath Foundation application with repository and release URL.
- [ ] Upon approval, configure SignPath GitHub App, organization, project, artifact configuration, policy and API token.
- [ ] Configure manual approvers and review each release request.
- [ ] Validate signed EXE/MSI on Windows 11 with Smart App Control enabled.
- [ ] Rebuild and re-sign release manifests after executable signing; publish final QA evidence.

**The public repository and an unsigned five-executable QA pre-release with temporary offline installer tests exist. No SignPath approval, signed binary or production-ready release is claimed.**
