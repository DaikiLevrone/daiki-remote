# SignPath Foundation application — NOT SUBMITTED

Project: **Daiki Remote**
Maintainer: **DaikiLevrone** (GitHub)
Repository: **PENDING** (public source repository to be created after security review)
Download page: **PENDING** (public release and artifacts)
License: **MIT** (staged source; rights and dependencies must be reviewed)
Build environment: **GitHub Actions / windows-latest / Cargo stable MSVC**
Signing artifact: ZIP of four Windows executable artifacts from GitHub Actions (agent, read tools, screen host, file transfer). The legacy private installer is excluded pending replacement. Must be linked to source commit and build workflow.
MFA: **TO BE VERIFIED** on every maintainer account.

## Project description

Daiki Remote is a Windows remote device-management agent for computers whose owners explicitly authorize enrollment. It can perform authenticated remote administration, file transfer, process/service management, and optionally browser and screen interactions under separate user consent. The product is intended for self-hosted owner-managed IT administration, not scanning/exploiting vulnerabilities, evading defenses, or accessing other people's computers.

The public release will provide reviewed open-source Rust code, an MIT license, reproducible CI builds, privacy disclosures, transparent installation and uninstall procedures, and a security policy. Every proposed signing request will originate from a traceable, manually approved GitHub-hosted build. No passwords or signing credentials will be in the repository.

## Important eligibility disclosure

This is a remote-access management tool and therefore can execute commands. We explicitly ask SignPath to review whether such functionality is eligible under its 'No hacking tools' condition; no eligibility is assumed. The existing internal version is not being represented as an independently released OSS build.

## Final application prerequisites

1. Replace both PENDING URLs with actual public repository and release links.
2. Confirm accurate privacy documentation (all control endpoints, data retention, consent).
3. Verify 2FA, complete code/security ownership review and CI.
4. Publish and verify a working public release built from the same source.
5. Submit at https://signpath.org/apply with exact, truthful information. Do not submit premature or placeholder claims.
