# drmBuildManager

Universal local Windows application builder. It builds, packages, and launches projects on the user's own machine instead of requiring GitHub-hosted runners for every iteration.

## Product outcome

From one desktop entry point, a user can choose a project and perform either workflow:

- **Portable — Update → Build → Run:** update the selected source ref, build locally, validate the result, and launch the application without an installer.
- **Installer — Update → Build → NSIS:** run the same validated build pipeline and produce a distributable NSIS installer.

The first integration target is **drmLLMstudio**. The builder remains project-agnostic: project-specific commands and checks live in versioned adapters/profiles.

## Product principles

- Local-first; compilation runs on the user's Windows PC.
- No false green: build, package, launch, smoke test, and product acceptance are separate states.
- Reproducible: record repository, ref, commit SHA, toolchain versions, command, exit code, logs, artifact hashes, and duration.
- Safe: show the project/profile and actions before execution; never silently overwrite user data or delete diagnostic output.
- Recoverable: retain failed logs and workspaces; cleanup is explicit and scoped.
- Efficient: incremental build/cache is opt-in until cache keys and invalidation are verified; always provide clean build.
- Collaborative: MASTER owns integration and acceptance; three WORKER lanes receive bounded, non-overlapping tasks with base SHA and machine-readable REPORT.
- Product First: no endless platform self-development. Every task must remove a verified blocker or advance the first usable release.

## Initial supported platform and scope

- Windows 10/11 x64.
- CLI build engine first; desktop UI wraps the stable engine.
- Portable build-and-run mode.
- NSIS installer mode.
- Project adapters, starting with drmLLMstudio.
- Build history, logs, diagnostics, artifact manifest, and actionable error summaries.
- Three parallel WORKER lanes with explicit ownership and integration gates.

## Status

This repository is in initial planning/bootstrap. No working build is claimed until the end-to-end acceptance scenario passes on a real Windows machine.

- [Development roadmap](ROADMAP.md)
- [Architecture](docs/ARCHITECTURE.md)
- [MASTER/WORKER protocol](docs/WORKER_PROTOCOL.md)
- [Acceptance criteria](docs/ACCEPTANCE.md)
- [First four work packages](docs/WORK_PACKAGES.md)
