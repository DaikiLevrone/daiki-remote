# Privacy policy — pre-release draft, pending audit

Daiki Remote performs owner-authorized remote administration of Windows devices. Depending on the requested operation, it may collect process and service information, open files, transfer file content, inspect browser tabs and forms, or read the screen with separate authorization.

Data may be sent to a user-configured or deployment-configured remote control server, so **this is not a no-network/no-data-transfer application**. The hosted control backend and retention practices are not completely included in this source snapshot and require separate verification.

Before a public release: disclose every remote endpoint and third-party privacy policy; document the purpose, data categories, transport encryption, retention, deletion, and revocation behavior; provide a visible consent flow for screen operations; ensure local users can stop and uninstall the service. Do not deploy to a machine without explicit owner authorization.

This draft cannot be used as a final privacy assurance until the backend has been audited. For questions, contact the maintainer through the repository's GitHub issues or secure reporting channel.
