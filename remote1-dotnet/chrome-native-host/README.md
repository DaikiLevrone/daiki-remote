# Daiki Remote 1 native Chrome bridge

This source-based .NET 10 Native AOT host implements the existing local authenticated CLI/native-messaging framing protocol for Chrome Bridge. It accepts commands only after receiving an authorized extension `hello` and validates the local bridge enrollment token in constant time. It removes the authentication token before forwarding requests to Chrome.

The host never connects to an external server itself, never installs the extension, and does not change Smart App Control or Chrome browser settings. Chrome itself checks the native messaging host manifest's `allowed_origins`; installation of the extension and its authorization remains under the device owner's control.

**QA:** run `tools/qa-native-host.py` after compiling the host. The test uses a unique temporary profile and a fake local token, does not touch a browser session or installed Windows service, and exercises the actual pipe/native framing.

**Signing:** the unsigned QA host must not be installed into production or presented as a SignPath-signed release. A real installation requires a valid Authenticode signature, explicit owner confirmation and an extension-ID-specific native-host manifest. See `installer/register-chrome-native-host.ps1`.
