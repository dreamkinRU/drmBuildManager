# drmBuildManager — MVP Roadmap

## Product goal
A local Windows 10/11 x64 builder for drmLLMstudio first, then any project with a versioned profile. GitHub stores source and evidence; compilation runs on the user's PC.

## Release definition
MVP is usable only when both workflows pass on a real Windows 10/11 machine:
1. Portable: select project/ref → update source → build → validate output → launch → smoke test.
2. Installer: same validated build → create NSIS installer → install into a clean test directory → launch → smoke test.

A successful CI job or an artifact existing is not product acceptance.

## Workstreams and gates
### Gate 0 — Baseline and contracts
- Freeze supported OS, architecture, toolchain discovery, project profile schema, output layout.
- Record baseline repository HEAD and keep main unchanged until accepted.
- Define cancellation, process-tree termination, log retention, and safe cleanup.

### Gate 1 — CLI engine (first executable value)
- CLI commands: doctor, projects, plan, build, package, run, history.
- Process runner streams stdout/stderr, records exit code/duration, supports cancellation and process-tree kill.
- Each run has immutable run ID, source SHA, profile version, command, environment summary, log paths and artifact hashes.
- Fail closed on missing tools, dirty/unknown source state where policy requires, invalid profile, or missing outputs.

### Gate 2 — drmLLMstudio adapter
- Explicit commands for dependency checks, frontend/native build, portable staging, NSIS packaging, smoke checks.
- No guessed paths or commands: derive from current drmLLMstudio build scripts and validate on Windows.
- Separate CPU/Vulkan build profiles only if the source project exposes supported, tested variants.
- Never download model weights as part of application build.

### Gate 3 — Portable and installer workflows
- Portable output is self-contained to the degree supported by drmLLMstudio; verify runtime dependencies.
- NSIS output is installed into a clean path and uninstalled without touching user models/configuration.
- Build and install directories are configurable; no silent overwrite.

### Gate 4 — Desktop shell
- UI is a thin client of the CLI/engine, not a second build implementation.
- Project selector, ref/SHA preview, mode selector, Build button, live log, cancellation, artifact links, history.
- No hidden execution: show exact plan before running.
- UI remains optional until CLI contracts stabilize.

### Gate 5 — Reliability and first release
- Windows 10 clean-machine acceptance; Windows 11 regression.
- Cold and warm builds; clean-build fallback; cache disabled by default until invalidation tests pass.
- Failure injection: missing tool, network interruption, compile failure, disk-space error, cancel, stale source SHA.
- Signed/unsigned status stated honestly; checksums and manifest generated.
- Publish Draft PR and release candidate. Main is not changed without explicit acceptance.

## Parallel ownership (three workers)
- WORKER-01: engine/process execution and run evidence.
- WORKER-02: drmLLMstudio profile/adapter and build command verification.
- WORKER-03: portable/NSIS packaging, install/uninstall and smoke-test harness.
- MASTER: architecture/contracts, conflict control, integration, CI, Windows product acceptance and release decision.

Each assignment is <=20 minutes, one owner, exact file allowlist, base SHA, expected deliverable, tests, and REPORT. Split larger work into sequential short claims. No worker is asked to implement overlapping files.

## Definition of done per task
A commit exists on the assigned branch; REPORT includes base/head SHA, changed paths, commands, actual results, logs/artifact references, known gaps, and ownership confirmation. No claim based on intention or static inspection alone.

## Current status
Bootstrap only. README defines product intent. No engine, adapter, installer, executable or Windows acceptance is claimed yet.
