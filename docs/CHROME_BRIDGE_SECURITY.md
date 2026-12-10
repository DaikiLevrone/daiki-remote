# Daiki Remote 1 Chrome Bridge — security and provenance

The browser integration contains a Chrome Manifest V3 extension (`remote1-dotnet/chrome-extension/`, 18 files) and a source-built local .NET 10 Native AOT messaging host (`remote1-dotnet/chrome-native-host/`).

Chrome launches the local host using its registered native messaging manifest and an allowed extension origin. The extension's authorization flow must be explicitly approved by the device owner. The host opens a named pipe for a valid local profile alias, rejects clients without a matching restricted local token (constant-time comparison), and removes the token before passing any command to Chrome. The host itself does not store remote browsing data in GitHub or connect to a remote endpoint. It does **not** bypass Windows security protections.

**QA:** Hosted Windows Actions and a separate HP QA profile tested framed native/pipe requests, correct/incorrect local authentication, propagation of browser denials, invalid origins and clean host shutdown. These tests do not replace a future live Chrome UI/consent/installation audit.

**Risks and review needed:** The extension requests broad host access to support permitted automation. Source reviewers must evaluate the exact origin/access policy, browser data handling, overlay/screen consent, retention of commands, privacy of local token material, extension-ID stability and registry ACLs before production deployment. SignPath approval, Authenticode signatures and public source alone do not grant authorization for browser control.

**Current distribution:** https://github.com/DaikiLevrone/daiki-remote/releases/tag/v0.6.40-qa.2 (unsigned QA). No production signed build is available.
