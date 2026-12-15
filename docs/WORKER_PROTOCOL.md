# MASTER / WORKER Protocol

## Authority
MASTER owns scope, base SHA, file ownership, integration, CI and product acceptance. WORKER executes only its assigned package. A worker cannot expand scope, merge, alter main, change another worker's paths, or claim unrun tests.

## Assignment envelope
Every task states:
- issue ID and worker ID;
- repository and branch;
- immutable base SHA;
- exact allowed paths;
- forbidden paths and dependency boundaries;
- one expected outcome deliverable;
- required local tests and evidence;
- deadline/size limit (one task <=20 minutes);
- REPORT format.

## Claim
Worker posts CLAIM before editing: task ID, worker ID, branch, observed HEAD, intended paths, estimated duration. MASTER checks active claims and path intersection.

## Execution
- Use a separate branch per worker, created from the declared base.
- Commit only allowlisted paths.
- Do not rebase/force-push; publish with expected SHA / fast-forward CAS.
- If base moved, stop and report stale-base; do not silently adapt.
- Keep generated binaries and model files out of Git unless explicitly requested.

## REPORT (required)
```json
{
  "task_id": "DBM-...",
  "worker_id": "WORKER-..",
  "base_sha": "...",
  "head_sha": "...",
  "changed_paths": [],
  "commands": [],
  "results": [],
  "artifacts": [],
  "known_gaps": [],
  "ownership_check": "PASS|FAIL"
}
```

A REPORT must distinguish NOT RUN, PASS, FAIL and BLOCKED. Evidence must be linkable and tied to head_sha.

## Integration
MASTER fetches current PR/branch head, verifies ancestry and changed paths, checks ownership and compares blobs, then integrates only with expected_sha and force=false. Package CI runs after integration. Conflicts or unexpected files reject the package; no partial integration. Failed packages are localized and reassigned as a new task.
