# Daiki Remote — unified signing scope (Remote 1 + Remote 2)

**Status: planning and QA only; no SignPath Foundation approval, no certificate, no signed release.**

## Request scope

We request eligibility review for **one maintained product family: Daiki Remote**, comprising its owner-authorized Windows remote-management agent and the two maintained deployment editions, **Daiki Remote 1 (MCP)** and **Daiki Remote 2 (Personal)**. We are **not** asking the Foundation to endorse or sign arbitrary binaries hosted elsewhere or private binaries with unverifiable build provenance.

SignPath documentation supports one project containing related artifacts, multiple signing configurations and a ZIP with multiple signed PE files. Approval is discretionary and code-signing must use verifiable builds from publicly reviewable source and trusted CI.

## Components that a complete, future release needs to cover

| Edition | Windows executables observed in maintainer installation | Status in current open-source build |
|---|---|---|
| Remote 1 — MCP | `DaikiRemoteAgent.exe`, `DaikiReadTools.exe`, `DaikiFileTransfer.exe`, `DaikiScreenHost.exe`, `DaikiChromeBridge.exe` | **Not covered** by current GitHub pre-release; source/provenance and reproducible packaging for this edition must be integrated first. |
| Remote 2 — Personal | `daiki-personal.exe`, `daiki-desktop-control.exe` | **Not covered** by current GitHub pre-release under those names; provenance, GUI source and runtime/consent QA are pending. |
| Remote 2 — legacy prior setup | `daiki-personal-pre-setup.exe` | Historical component; sign only if actually redistributed as part of the supported product, with auditable source and a justified need. |
| Shared code | `daiki-agent.exe`, `daiki-readtools.exe`, `daiki-screenhost.exe`, `daiki-transfer.exe` | **Built successfully in GitHub Actions** and publicly downloadable as unsigned QA artifacts. Not a proof that the currently installed Remote 1/2 executables came from this public build. |
| Installation and updating | A future audited Windows installer, current deployment PowerShell bootstrap, updater, verifier and any distributed DLLs | **Not covered.** Must be built/published from the same reviewed source or an explicitly disclosed, reviewable related repository with a trusted build, and signed when signing is supported. |

## One signing process across the product family

1. Keep source and build scripts for all currently distributed components in publicly reviewable, maintainer-controlled repositories. Establish exact source-to-binary provenance and rights to all code.
2. Replace private prebuilt archive dependencies with fully auditable build inputs and a reproducible installer. Build both editions in a GitHub-hosted Windows CI workflow with a documented release manifest.
3. Include the required Windows `.exe`, `.dll`, installer package and supporting PowerShell scripts in one or more SignPath artifact configurations tied to the same approved **Daiki Remote** project, while preserving the signing limits set by the Foundation.
4. Use SignPath Authenticode signing for each supported PE and script in each signed release. Sign nested installers (e.g. MSI) appropriately and compute SHA-256 checksums **after** signing.
5. Enforce consistent product-name/version metadata, security and privacy reviews, MFA, protected branches and manual approval of **each** signing request.
6. Publish signed artifacts on GitHub Releases and, if needed, distribute **those identical verified release bytes** through an installer website (including Vercel). Vercel distribution by itself never constitutes a SignPath-trusted build or a valid Authenticode signature.
7. Verify the final downloaded binaries' Authenticode signer and hashes from **both** GitHub and any public installer mirror. Perform a fresh-install, owner-enrollment, update, uninstall and revocation smoke test on a disposable Windows QA machine, and test Smart App Control without disabling it.
8. Do not retroactively claim that previously installed unsigned versions are signed. Users need to receive an approved, signed update or reinstall to obtain a signed binary.

## Current facts as of December 10, 2026

- The public GitHub QA pre-release `v0.1.0-qa.1` contains **four unsigned Rust executables**, SHA-256 checksums and a ZIP. **It is not a functional one-click installer**.
- The existing maintainer machines have separate Remote 1 and Remote 2 services. Their installed main executable files are not Authenticode-signed.
- Existing Vercel installation scripts return HTTP 200 and parse as valid PowerShell. Remote 1's `-CompatibilityCheck -Quiet` passed agent/helper executable preflight on the maintainer HP without installation changes. Remote 2's `-CheckOnly` reported compatibility and its `-VerifyAssets` verified downloaded assets on the maintainer HP. These checks **do not demonstrate a successful fresh installation on Windows 11** or prove public SignPath/Authenticode signing.
- Remote 2 still needs explicit owner enrollment; an unsigned native program may be blocked by Windows 11 Smart App Control.
- One-time Foundation approval, if granted, is **not** a blanket right to sign all historical, private or newly added files without provenance checks and per-release manual approval.

## Application statement (for accurate eligibility review)

> We seek one SignPath Foundation OSS signing project for our related Daiki Remote 1 (MCP) and Daiki Remote 2 (Personal) editions, including the agent, helper tools, file-transfer and screen components, user-facing desktop executable, installers, updaters and verification scripts. The current public GitHub release is an **unsigned QA preview of four shared Rust binaries**, not yet the complete product. We will sign **only** artifacts that the Foundation has approved, built through trusted CI from maintainer-controlled, publicly auditable source, with required privacy/consent controls and manual approval for each release. We request review of the eligibility of owner-authorized remote-administration features under the Foundation's rules.

**SignPath documentation:** https://docs.signpath.io/projects and https://docs.signpath.io/artifact-configuration/examples

**SignPath Foundation conditions:** https://signpath.org/terms.html
