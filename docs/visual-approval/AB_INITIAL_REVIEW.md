# DRM Visual A/B — Initial Review Package (not a completed visual comparison)

Project: [drmBuildManager](https://github.com/dreamkinRU/drmBuildManager)
Baseline: `18043ed0f9218dddf76100dcb770f99eb78da6e0` — Draft PR #1
Experiment: `experiment/visual-approval-ab-20261215`
Decision: **PENDING**. Production promotion: **BLOCKED**.

## A — current running builder
- Implementation: .NET 10 headless CLI; no approved desktop GUI yet.
- Actual CI: [CLI 49517458351](https://github.com/dreamkinRU/drmBuildManager/actions/runs/49517458351) SUCCESS (Job Object, Git negative tests, one compiler fixture).
- Actual packaging: [Windows candidate 49517469196](https://github.com/dreamkinRU/drmBuildManager/actions/runs/49517469196) SUCCESS, hosted Windows VM installed smoke, uninstall and sentinel.
- [Actual Portable ZIP artifact](https://github.com/dreamkinRU/drmBuildManager/actions/runs/49517469196/artifacts/16867601828), [actual NSIS ZIP artifact](https://github.com/dreamkinRU/drmBuildManager/actions/runs/49517469196/artifacts/16866038872).
- No actual desktop screenshot available because there is no drmBuildManager desktop UI at this baseline. **A visual capture: NOT RUN**.

## B — proposed visual acceptance flow
- New proposal: side-by-side A/B preview with strict evidence types and owner decision gate.
- No GUI redesign or actual application pixels have been built in the experiment. **B visual capture: NOT RUN**.
- This is protocol documentation only. No speed/quality improvement measured. **B runtime metrics: NOT RUN**.

## Evidence table

| Dimension | A: current baseline | B: proposal |
|---|---|---|
| Application GUI | Not implemented | Not implemented |
| Screenshot | NOT RUN | NOT RUN |
| Visual change | None captured | Protocol-only proposal |
| Windows CI | Actual PASS at pinned baseline | NOT RUN for protocol; no runtime alteration |
| Product quality/speed | No comparable measurements | NOT RUN |
| User decision | Not yet requested for a specific screen | PENDING |

## What is needed to show a genuine visual A/B

1. Prepare actual UI prototype A and B on a separate experiment branch, **not** in PR #1 and not in main.
2. Run both at identical viewport and font scale; capture PNG screens with unmodified originals.
3. Show owner both images along with image dimensions, SHA-256, test environment, intended behavior and differences.
4. Record owner choice, chosen variant SHA and any requested revision.
5. Only after explicit approval consider a separate integration request. Keep production unchanged until then.

**This report is transparent about missing visual evidence. It is not a request for approval of unbuilt screenshots.**
