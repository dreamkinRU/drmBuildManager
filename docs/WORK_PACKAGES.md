# Work Packages — live execution register

## Authority and current integration point
MASTER owns integration and acceptance. Current integration branch: `feat/mvp-foundation-20261215`.
Initial PR #1 HEAD before worker integration: `96bb534e8f4beaa93db31274b8a3ba9d2a86e9d0`.
Current PR #1 HEAD: `1ed2468a9f3e62beaf8e40a5960aa52bcac13cf2` (after profile recipe commit).
Main remains unchanged. PR #1 remains Draft/open.

## Completed worker packages — integrated into PR #1
| Package | Owner | Source PR/commit | Integrated paths | Status |
|---|---|---|---|---|
| DBM-004 CLI/toolchain contract | WORKER-01 | commit `8337b981cf3d6f0735cda369fae90126db42c1b3` | `docs/ENGINE_CONTRACT.md`, `docs/TOOLCHAIN_DISCOVERY.md` | Integrated; runtime tests NOT RUN |
| DBM-002 drmLLMstudio profile | WORKER-02 | PR #7, commit `917a10379fd8b50e554f6b14fe5208f4eeeb6c18` | `profiles/drmllmstudio/README.md`, `profile.schema.json`, `profile.json` | Integrated; source commands verified; execution NOT RUN |
| DBM-003 NSIS harness | WORKER-03 | PR #6, commit `a0d78ee0fd7e0f677d23e3df913058e9a76d7e34` | `tests/packaging/README.md`, `nsis_acceptance.ps1` | Integrated; PowerShell/Windows execution NOT RUN |

Worker PRs #6 and #7 remain Draft/open as source-of-work records. Their commits are parents of the integration commit; no worker branch was force-pushed. Static profile JSON parsing PASS; JSON Schema validation NOT RUN. The profile recipe is tied to drmLLMstudio source SHA `54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1`.

## Current execution — MASTER DBM-005A/005B/005C
- Implemented `src/drmbuildmanager` read-only .NET 10 CLI commands: `doctor --json`, `projects --json`, and `plan --project drmllmstudio --ref <sha> --mode installer|portable --json`.
- Profile parsing is fail-closed for unknown keys, unsupported operations, invalid execution states, and stale source SHA. Portable plans are BLOCKED because no portable output is defined.
- Added Windows CI workflow `.github/workflows/cli-ci.yml` and five PowerShell contract scenarios in `tests/cli/contract-tests.ps1`.
- CLI CI run #49478541708 on exact SHA `1d52adb390abf26e0769dc09688cb5a87d4b9e4a`: SUCCESS; .NET 10 build 0 warnings/0 errors; all five CLI contract scenarios PASS. This is GitHub Windows Server 2025 runner evidence, not Windows 10 product acceptance.
- NSIS harness hardened: PowerShell 7, argument-array process invocation, bounded process-tree termination confirmation, retained logs, JSON NOT RUN/PASS/FAIL, user-data snapshot, no host execution by default.
- Added dry-run/hash-rejection tests and supported-subset schema contract checks. Earlier CI runs exposed a PowerShell parser issue; corrected in commit `9c1d752`. Full current-head CI remains IN PROGRESS; do not claim these new packaging/profile tests PASS until logs are read.
- No local .NET/PowerShell execution was performed in this environment.

## Current ownership
- MASTER: review and harden the NSIS harness; implement CLI engine; own CI and product acceptance.
- WORKER-01: available for the next bounded follow-up after the CLI contract is approved.
- WORKER-02: available for profile instance/schema validation and Windows build evidence.
- WORKER-03: available for NSIS harness fixes and Windows isolated-install evidence.

## Next execution gates
1. **DBM-005A — runtime approval and doctor/projects/plan CLI**: create .NET LTS CLI skeleton, parse profile schema/instance, tool discovery, stable JSON output. Do not execute project build steps.
2. **DBM-005B — safe process supervisor**: argument-array execution, concurrent stdout/stderr, timeout and Windows Job Object process-tree cancellation; fail closed if ownership cannot be established.
3. **DBM-005C — Git source manager**: clean-worktree checks, immutable SHA resolution, fetch/checkout, no force and no destructive cleanup.
4. **DBM-005D — build orchestration**: only VERIFIED profile steps; immutable plan and run manifest; retain logs and artifact hashes.
5. **DBM-005E — portable packaging**: blocked until portable layout/runtime completeness is source-verified and accepted on Windows.
6. **DBM-005F — NSIS package/install acceptance**: create installer only from verified build; isolated disposable Windows VM; prove uninstall and user-data preservation.
7. **DBM-005G — release gate**: Windows 10 and 11 evidence, no false PASS, Draft PR until explicit acceptance.

## Non-negotiable status rules
- Source VERIFIED does not mean command EXECUTED.
- CI success does not prove a local Windows installation.
- Build success does not prove portable or installer success.
- Portable packaging is currently NOT VERIFIED.
- Vulkan desktop/GPU acceptance is NOT VERIFIED.
- No cache until clean/warm invalidation tests pass.
- No main changes, merge, or Draft conversion without explicit user approval.
