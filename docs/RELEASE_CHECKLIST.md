# Release checklist — SignPath Foundation

- [x] Locate original Rust workspace and six crates.
- [x] Create separate source staging folder; do not modify production code.
- [x] Change only the *staging copy* to MIT in the Cargo workspace.
- [x] Write MIT LICENSE, README, privacy, security, build/install/uninstall and signing policy drafts.
- [x] Remove four candidate credential literals from the staged source (two test URLs, two bearer constants).
- [x] Run automated source credential scan: zero **high-risk pattern matches** after sanitization.
- [x] Remove the two maintainer-specific control endpoints and personal screen relay domain as hardcoded build defaults; replaced by build-time variables with invalid fail-closed defaults.
- [ ] Review remaining infrastructure suffix/test fixtures and 8 local path findings in the Rust source.
- [ ] Independently audit all data flows, source rights and third-party license notices.
- [ ] Run successful `cargo test --workspace --exclude daiki-installer --locked` and `cargo build --workspace --exclude daiki-installer --release --locked`.
- [ ] Replace the legacy installer which embeds private archive payloads with an independently auditable public installer before claiming a complete setup release.
- [ ] Configure `DAIKI_HUB_HOST` and `DAIKI_PERSONAL_WSS_ENDPOINT` for a real release and document the backend owner, retention and revocation controls.
- [ ] Complete runtime pairing/authentication/screen-consent QA after sanitization.
- [ ] Verify no source-only changes break the existing control-service protocol.
- [ ] Verify third-party license ownership and the maintainer's right to publish all code under MIT.
- [ ] Create a **public** GitHub repository, commit the audited full source and verify GitHub Actions.
- [ ] Set/verify 2FA for every maintainer and configure review/branch protection.
- [ ] Publish a functional, documented public release.
- [ ] Confirm SignPath Foundation eligibility for an authorized remote-management agent (terms exclude hacking/security-bypass tools).
- [ ] Submit an accurate SignPath Foundation application with repository and release URL.
- [ ] Upon approval, configure SignPath GitHub App, organization, project, artifact configuration, policy and API token.
- [ ] Configure manual approvers and review each release request.
- [ ] Validate signed EXE/MSI on Windows 11 with Smart App Control enabled.
- [ ] Rebuild and re-sign release manifests after executable signing; publish final QA evidence.

**No public repository, approval, signed binary, or release is being claimed yet.**
