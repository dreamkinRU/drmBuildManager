# Architecture

## Layers
1. **CLI / public contract** — stable commands and machine-readable JSON output.
2. **Orchestrator** — validates project profile, resolves source ref, builds an execution plan, sequences steps, cancellation and status transitions.
3. **Process supervisor** — launches child processes without shell interpolation, streams stdout/stderr, captures exit code, duration, cancellation and process-tree termination.
4. **Project adapter** — versioned declarative profile plus narrowly scoped scripts for project-specific commands.
5. **Artifact manager** — validates expected outputs, stages portable files, invokes NSIS, hashes artifacts and writes manifest.
6. **History/evidence** — append-only run records and retained logs; no false PASS.
7. **Desktop UI (later)** — presentation layer calling the same CLI/API; never reimplements build logic.

## Initial technology decision
Start with a Windows-native CLI in PowerShell 7 or .NET only after toolchain availability is checked on the target machine. Keep the engine independent of Tauri. The desktop shell is deferred until the CLI is proven. This avoids introducing a second runtime and lets the user build without GitHub runners.

## Profile contract (v1)
Required fields: schema_version, id, display_name, repository, default_ref, source_dir, output_dir, required_tools, steps, outputs, smoke_tests.
Each step has id, working_directory, executable, argument array, timeout_seconds, expected_exit_codes, log_name.
Do not permit arbitrary profile shell text. Use executable + argument array; validate paths are contained within configured roots. Any project-specific script must be versioned and reviewed.

## Run state machine
QUEUED → PREFLIGHT → FETCH → BUILD → STAGE → PACKAGE (installer mode) → VERIFY → LAUNCH (portable mode) → SMOKE_TEST → SUCCESS.
Any step may transition to FAILED or CANCELLED. SUCCESS requires every mandatory step for the selected mode. A build-only result is not a successful portable run or installer acceptance.

## Safety and reproducibility
- Never execute commands assembled by string concatenation.
- Record exact source commit SHA and profile hash.
- Detect dirty worktrees; require explicit policy to build dirty source and record changed-file list.
- No destructive cleanup by default; cleanup can only target a run-owned directory with a verified marker.
- Keep logs on failure; redact secrets from environment capture.
- Check free disk space before staging large outputs.
- Cancellation terminates the process tree and records final status.
- Cache disabled by default until cache key, invalidation, and clean fallback are tested.

## Output layout
```text
<output_root>/
  runs/<run_id>/logs/
  runs/<run_id>/manifest.json
  portable/<project>/<sha>/
  installers/<project>/<version>/
  history/<run_id>.json
```

## Non-goals for MVP
Cloud compilation, automatic model downloads, background polling, self-modifying workers, automatic merge to main, and a new agent-management platform.
