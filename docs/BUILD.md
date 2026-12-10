# Build from source

Prerequisites: Windows 11 or Windows 10 x64, Rust stable MSVC toolchain, Visual Studio C++ build tools, Git and internet access for crates.io dependencies.

```powershell
git clone https://github.com/DaikiLevrone/daiki-remote.git
cd daiki-remote
rustup default stable-x86_64-pc-windows-msvc
cargo fetch --locked
cargo test --workspace --exclude daiki-installer --locked
cargo build --workspace --exclude daiki-installer --release --locked
```

Before the public repository exists, use the staged source tree locally rather than the `git clone` example.

Expected artifacts under `target\release`: `daiki-agent.exe`, `daiki-readtools.exe`, `daiki-screenhost.exe`, `daiki-transfer.exe`, (the historical `daiki-installer` depends on private archived payloads and is excluded from public CI; no signed installer executable is available).

The code now expects `DAIKI_NATIVE_JOBS_BEARER` and `DAIKI_TRANSFER_BEARER` for its localhost bridge authorization, instead of embedded literals. This is an OSS security change and requires proper provisioning in a future release.

**CI:** `.github/workflows/windows-build.yml` builds/tests on GitHub-hosted Windows runners and uploads **unsigned QA artifacts**. Do not distribute these artifacts as trusted signed installers.

**Unverified:** This staging copy has not yet passed the full Windows build, runtime integration or release packaging QA. It must be tested before release.
