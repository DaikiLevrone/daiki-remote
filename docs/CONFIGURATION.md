# Configuration and credential handling

For security, the public source permits the locally served operator UI only on localhost by default. The original private Tailscale host/origin has been removed.

The code now requires build-time configuration for deployment URLs, including the optional screen relay suffix `DAIKI_SCREEN_RELAY_DOMAIN`. Unless configured by a release maintainer, the screen relay suffix is `.example.invalid`, disabling access to the former maintainer-specific infrastructure. The private relay used by earlier internal builds is deliberately not present in this source snapshot. GitHub Actions uses repository variables `DAIKI_HUB_HOST` (host only, without `https://`) and `DAIKI_PERSONAL_WSS_ENDPOINT` (full `wss://` URL). If missing, the build uses `example.invalid` so it **cannot silently connect to the maintainer's private control servers**. Configure only verified, documented public endpoints for any real release. These are build-time inputs and are embedded in the resulting binaries.

The staged open-source copy removes two literal `Authorization: Bearer` credentials and now requires the following **runtime-provided** values on the appropriate localhost bridge connections:

- `DAIKI_NATIVE_JOBS_BEARER`: authorization for native jobs WebSocket.
- `DAIKI_TRANSFER_BEARER`: authorization for local file-transfer WebSocket.

**Never commit the values.** A production installer must provision per-device secrets using protected Windows storage and deliver the matching values securely to both ends of the localhost connection. Environment variables are a transitional source-code interface, not a complete production secret-management solution.

All remote hub URL defaults, machine-specific paths and control endpoints must be independently audited and made user-configurable before publication. These are explicitly recorded as unresolved items in `docs/RELEASE_CHECKLIST.md`.

Do not use personal cloud workers, tokens or production credentials in pull requests, tests or public CI.
