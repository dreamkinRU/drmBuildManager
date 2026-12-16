# drmBuildManager Windows candidate

This package contains a standalone .NET 10 Windows x64 CLI, an approved drmLLMstudio build profile, and no GGUF models. The CLI has no second GUI.

Run `DrmBuildManager.exe --smoke-test` to validate the installed profile. It does NOT run model generation, compile drmLLMstudio, or prove Windows 10 product acceptance.

From PowerShell inside the extracted or installed directory:

```powershell
.\DrmBuildManager.exe doctor --json
.\DrmBuildManager.exe projects --json
.\DrmBuildManager.exe plan --project drmllmstudio --ref 54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1 --mode installer --json
```

Local building requires a dedicated, clean Git clone of `https://github.com/dreamkinRU/drmLLMstudio.git`, Git, MSVC x64/Windows SDK, Rust 1.100.1, Node, Python, CMake, libclang, NSIS, and other dependencies checked against the selected Studio source. The build profile pins an older Studio revision and does not guarantee Vulkan or a fully working product.

The `update` command requires `--workspace <dedicated-clone>` and the pinned SHA. `build` also requires the dedicated workspace, exact SHA, and `--mode installer`. The current compiler integration is a candidate; inspect logs and verify actual toolchain paths before trusting results. No model downloads are performed.

Use a disposable Windows VM for NSIS installation tests. This release candidate is NOT ACCEPTED for Windows 10 until local acceptance evidence is available.
