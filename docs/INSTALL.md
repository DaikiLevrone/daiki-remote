# Installation and enrollment

**Public installation is not released yet.** This source snapshot is being prepared for secure open-source distribution and code signing. Do not install pre-release binaries in production or bypass Smart App Control.

For development use, build locally using [BUILD.md](BUILD.md) and inspect each binary in an isolated QA Windows environment.

Production prerequisites:
1. Verify a release against its published source tag, CI provenance, signed manifest and Authenticode signature.
2. Run the signed installer locally with administrator consent; never use unattended installation without the device owner's prior authorization.
3. Enroll each computer using the approved owner/device pairing flow, with unique device credentials.
4. Approve screen capture or desktop controls separately, and provide on-screen status and revocation.
5. Review configured control endpoint and privacy policy before sending any device data.
6. Confirm the agent's Windows service status, update policy, and explicit uninstall option.

The existing private deployment uses server-side integration not included in this staged source snapshot; it is not an installation recipe for the public version.
