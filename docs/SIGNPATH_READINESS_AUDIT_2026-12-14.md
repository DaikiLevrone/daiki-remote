# SignPath Foundation readiness audit — Daiki Remote 1 only

**Checked:** 2026-12-14. **Application not submitted.** This is evidence tracking, not certification. Remote 2 is excluded.

## Verified now

Additional read/write Chrome form and modal QA passed in a disposable localhost browser fixture: [run 49328995971](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49328995971) and merged [PR #6](https://github.com/DaikiLevrone/daiki-remote/pull/6). This is limited to `form_scan`, verified `fill_batch`, scoped dialog/click and zero submission, **not** a test of actual third-party forms or production backend operations.

The complete Remote 1 .NET/Chrome workflow passed after merger to `main`: [run 49325278598](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49325278598).

| Requirement | Evidence | Verdict |
| --- | --- | --- |
| Public OSS source and MIT license | [Repository](https://github.com/DaikiLevrone/daiki-remote) and [LICENSE](../LICENSE) | Present; third-party/source-rights audit still required |
| Source-built 5-component QA binary archive | [v0.6.40-qa.3](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3) and [Windows build run 48814790565](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48814790565) | Passed for **unsigned QA**, not production |
| Real Chrome extension popup + native host integration | [GitHub run 49324479907](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907), merged via [PR #4](https://github.com/DaikiLevrone/daiki-remote/pull/4) | **PASS** on isolated Chrome for Testing: local authorization, read-only health/tabs, revocation, cleanup |
| Windows service lifecycle with DPAPI | Same GitHub run 49324479907 | **PASS** on disposable runner using fake backend; no real enrollment |
| SHA-256 package checks and safe sandbox install/uninstall | [QA verification](INSTALLER_VERIFICATION.md) | PASS on source-built package, not full live installation |
| Source-to-release signing policy | [CODE_SIGNING_POLICY.md](../CODE_SIGNING_POLICY.md) | Draft policy in place, unsigned |

## Real remaining blockers for a *production signed distribution*

1. **The Vercel production installer is not identical to the GitHub QA binaries.** The public `remote1-dotnet/installer/install.ps1` uses exactly four hardcoded Windows binaries, lacks `DaikiChromeBridge.exe` in its manifest, and downloads privately deployed Vercel bytes. `auto-update.ps1` likewise lists four executable names. **Do not replace existing production devices with QA binaries.** Build and test a separately reviewed five-component package with the complete installer/updater first.
2. **The native-host registration script refuses unsigned binaries.** `register-chrome-native-host.ps1` deliberately requires `Get-AuthenticodeSignature` status `Valid` and explicit local-owner authorization. Keep the protection, do not bypass it merely to demonstrate an installer.
3. **Full functional/consent QA not completed:** production owner enrollment against a real documented endpoint; Chrome form/dialog operations under an authorized user; screen consent/revocation; update and uninstall on a clean authorized device; Windows 11 Smart App Control.
4. **Privacy/security review incomplete:** [privacy draft](../PRIVACY.md) explicitly states private backend data flows and retention remain unverified. Document each endpoint, data flow, retention, deletion/revocation, third-party policy, and installation-time opt-outs before an accurate compliance claim.
5. **Project governance/legal review incomplete:** verify maintainer GitHub MFA, release approval roles and source rights/licensing (including third-party notices) in the owner's account. Never state these checks passed without proof.
6. **SignPath eligibility is discretionary.** [Foundation terms](https://signpath.org/terms) require released signable artifacts, open source, privacy, MFA, auditable source builds and verifiable reputation for executable applications. Currently this repository has no independent adoption or security review established; do not invent reputation.
7. **Actual SignPath application:** draft is in [SIGNPATH_APPLICATION_DRAFT.md](SIGNPATH_APPLICATION_DRAFT.md); the owner must provide factual applicant/contact details, accept terms and complete any required human verification. **No approval or submission exists.**

## Safeguards

- Only **Daiki Remote 1 (MCP)** is within the signing request. Remote 2 is excluded.
- No production browser profiles, services or enrolled remote computers were modified during CI.
- Never represent an unsigned QA artifact as trusted or Smart App Control compatible; never disable Windows security to make tests pass.
- Owner's review and SignPath Foundation's approval are separate requirements; neither can be replaced by automated QA.

**Readiness:** sufficient public material for an accurate *preliminary eligibility inquiry*, but **not** sufficient to claim a completed signed release or a final production-ready installer.
