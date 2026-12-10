# SignPath Foundation application — NOT SUBMITTED

Project: **Daiki Remote**
Maintainer: **DaikiLevrone** (GitHub)
Repository: **https://github.com/DaikiLevrone/daiki-remote** (public)
Download page: **https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1** (public unsigned QA pre-release; seven assets; four Windows executables)
License: **MIT** (staged source; rights and dependencies must be reviewed)
Build environment: **GitHub Actions / windows-latest / Cargo stable MSVC**
Signing artifact: ZIP of four Windows executable artifacts from GitHub Actions (agent, read tools, screen host, file transfer). The legacy private installer is excluded pending replacement. Must be linked to source commit and build workflow.
MFA: **TO BE VERIFIED** on every maintainer account.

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
