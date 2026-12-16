# Engine contract v1 — DBM-004

Status: proposed for MASTER approval; no executable or Windows test claimed. CLI is the sole source of truth; future UI invokes it without duplicating orchestration. Based on architecture and acceptance at 96bb534e8f4beaa93db31274b8a3ba9d2a86e9d0.

## Commands
All commands accept --json for one UTF-8 JSON result on stdout; diagnostics/progress go to stderr (JSON lines with run_id, sequence, stage, timestamp when requested). No interactive prompts in JSON mode. Invalid flags fail before mutation.

| Command | Contract |
|---|---|
| doctor [--project ID] | Probe host/tools; report paths, versions, missing requirements; no installation |
| projects | List validated registered profiles and their hashes |
| plan --project ID --ref REF --mode portable/installer | Resolve ref to immutable SHA; output exact executable/argv/cwd, outputs and prerequisites; no checkout/build |
| update --plan FILE | Fetch and checkout pinned SHA in configured workspace; reject dirty worktree by default |
| build --plan FILE | Validate plan hash, profile hash, SHA and tool requirements; execute ordered build steps |
| package --run ID --portable or --nsis | Require successful matching build; validate artifacts; NSIS only with verified profile command |
| run --run ID | Launch validated portable artifact; report launch and smoke separately |
| history [--run ID] | Read retained records/log paths, no mutation |
| cancel --run ID | Request cancellation of active owned run; report terminal only after confirmed termination |

Portable one-click sequence: plan, update, build, package --portable, run. Installer sequence: plan, update, build, package --nsis; isolated install/uninstall acceptance is separate. UI may orchestrate these commands, but must display actual stage outcomes. A future pipeline command may wrap the same operations.

## Result schema (normative field contract)
schema_version: integer 1; command: string; run_id: UUID or null for non-run commands; status: PASS|FAIL|BLOCKED|NOT RUN; state: QUEUED|PREFLIGHT|FETCH|BUILD|STAGE|PACKAGE|VERIFY|LAUNCH|SMOKE_TEST|SUCCESS|FAILED|CANCELLED|BLOCKED; started_at/finished_at: UTC RFC3339 or null; duration_ms: nonnegative integer measured with monotonic clock or null; source: {repository,ref,sha,dirty}; profile: {id,sha256}; tools: array of {id,path,version,status}; steps: array of {id,stage,executable,args,cwd,timeout_seconds,exit_code,duration_ms,status,stdout_log,stderr_log}; artifacts: array of {path,bytes,sha256,kind}; acceptance: {build,portable,installer,launch,smoke,product} each PASS|FAIL|BLOCKED|NOT RUN; errors: array of {code,message,stage,remediation}; warnings: string array. Fields unavailable are null, not invented. Every artifact digest is calculated from actual bytes. Secrets in args/logs must be redacted, with explicit redaction markers. Never serialize full environment.

Exit codes: 0 requested operation PASS; 2 invalid input; 3 missing prerequisites or stale plan BLOCKED; 4 execution/validation FAIL; 5 cancelled; 6 internal error. Child exit codes retained separately. NOT RUN denotes an unattempted stage, not success. CANCELLED is lifecycle state, not PASS; report interrupted stage FAIL with cancellation code, untouched stages NOT RUN.

## Execution and state
Validate profile schema and approved executable/argument arrays; resolve cwd and output roots; reject path escape, unexpected reparse points and unreviewed scripts. No cmd.exe /c or shell string interpolation. Explicit reviewed script interpreter + script path + argument array only. Acquire exclusive per-workspace lock; verify SHA and profile hash immediately before execution. Plan is immutable, changes require new plan. No destructive cleanup by default. Keep unique run directory, logs and manifest; write terminal records atomically. Cache disabled until invalidation acceptance.

State transitions follow ARCHITECTURE.md; command-specific mandatory stages determine operation success, not product acceptance. Failures stop dependent stages. Independent build PASS never implies installer or product PASS. Record disk preflight, exact tool versions and elapsed durations. Stream both output pipes concurrently, bounded buffering, retain logs; log write failure is explicit failure.

## Windows cancellation
Supervisor owns each child tree using a Windows Job Object with kill-on-close; create child suspended, assign to job before resume; fail closed if assignment fails. Do not rely on killing parent PID alone. Disable breakaway unless explicitly reviewed. Ctrl+C or cancel command signals the owned supervisor via local authenticated/ACL-scoped IPC; no arbitrary PID killing. Stop scheduling, request cooperative stop if supported, then terminate job after bounded grace (proposed 5s); wait for confirmed job empty, drain pipes with bounded timeout and persist terminal state. If confirmation fails report FAIL/BLOCKED with retained evidence, not CANCELLED success. Timeout uses same termination path. Launched interactive app lifetime is explicitly separate from build children; cancellation of a build must not kill unrelated applications.

## Acceptance vectors (NOT RUN)
Missing tool; invalid profile; dirty checkout; stale SHA/profile; nonzero child exit; missing artifact; insufficient disk; child spawning grandchild then cancellation; log pipe saturation; job assignment failure; interrupted packaging; user-data preservation; corrupt cache. Verify actual Windows 10 and 11 evidence before release. See ACCEPTANCE.md. No implementation in this package.
