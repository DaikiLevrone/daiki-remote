# Code signing policy

## Current status

The currently published Windows downloads are **unsigned**. A free code-signing
application to SignPath Foundation is being prepared; approval, certificates
and published signed builds are **not** yet available.

Required attribution once the project is approved:

> Free code signing provided by SignPath.io, certificate by SignPath Foundation

This line is an acknowledgement of the proposed signing program, **not**
an assertion that an existing release has already been signed.

## Responsible project members

- Author/maintainer and reviewer: [DaikiLevrone](https://github.com/DaikiLevrone).
- Signing approver: maintainer, subject to SignPath Foundation's required
  project role separation, review and manual release-approval rules.
- No release is signed automatically without SignPath's authorization.

## Release provenance

1. Source and build definitions are published in this repository.
2. GitHub Actions uses hosted Windows runners to produce unsigned artifacts.
3. Every artifact is accompanied by a manifest containing SHA-256 digests.
4. Changes to the build scripts and release workflow are reviewed as source.
5. Once approved, SignPath signing requests will use a trusted build system
   with origin verification and manual approval.
6. The signer, resulting hashes, source commit, and workflow run must be
   verified before a signed artifact is distributed.
7. No signing API tokens, secret keys, customer or device data are committed.
8. Installing a release must not disable any Windows security policy.

## Privacy and removal

- [Privacy Policy](https://daiki-remote-mcp-installer.vercel.app/privacy.html)
- [Uninstall instructions](UNINSTALL.md)
- [Project homepage](https://daiki-remote-mcp-installer.vercel.app/)

Signed-releases will be labelled only after SignPath approval. The current
public installation scripts continue to block upgrades if Windows App Control
rejects unsigned binaries.
