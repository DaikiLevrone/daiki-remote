# Code signing policy

**Status: unsigned five-component Remote 1 QA release available; SignPath Foundation has not accepted this project.** The [current public QA release v0.6.40-qa.3](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3) contains five source-built executables including Chrome Bridge, and is **not signed or production-ready**. This policy is a proposal, not a claim of active signing.

The prescribed acknowledgment **after approval** is: “Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).”

## Roles

- Source maintainer and committer: [@DaikiLevrone](https://github.com/DaikiLevrone).
- Code reviewer: [@DaikiLevrone](https://github.com/DaikiLevrone) for outside contributions; before release add an independent reviewer for critical changes.
- Signing approver: [@DaikiLevrone](https://github.com/DaikiLevrone), subject to approval and role setup in SignPath.
- Contributors and approvers must use GitHub and SignPath multifactor authentication. Account-level MFA status has not been independently verified.

## Daiki Remote 1 (MCP) signing scope only

This application is intended to cover **only Daiki Remote 1 (MCP)** and its source-built Windows components: agent, ReadTools, file transfer, screen host, **Chrome Bridge**, authorized installer, updater and essential supporting files. No other edition is included in the signing request. **Chrome Bridge functionality is mandatory** and must pass integration QA before an installer is published. The current five-binary QA release is public, source-built and **unsigned**; it is **not** a validated production Remote 1 installer. The SignPath workflow blocks signing until a reviewed stable release includes `release/remote1-artifacts.json` and explicit Chrome UI/clean-install QA approvals. See [the current Remote 1 signing scope and release gates](docs/REMOTE1_SIGNING_SCOPE.md) and [installer verification](docs/INSTALLER_VERIFICATION.md). A Vercel installation script alone does not establish publicly auditable source provenance or Authenticode signing.

## Source-to-release integrity

1. Require an authorized maintainer review of every change, especially workflow, signing, and security controls.
2. Run GitHub-hosted Windows builds and automated security tests from versioned, protected source.
3. Upload the unsigned build as a GitHub Actions artifact, never arbitrary local binaries.
4. If SignPath approves the project, install the GitHub SignPath App, configure trusted build, artifact ZIP configuration, source policies, organization and signing policies. Keep API tokens exclusively in GitHub Actions secrets.
5. Submit a GitHub Actions artifact using `signpath/github-action-submit-signing-request@v3`. An authorized approver manually approves every request.
6. Verify the final Authenticode signature and signed artifact provenance. Recompute SHA-256 in release manifests **after** executable signing and sign those manifests separately. Publish only verified packages.

See [PRIVACY.md](PRIVACY.md). The software's remote operations and third-party endpoint behavior require a security/privacy audit before submission. A public unsigned QA pre-release exists; no SignPath-signed or production-ready release has been issued.
