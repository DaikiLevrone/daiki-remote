# SignPath Foundation artifact configuration â€” Remote 1 (draft)

**NOT ACCEPTED.** This XML is a proposed artifact configuration based on the [official SignPath ZIP/PE/PowerShell example](https://docs.signpath.io/artifact-configuration/examples), not an activated SignPath project.

- All five .NET project files explicitly set the common product name and disable automatic Git commit suffixes in the Windows ProductVersion. The SignPath XML proposal enforces matching ProductName, three-part ProductVersion and four-part FileVersion (version + .0) using a required version parameter passed by GitHub Actions.
- [XML proposal](SIGNPATH_ARTIFACT_CONFIGURATION.xml) describes **five Windows EXEs** and the **owner-authorized Chrome native-host registration script** in one ZIP. Each is submitted for individual Authenticode signing.
- The existing Vercel downloader/update scripts currently refer to separate private distribution bytes; **do not sign or present those scripts as the vetted new installer** until they are rebuilt around public, source-derived signed payloads.
- GitHub Actions must upload a **signing-only ZIP** with precisely these six entries; the source-built *QA bundle* remains separate and does not turn into a trusted release merely by running a build.
- After SignPath returns approved signed files, validate their signer and hashes **after signing**. Previous build-time SHA-256 manifests must not be reused unchanged after Authenticode modifies the bytes.
- A production MSI/EXE installer and upgrade flow will require separately reviewed signing configuration and clean-install, update, uninstall, Chrome browser and Windows 11 Smart App Control testing.
- Do not activate without confirmed SignPath Foundation eligibility, the required certificate/organization configuration, source-provenance verification and release-by-release manual approval.

**Source:** https://github.com/DaikiLevrone/daiki-remote
**Current QA release:** https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.3 â€” unsigned and not a production installer.
