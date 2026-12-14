# SignPath Foundation — Daiki Remote 1 (MCP) application draft

**NOT SUBMITTED. SignPath acceptance is discretionary; do not claim an existing signature.**

Project: **Daiki Remote (MCP)**
Edition: **Remote 1 only; Remote 2 is explicitly excluded**
Maintainer account: **DaikiLevrone**
Source: **https://github.com/DaikiLevrone/daiki-remote**
Unsigned QA download: **https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3**
Public release tag source: **3144757de420a4834a9c2a4a1bbb556afaab8b90**
Build: **GitHub Actions, Windows 2022, .NET 10 Native AOT / locked NuGet dependencies**
Code license: **MIT** for the published maintainer-owned source, subject to third-party license review.
Multifactor authentication: **NOT YET INDEPENDENTLY VERIFIED**.

## Description — paste into application

Daiki Remote 1 (MCP) is an open-source Windows remote-administration system written in .NET and Rust for computers owned by or explicitly authorized for the operator. It provides an authenticated device agent, permitted command and service management, document/file operations, file transfer, optional consent-based screen access, and a Chrome native messaging bridge for owner-authorized browser automation. It is not designed for unauthorized access, system-security bypass, surveillance or exploitation.

The open-source Windows Remote 1 edition now includes buildable source for five executables: DaikiRemoteAgent, DaikiReadTools, DaikiFileTransfer, DaikiScreenHost and DaikiChromeBridge. It also includes 18 Chrome extension files, installer/update/verification scripts, privacy/security documentation, and SHA-256 file manifests.

An unsigned Windows QA pre-release is publicly downloadable and linked to GitHub-hosted CI run 48814790565, which passed all source builds and temporary offline installation/uninstallation tests. This source-based release has passed automated compilation, file integrity/sandbox copying and Chrome native-host protocol/authentication QA. It is **not yet a production-ready or signed installer**. Source-built QA binaries, a temporary offline installation, tool smoke checks and safe temporary-folder removal have passed automated checks. Additionally, successful CI on merged `main` (https://github.com/DaikiLevrone/daiki-remote/actions/runs/49325278598) and a December 14, 2026 GitHub Windows CI run (https://github.com/DaikiLevrone/daiki-remote/actions/runs/49324479907) passed an actual isolated Chrome extension popup/native-messaging roundtrip, explicit profile authorization, read-only tab query, revocation and cleanup, plus Windows service create/start/stop/delete against a fake endpoint. **Production backend enrollment, full Chrome automation and update/uninstall of an enrolled machine are still unverified.**

We request eligibility guidance and code-signing coverage **only for the complete authorized Remote 1 product**, including its approved Windows executable components and any supported installer/updater scripts. We intend to sign verifiable artifacts built from public source through approved GitHub Actions, with manual approval for every signing request, final Authenticode verification and without disabling operating system security controls.

The December 14, 2026 local integration QA also passed a real Chrome for Testing extension/native host roundtrip for form scanning, verified field entry, and modal operations using a disposable localhost fixture without sending any form ([run 49328995971](https://github.com/DaikiLevrone/daiki-remote/actions/runs/49328995971)). This does not establish operation on production sites or a signed production installer.

## Reputation — paste into application

Daiki Remote is a recently public independent open-source project maintained under the DaikiLevrone GitHub account. The repository contains publicly inspectable source, an MIT license, release documentation, security/privacy policies and a successful GitHub-hosted Windows build workflow. The v0.6.40-qa.3 unsigned release offers five Windows binaries with SHA-256 provenance and complete Chrome extension sources. We do not claim an established external user base, independent security certification, press coverage, adoption metrics, code-signing status or endorsements.

## Disclosures, incomplete requirements and next actions

- The existing Vercel bootstrap serves different, currently unsigned private deployment bytes. It is **not yet an approved mirror** of the GitHub source-built QA package.
- The public QA archive contains verifiable binaries and a tested temporary offline install/uninstall workflow, but does not provide a validated signed one-click production service installer.
- Confirm source/legal rights, privacy/backend retention, GitHub MFA and protection of release tags/approvals.
- Finish production-like owner enrollment, write-capable Chrome tab/form/dialog and screen consent, updater/uninstall QA. Basic isolated real Chrome UI/native-messaging QA passed on December 14 (link above); do not conflate it with production integration.
- Verify eligibility with SignPath Foundation. Its public terms require an already released *signable* artifact, privacy disclosures and verifiable reputation for executables; the current QA package is neither signed nor a final production installer.
- The applicant personally completes their legal contact details, required consent, and any CAPTCHA at https://signpath.org/apply.html.

**Full source/signing scope:** [Remote 1 signing scope](REMOTE1_SIGNING_SCOPE.md).
**Installer QA evidence:** [Installer verification](INSTALLER_VERIFICATION.md).
