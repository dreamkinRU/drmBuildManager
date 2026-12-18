# Builder algorithm comparison

## Decision

Builder acceptance uses a combination of **immutable source pin + SHA-256 integrity + output validation + native launch evidence**. It does not use external HEAD polling as proof that the builder works.

| Algorithm | What it does | Usefulness | Limits and combination |
|---|---|---|---|
| Immutable Git SHA pin | Requires the workspace HEAD and GUI profile to name the same full commit SHA. | Reproducible input; prevents accidentally testing a different revision. | Does not detect a modified builder binary or missing output, so it is combined with hashes and output checks. |
| SHA-256 builder verification | Compares the executed `drmbuildmanager.exe` with the hash recorded when CI staged it and binds that hash to the delivery manifest. | Detects replacement, corruption, or accidental mismatch of the builder being accepted. | Does not prove that source inputs or outputs are correct, so it is combined with the Git pin and output validation. |
| Output and NSIS validation | Requires non-empty desktop/worker executables and exactly one non-empty NSIS installer; delivery copies are hashed again. | Prevents a false PASS when build products are absent or ambiguous. | File existence alone does not prove a native launch, so G5 retains launch evidence. |
| Native launch evidence | Requires the real GUI event stream to contain the native application launch event. | Connects the acceptance result to an observed application action rather than only files on disk. | Does not measure physical GPU inference; the report keeps product acceptance `PARTIAL`. |
| External HEAD polling | Compared a live external PR HEAD with the local profile pin. | Useful for tracking the latest state of a separate project. | Network-dependent and a moving target; it did not prove builder integrity and made builder acceptance fail when the external project advanced. Removed from builder acceptance. |
| Advertised refs + direct-SHA fallback | Fetches normal refs and tags, checks whether the pinned commit exists locally, then fetches the exact SHA only if needed. | Removes a hard-coded external PR number while retaining an exact immutable checkout. | A server must allow the exact-SHA fetch when the commit is not present in advertised refs; failure remains explicit. |
| Suspended spawn + Windows Job Object | Starts a child suspended, assigns it to a kill-on-close Job Object, then resumes its initial thread. | Closes the spawn/assign race and lets Stop terminate the whole process tree. | Windows-specific and unrelated to artifact correctness, so it is combined with output and hash checks. |
| Bounded polling + heartbeats | Checks child state and cancellation on a bounded interval and emits periodic progress. | Keeps Stop responsive without blocking the UI thread. | Polling adds small cancellation latency; Job Object supplies the actual tree termination. |
| Dirty-checkout worktree isolation | Builds a different detached worktree when local changes exist instead of resetting or stashing them. | Preserves user work while providing a clean source for a pinned build. | Uses additional disk space and still requires expected-SHA and dirty-state validation. |
| Content-based copy | Compares file contents before copying and leaves identical files untouched. | Avoids needless timestamp changes and helps native build caches remain useful. | Reading large files costs I/O; it does not replace cryptographic hashes for acceptance evidence. |

## Resulting acceptance gates

1. **G1:** full lowercase SHA and exact workspace HEAD match.
2. **G2:** real GUI completion and GUI profile SHA match the pin.
3. **G3:** live compiler log, build screen, elapsed time, and result event exist.
4. **G4:** desktop, worker, and one NSIS installer exist and meet size requirements.
5. **G5:** native launch evidence exists and the builder EXE matches its staged SHA-256.

The delivery manifest records the source SHA, builder SHA-256, output sizes, and output hashes. Contract tests cover valid evidence, a modified builder EXE, missing launch evidence, and forbid external API access during acceptance.
