# Code signing policy

**Status: unsigned public QA pre-release available; SignPath Foundation has not accepted this project.** The [first public QA pre-release](https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.1.0-qa.1) is unsigned. This policy is a proposal, not a claim of active signing.

The prescribed acknowledgment **after approval** is: “Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).”

## Roles

- Source maintainer and committer: [@DaikiLevrone](https://github.com/DaikiLevrone).
- Code reviewer: [@DaikiLevrone](https://github.com/DaikiLevrone) for outside contributions; before release add an independent reviewer for critical changes.
- Signing approver: [@DaikiLevrone](https://github.com/DaikiLevrone), subject to approval and role setup in SignPath.
- Contributors and approvers must use GitHub and SignPath multifactor authentication. Account-level MFA status has not been independently verified.

## Unified product-family signing scope

This application is intended to cover both maintained **Daiki Remote 1 (MCP)** and **Daiki Remote 2 (Personal)**, including their agent, helpers, desktop GUI, and supported installer/updater components **only after each component is built from publicly reviewable maintainer-controlled source with verified provenance**. The present four-binary QA release is incomplete and unsigned. See [the complete signing scope and acceptance gates](docs/SIGNPATH_FULL_SUITE_SCOPE.md) and [the installer verification results](docs/INSTALLER_VERIFICATION.md). Vercel installers are distribution endpoints, not automatically SignPath-trusted sources or signed release artifacts.

## Source-to-release integrity

1. Require an authorized maintainer review of every change, especially workflow, signing, and security controls.
2. Run GitHub-hosted Windows builds and automated security tests from versioned, protected source.
3. Upload the unsigned build as a GitHub Actions artifact, never arbitrary local binaries.
4. If SignPath approves the project, install the GitHub SignPath App, configure trusted build, artifact ZIP configuration, source policies, organization and signing policies. Keep API tokens exclusively in GitHub Actions secrets.
5. Submit a GitHub Actions artifact using `signpath/github-action-submit-signing-request@v3`. An authorized approver manually approves every request.
6. Verify the final Authenticode signature and signed artifact provenance. Recompute SHA-256 in release manifests **after** executable signing and sign those manifests separately. Publish only verified packages.

See [PRIVACY.md](PRIVACY.md). The software's remote operations and third-party endpoint behavior require a security/privacy audit before submission. A public unsigned QA pre-release exists; no SignPath-signed or production-ready release has been issued.
