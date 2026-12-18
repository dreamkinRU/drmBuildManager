# drmBuildManager — Native Portable (Tauri 2 + Rust)

Native Windows 10/11 x64 desktop workspace, under development in Draft PR #1. The legacy C# candidate is preserved, not replaced on `main`.

## Implemented in branch

- Dedicated Overview, Projects, Build, Journal and Settings views; responsive layout and light/dark theme.
- Windows native folder picker (no manual path entry required), Git root validation and read-only Git inspection, saved project switching and removal.
- Local portable settings in `settings.json` and project list in `projects.json` beside the EXE.
- A real native profile-driven runner: pinned source SHA verification, allowlisted commands and environment variables, stream stdout/stderr, per-step progress, Stop with Windows process-tree cancellation.
- A **Build and Launch** action: after all profile steps pass, launch the configured desktop executable; if the executable is missing, show a failure instead of claiming acceptance.
- A Windows CI artifact with the unpacked `drmbuildmanager.exe`, `profiles/drmllmstudio/profile.json`, `drmBuildManager-Portable-win-x64.zip` and `evidence.json`. Total uncompressed portable payload must be <=20,000,000 bytes.

## Algorithm selection

[Builder algorithm comparison](../docs/BUILDER_ALGORITHMS.md) explains what each algorithm does, its usefulness and limits, and why acceptance combines immutable source pins, SHA-256 integrity checks, output validation and native launch evidence instead of polling an external HEAD.

## Use

Extract `drmBuildManager-Portable-win-x64.zip` preserving its `profiles/` folder, or take the unpacked EXE **together** with `profiles/`. Launch `drmbuildmanager.exe`. Select a Git folder in Projects. Save the project. Build only if the checkout HEAD matches the pinned profile sourceSha. The profile is external and editable: target specific revisions explicitly, never force-checkout or change the project's Git branch.

Compiler steps can generate build outputs within the checkout; read-only here means no automatic Git checkout, pull, commit, reset, deletion, or source editing. The repo itself is not a read-only filesystem.

## Acceptance gaps

- Native Windows Job Object supervision starts child processes suspended, assigns them to a kill-on-close Job Object, and resumes the primary thread after successful assignment. Windows CI exercises direct and descendant termination.
- The native Build Engine saves each build's streamed output and final outcome to `logs/build-*.log` beside the Portable executable. Log write failures prevent false PASS.
- CI attempts to capture a screenshot from the running Tauri process. If its desktop session cannot be captured, `native-window-evidence.json` explicitly records `unavailable`; a static browser preview does not qualify as native evidence.
- Superseded .NET GUI files and its old GUI acceptance harness have been deleted. The .NET CLI remains pending full replacement of its source-management functions.
- The profile is currently packaged for **drmLLMstudio only**. More projects require profile selection and verification.
- User Windows 10 acceptance, actual drmLLMstudio NSIS build, runtime Vulkan/GGUF acceptance and reliable cross-process cleanup have **not** passed.
- A browser-rendered screenshot, if produced by CI, is a static layout preview, not evidence that the actual Tauri window ran.
- Do not merge until the real Windows Portable application has been accepted.
