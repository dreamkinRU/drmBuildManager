# MVP Acceptance

## Machine baseline
- Windows 10 x64/11 x64, documented edition/build.
- CPU, RAM, free disk and GPU are recorded; no minimum GPU is assumed for building.
- Git, required language runtimes, Rust toolchain, Node package manager and NSIS are detected by doctor; exact requirements must be derived from the current drmLLMstudio source.
- No network credentials or secrets are written to logs.

## Portable scenario
1. Choose drmLLMstudio profile and source ref.
2. Preview exact repository, ref, resolved SHA, commands, output paths and estimated disk requirement.
3. Update source and verify resulting SHA.
4. Build; stream logs; cancel works.
5. Validate every required output and runtime dependency.
6. Launch staged application and run smoke test.
7. Verify manifest, checksums, history and retained logs.
8. Repeat using same source and warm cache; compare with clean build.

## Installer scenario
1. Run same preflight/build.
2. Produce NSIS installer with recorded tool version and source SHA.
3. Verify installer exists and checksum matches manifest.
4. Install into clean test directory.
5. Launch and run smoke test.
6. Verify user model/config directories were not overwritten or removed.
7. Uninstall; verify application files removed and user data preserved.

## Failure scenarios
Missing tool, invalid profile, network failure, compile nonzero exit, missing artifact, insufficient disk, cancellation during child process, stale expected SHA, interrupted packaging, corrupted cache. Each must produce FAILED/CANCELLED, actionable error, retained log, and no false SUCCESS.

## Release gate
- All mandatory scenarios PASS on real Windows 10.
- Windows 11 regression PASS.
- No open P0/P1 defects.
- Portable and NSIS outputs are both user-tested.
- Evidence manifest contains exact source SHA, profile SHA, tool versions, commands, exit codes, durations and artifact hashes.
- CI PASS is supporting evidence, not a substitute for local Windows acceptance.
