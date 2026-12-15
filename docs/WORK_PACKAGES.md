# Initial Work Packages

All tasks are intentionally short. Each is a separate issue/branch and must be split again if it exceeds 20 minutes.

## DBM-001 — Engine contract (MASTER)
Allowed paths: docs/ENGINE_CONTRACT.md
Deliverable: CLI command contract, JSON result schema, process execution/cancellation semantics. No engine implementation overlap.

## DBM-002 — Process supervisor (WORKER-01)
Allowed paths: src/engine/process.rs, tests/process_supervisor.rs
Deliverable: safe executable+args process runner, stdout/stderr streaming, exit code/duration, cancellation/process-tree kill. Rust implementation only if repository language/toolchain decision is approved in issue.

## DBM-003 — drmLLMstudio profile audit (WORKER-02)
Allowed paths: profiles/drmllmstudio/profile.schema.json, profiles/drmllmstudio/README.md
Deliverable: profile schema and verified command inventory from drmLLMstudio scripts; every unverified command marked NOT VERIFIED. No source changes in drmLLMstudio.

## DBM-004 — NSIS validation harness (WORKER-03)
Allowed paths: tests/packaging/nsis_acceptance.ps1, tests/packaging/README.md
Deliverable: Windows script to verify installer existence/hash, install to isolated temp path, launch/smoke-test hook, uninstall, and assert user-data preservation. No installer creation claims without Windows execution.

## DBM-005 — CLI orchestration skeleton (MASTER)
Allowed paths: src/main.rs, src/cli.rs, Cargo.toml
Deliverable: doctor/projects/plan command skeleton and structured output; must not invoke unverified project build commands.

## DBM-006 — Evidence manifest (WORKER-01, after DBM-002)
Allowed paths: src/evidence/manifest.rs, tests/evidence_manifest.rs
Deliverable: deterministic manifest and SHA-256 artifact hashing.

## DBM-007 — Portable staging (WORKER-02, after DBM-003)
Allowed paths: src/adapters/drmllmstudio.rs, tests/portable_layout.rs
Deliverable: staging plan and output validation from verified profile; no destructive cleanup.

## DBM-008 — UI prototype (WORKER-03, after DBM-004)
Allowed paths: ui/README.md, ui/mockups/*
Deliverable: compact wireframe and interaction contract only; actual UI waits until CLI stable.

## Assignment rule
MASTER creates worker issues only after worker identities and actual GitHub execution path are verified. No placeholder assignments or invented worker activity.
