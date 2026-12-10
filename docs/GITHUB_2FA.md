# GitHub MFA — owner action

The GitHub API integration used for repository content access cannot configure account-level two-factor authentication. The account owner must do this interactively.

Open https://github.com/settings/security, find **Two-factor authentication**, configure an authenticator app, security key or passkey as offered, and store recovery codes in a secure location outside this repository. Configure a second recovery method.

Then check repository settings for branch protection/rulesets and require review before merging changes to `main`, particularly workflow and source files. Do not share one-time codes or recovery secrets in chat or GitHub issues.

SignPath Foundation requires MFA for all maintainers and approvers. 2FA status remains **not verified** until the owner confirms it in GitHub Settings.
