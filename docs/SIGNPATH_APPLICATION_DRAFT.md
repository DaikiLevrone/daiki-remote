# SignPath Foundation application — NOT SUBMITTED

Project: **Daiki Remote**
Maintainer: **DaikiLevrone** (GitHub)
Repository: **https://github.com/DaikiLevrone/daiki-remote** (public)
Download page: **https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1** (public unsigned QA pre-release; seven assets; four Windows executables)
License: **MIT** (staged source; rights and dependencies must be reviewed)
Build environment: **GitHub Actions / windows-latest / Cargo stable MSVC**
Signing artifact: ZIP of four Windows executable artifacts from GitHub Actions (agent, read tools, screen host, file transfer). The legacy private installer is excluded pending replacement. Must be linked to source commit and build workflow.
MFA: **TO BE VERIFIED** on every maintainer account.

## Unified scope requested

We seek a single **Daiki Remote** OSS signing project for the product family with its Remote 1 (MCP) and Remote 2 (Personal) editions, not a certificate limited to the current four QA binaries. The planned scope includes source-built service agents, shared helper executables, transfer/screen components, desktop GUI and audited installer/updater scripts. This is a request for approval of that scope, **not a claim that those files are presently public, reproducible, signed or eligible**.

See [complete planned scope](SIGNPATH_FULL_SUITE_SCOPE.md) and [current installer verification](INSTALLER_VERIFICATION.md). Existing private Vercel installer scripts should not be submitted as SignPath-built artifacts; they can serve approved, identical signed bytes **after** traceable packaging and independent download verification.

## Project description

Daiki Remote is a Windows remote device-management agent for computers whose owners explicitly authorize enrollment. It can perform authenticated remote administration, file transfer, process/service management, and optionally browser and screen interactions under separate user consent. The product is intended for self-hosted owner-managed IT administration, not scanning/exploiting vulnerabilities, evading defenses, or accessing other people's computers.

The public unsigned QA release provides the Rust source, an MIT license, [successful reproducible CI tests and Windows builds](https://github.com/DaikiLevrone/daiki-remote/actions/runs/48593806713), privacy disclosures, installation and uninstall documentation, and a security policy. The installation workflow is not yet production ready, the prior private installer is excluded, and the released executables are unsigned. Every proposed signing request will originate from a traceable, manually approved GitHub-hosted build. No passwords or signing credentials will be in the repository.

## Important eligibility disclosure

This is a remote-access management tool and therefore can execute commands. We explicitly ask SignPath to review whether such functionality is eligible under its 'No hacking tools' condition; no eligibility is assumed. The existing internal version is not being represented as an independently released OSS build.

## Final application prerequisites

1. [Completed] Publish the actual public repository, download page and source-based unsigned Windows QA binaries.
2. [Completed] Verify Windows compilation and tests in GitHub Actions; this does not replace runtime or security verification.
3. [Pending] Complete independent security/privacy review, including backend retention, consent, uninstall UX, third-party licenses and safe owner enrollment.
4. [Pending] Confirm every maintainer has GitHub MFA and complete code-signing roles and source control protections.
5. [Pending] Replace the private installer with an openly buildable one and test a functional public installation.
6. [Pending] Demonstrate independently verifiable project reputation; as a newly public executable project, this is currently limited.
7. [Pending] Obtain the maintainer's legal surname and personally complete the required consent and CAPTCHA on https://signpath.org/apply.html. Submit only accurate answers. Foundation approval is discretionary.
