# Security policy

This is an **unsigned pre-release staging snapshot**, with no officially supported public release yet.

The agent can perform privileged Windows administration, read data, transfer files and interact with a browser when authorized. Such abilities require strong authentication, least-privilege controls, auditable owner consent, and revocable enrollment.

Before production:
- Publish a threat model and audit all network endpoints.
- Use authenticated encrypted connections and device-specific, protected credentials; never embed literal bearer tokens in binaries.
- Require explicit device enrollment and separate consent for any screen access.
- Document a visible installation and safe uninstallation.
- Review all GitHub Actions changes, branch restrictions, dependencies and artifact provenance.
- Do not disable Windows Smart App Control, Windows Defender or system security controls to install unsigned software.
- Keep secrets, machine-specific configuration, and user files outside Git history.

To report a vulnerability, use the repository's GitHub private vulnerability reporting feature **once enabled**; otherwise contact the repository owner privately. Do not submit secrets or exploit material through a public issue.
