# SignPath Foundation application — NOT SUBMITTED

**Project name:** Daiki Remote (MCP) — Remote 1 only  
**Maintainer:** DaikiLevrone  
**Repository:** https://github.com/DaikiLevrone/daiki-remote  
**Current download:** https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1 (**unsigned, partial QA snapshot; no Chrome Bridge or functional installer**)  
**License:** MIT for the public staged copy, subject to source-rights and third-party-license confirmation.  
**Build:** GitHub Actions / Windows / Rust stable MSVC (currently tests and builds four partial QA executables).  
**MFA:** Pending independent verification.  
**Application status:** Not submitted; SignPath eligibility and approval are not guaranteed.

## Project description (honest current scope)

Daiki Remote 1 (MCP) is a Windows remote-administration project intended for devices owned by, or explicitly authorized for, the operator. The supported product includes a native Windows agent, reading and file operations, file transfer, Chrome Bridge/browser integration, and optional screen access subject to separate owner consent. Its installation process uses authorized device enrollment and controlled updates. The goal of signing is to distribute verifiable, authorized Windows software without weakening Windows security controls.

We request review for **Daiki Remote 1 (MCP) only**, including its executable components, Chrome Bridge, installer and updater once these can be rebuilt from auditable public source. The current published GitHub source and unsigned QA release cover only four Rust executables; **they are not a complete current Remote 1 distribution and do not contain its Chrome Bridge executable or full installer**. No Windows Authenticode or SignPath signature is claimed.

The planned workflow uses audited public source, GitHub Actions, a traceable release manifest and manual signing approval. The existing private Vercel installer must not be treated as a trusted SignPath build; once a complete approved release exists, it may distribute matching verified signed artifacts.

## Reputation

The project has a newly public source repository and one downloadable unsigned QA pre-release. GitHub Actions Rust tests and compilation for that partial snapshot passed. It does not yet have an established public user base, independently verified download statistics, community endorsements or third-party security certification.

## Pre-submission requirements

1. Integrate publicly auditable sources for the five production Remote 1 executables, **including Chrome Bridge**.
2. Rebuild the installer and update system reproducibly; check all dependency licenses and remove secrets/private infrastructure identifiers.
3. Validate browser integration, enrollment, authorization, consent, transfers, screen functions, update and uninstall on isolated QA machines.
4. Verify maintainers' MFA and GitHub branch/release protections and complete the privacy/security review.
5. Publish a functioning, complete, verifiable unsigned test release and establish eligible project reputation.
6. Obtain the maintainer's legal surname, review SignPath eligibility for remote-control software, and complete any mandatory consents and CAPTCHA personally.

**Full accepted scope and release gates:** [Daiki Remote 1 signing scope](REMOTE1_SIGNING_SCOPE.md).  
**SignPath application:** https://signpath.org/apply.html
