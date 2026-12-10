# SignPath onboarding — execute ONLY after project acceptance

1. Sign in to the SignPath account assigned to this accepted project and enable MFA.
2. Create/link the GitHub.com Trusted Build System and install the SignPath GitHub App with only this repository's permissions.
3. Create the Daiki Remote project, signing policy and Artifact Configuration. The GitHub Actions `upload-artifact` ZIP must match SignPath's `<zip-file>` artifact root.
4. Configure project/version metadata constraints and restrict allowed GitHub-hosted runners, protected refs, reviewers and signing approvers.
5. GitHub repository Settings → Secrets and variables → Actions:
   - Secret `SIGNPATH_API_TOKEN`: a SignPath API token with only submitter permissions.
   - Variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`, `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`.
6. GitHub Settings → Environments: create `signpath-release` and require an authorized reviewer. The workflow also requires separate approval inside SignPath.
7. Tag an audited release commit (`vX.Y.Z`) and manually run `SignPath request (manual; only after acceptance)` for that tag.
8. Verify returned Authenticode signatures, compare hashes against final release manifests and test on Windows 11 Smart App Control **before** publishing.
9. Only then describe release artifacts as signed by SignPath Foundation.

**No token, certificate or signing approval is included in this repository.** SignPath may reject remote-administration projects depending on its 'No hacking tools' policy.

Official documentation: https://docs.signpath.io/trusted-build-systems/github
