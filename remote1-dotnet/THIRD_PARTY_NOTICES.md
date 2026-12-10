# Third-party software notices

Daiki Remote MCP's own source code is released under the MIT License
(see [LICENSE](LICENSE)). The project uses the following upstream packages.
Their licenses and copyright notices remain in force, including when the
packages are linked into Native AOT executables.

| NuGet package | Version | Declared license |
| --- | --- | --- |
| PdfPig | 0.1.16 | Apache-2.0 |
| PDFsharp | 6.2.4 | MIT |
| ExcelDataReader | 3.9.0 | MIT |
| System.Security.Cryptography.Pkcs | 8.0.2 | MIT |
| System.ServiceProcess.ServiceController | 10.0.0 | MIT |
| System.Security.Cryptography.ProtectedData | 10.0.0 | MIT |

These SPDX expressions were read from the installed NuGet package metadata.
Transitive dependencies may have additional notices. Their versions and
integrity hashes are recorded in each module's `packages.lock.json`.

Upstream packages are not owned or authored by the Daiki Remote MCP
maintainer. Source and redistribution must retain their required license
notices. No upstream binary is individually claimed as a Daiki Remote
MCP-authored project.

Repository build automation does not download or execute unreviewed
precompiled project binaries. Restore is constrained by committed NuGet
dependency lock files.
