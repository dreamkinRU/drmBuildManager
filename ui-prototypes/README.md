# UI experiment A/B — Stage +1 and +2

- **Branch**: `experiment/visual-approval-ab-20261216-ui`.
- **Parent experimental baseline**: `053f381498dd4a212bc683799f5e281d109c5538` (drmVisualApproval documentation, Draft PR #11).
- **Protected product baseline**: `18043ed0f9218dddf76100dcb770f99eb78da6e0` (Draft PR #1). No product source changes.
- **Variants**: `ui-prototypes/a.html` (compact operational dashboard), `ui-prototypes/b.html` (guided wizard). Shared CSS/JS are static, do not call backend, network, OS, or GitHub.
- **Acceptance**: visual prototype only; not a running Windows builder GUI. No claims of compilation speed, GPU work, release or functionality. Build buttons intentionally disabled because portable recipe and local environment have not been accepted.
- **Intended viewport for later actual screenshots**: 1440 × 900, same browser/settings/font scale for both.
- **Stage +1**: isolated source of both variants, not integrated. **Stage +2**: two executable static HTML UI proposals committed, pending actual browser capture. **Stage +3**: PNG screenshots and measured comparisons NOT RUN. **Stage +4**: owner visual review PENDING. **Stage +5**: production integration BLOCKED.

Run locally in the experiment directory using any desktop browser: open `a.html` and `b.html`. The two options switch selection locally, not build mode. No binaries are compiled and no product UI exists in PR #1.

## Variant design intent

| Category | A — Compact operations | B — Guided workflow |
|---|---|---|
| Audience | User who wants logs and tools side by side | User who wants one obvious build path |
| Layout | Sidebar, project/mode/plan, persistent console | Three guided steps and explanatory summary |
| Primary CTA | Disabled Build | Disabled Start build |
| Source SHA | Full in technical field | Abbreviated, full SHA remains in profile |
| Feedback | Dense plan with NOT RUN labels | Human-readable readiness explanation |
| Visual evidence | NOT RUN | NOT RUN |
| Functional integration | NOT RUN | NOT RUN |
| Owner decision | PENDING | PENDING |

Do not merge or publish to product sites before the owner explicitly approves a variant.