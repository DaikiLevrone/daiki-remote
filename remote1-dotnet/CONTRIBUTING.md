# Contributing

Contributions to Daiki Remote MCP are welcome after source review.

1. Open an issue describing the bug or change, without posting personal data.
2. Fork the repository and prepare a focused pull request.
3. Do not commit `.env`, certificates, credentials, pairing tokens, logs,
   Windows `ProgramData` state, binary releases or private device data.
4. Run `pwsh -File tools/check-public-source.ps1`.
5. Run `pwsh -File tools/build-release.ps1` and include relevant test evidence.
6. Security, consent and build workflow changes require maintainer review.
7. Do not attempt to circumvent operating system application-control policies.

Project code is MIT-licensed. Third-party dependencies retain their
own licensing terms.
