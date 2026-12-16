# drmVisualApproval — Mandatory Visual A/B Acceptance (v1)

**Status:** ACTIVE for experimental work; **production promotion:** BLOCKED until explicit owner approval.

This protocol applies to `drmBuildManager`, `drmLLMstudio`, `drmPhotoStudio`, and other user-directed projects as a shared **proposal for consistent application**. This file authorizes no direct changes in other repositories. Each repository must adopt its own copy or reference in a separate reviewed change. Do not silently modify their main branches, protected PRs, or working releases.

## Required workflow

1. **Isolate.** Create an experiment branch and Draft PR. Record source project, immutable baseline HEAD/tree, owner/worker, file ownership, exact behavior being compared, success criterion, and rollback.
2. **Capture A.** Run the current baseline with the same input/workflow and save genuine screen captures, media outputs, logs and hardware/runtime facts. Clearly distinguish application captures from mockups, unit tests, diagrams and existing reference designs.
3. **Capture B.** Run the experiment under comparable settings. Save the raw evidence artifacts without post-processing except labeled crop/zoom for visual inspection; preserve originals and source SHA. Explicitly identify uncontrolled variables.
4. **Compare.** Supply A/B visuals side-by-side, change map where meaningful, detailed regression risks, and measured speed, memory, CPU/GPU, artifact hash and quality metrics **only when actually captured**. Mark missing evidence as NOT RUN/UNAVAILABLE, never PASS. Provide a clear owner-facing decision request with actual links.
5. **Await verdict.** Stop before any production integration, merge, release, overwrite of agreed UI, or default user-facing behavior change. Only a clear owner approval identifying the variant and scope unlocks the specified promotion. Rejection means keep or discard the isolated experiment; requests for revision reopen the experiment stage.
6. **Promote only approved scope.** MASTER verifies unmodified head SHA, source artifacts, disjoint ownership and acceptance tests. Integrate with `expected_sha` and `force=false`, never silently mutate main. A new approval is needed after material changes.

## Rules

- No production promotion even when CI is green. CI PASS is not a substitute for owner visual approval.
- Never label documentation concepts or generated mockups as actual UI, photographs, installed apps or screenshot evidence.
- A screen design experiment may demonstrate A/B *mockups* first, but the result is PROPOSAL, not a measured UI improvement.
- For nonvisual internals (Process Supervisor, model backend, caches, build execution), provide an evidence comparison of before/after command output, failure cases, measurable latency, resource impact, and user-facing consequences. Do not fabricate visual screenshots for CLI components.
- Exact A/B source SHA must be recorded; run artifact ID is not a screenshot. Save unmodified originals, dimensions, and hashes.
- Prefer deterministic workloads and comparable hardware. If A and B differ in OS, tools, inputs or runtime, record it; no fair performance conclusion.
- Work may continue independently in experiment branches. The final integration gate is owner approval, not automatic CI success.
- Conflicts with existing protected branch, release freeze or per-agent ownership rules must be escalated; this process does not remove existing safeguards.
- Do not claim a visual A/B presentation is complete merely because a checklist or placeholder exists.

## Report contract

```json
{
  "protocol": "drmVisualApproval/v1",
  "project": "dreamkinRU/drmBuildManager",
  "baseline_sha": "<40 lowercase hex>",
  "experiment_sha": "<40 lowercase hex>",
  "comparison_kind": "actual-screenshot|actual-media|measured-internals|mockup",
  "inputs": [],
  "environment": {"os": "NOT RUN", "hardware": "NOT RUN"},
  "A": {"evidence_urls": [], "hashes": [], "metrics": {}, "status": "NOT RUN"},
  "B": {"evidence_urls": [], "hashes": [], "metrics": {}, "status": "NOT RUN"},
  "regressions": [],
  "owner_decision": "PENDING",
  "promotion": "BLOCKED",
  "notes": []
}
```

Allowed decision values: `PENDING`, `APPROVE_A`, `APPROVE_B`, `REVISE`, `REJECT`. No response, a generic Continue click, or success in CI is **not** implicit promotion approval. The approved experiment SHA must be pinned in the decision record.

## Reference design vs runtime evidence

For drmLLMstudio, the owner-provided reference images are:

- [Control Center etalon](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/docs/visual/references/etalon-01-project-control-center.png)
- [Settings etalon](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/docs/visual/references/etalon-02-settings-interface.png)

These are *design references*, not a running drmBuildManager before/after capture. Use only as directional inspiration and preserve project attribution.

## Explicit non-goals

This document does not modify any other repo, implement a GUI, run an image capture, invoke Windows 10 locally, launch models, or authorize merge. It specifies what evidence must be produced before changes may be accepted.
