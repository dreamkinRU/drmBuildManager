'use strict';
// A prior PASS is reusable only for the SAME PR, ancestor, workflow and unexpired evidence.
module.exports = async function findEvidence({github, context, exec, workflow, artifactKind, nativeArtifact}) {
  const pr = context.payload && context.payload.pull_request;
  if (context.eventName !== 'pull_request' || !pr || !pr.head || !pr.number) {
    return {reuse: false, reason: 'Not a pull request'};
  }
  const head = pr.head.sha, branch = pr.head.ref, repoName = pr.head.repo.full_name;
  if (!/^[a-f0-9]{40}$/.test(head)) return {reuse: false, reason: 'Invalid source SHA'};
  const {data} = await github.rest.actions.listWorkflowRunsForRepo({
    ...context.repo, event: 'pull_request', status: 'success', per_page: 100,
  });
  for (const run of data.workflow_runs || []) {
    if (run.path.split('@')[0] !== workflow || run.head_sha === head || run.conclusion !== 'success') continue;
    if (run.head_branch !== branch || run.head_repository?.full_name !== repoName) continue;
    if (!(run.pull_requests || []).some(x => x.number === pr.number)) continue;
    const ancestry = await exec.getExecOutput('git', ['merge-base', '--is-ancestor', run.head_sha, head],
                                              {ignoreReturnCode: true, silent: true});
    if (ancestry.exitCode !== 0) continue;
    const check = await exec.getExecOutput('python', [
      'tests/packaging/ci_native_impact.py', '--baseline', run.head_sha, '--head', head,
    ], {ignoreReturnCode: true, silent: true});
    if (check.exitCode !== 0) continue;
    let verdict;
    try { verdict = JSON.parse(check.stdout); } catch { continue; }
    if (verdict.reuse !== true) continue;
    let asset = nativeArtifact || 'local-modular-native-evidence';
    if (artifactKind === 'builder') {
      const previous = await exec.getExecOutput('git', ['rev-parse', run.head_sha + ':portable-next'],
                                                {ignoreReturnCode: true, silent: true});
      if (previous.exitCode !== 0 || !/^[a-f0-9]{40}$/.test(previous.stdout.trim())) continue;
      asset = 'builder-release-exe-' + previous.stdout.trim();
    } else if (artifactKind !== 'native') {
      return {reuse: false, reason: 'Unknown evidence type'};
    }
    const artifacts = await github.rest.actions.listWorkflowRunArtifacts({
      ...context.repo, run_id: run.id, name: asset,
    });
    if (!(artifacts.data.artifacts || []).some(a => a.name === asset && !a.expired && a.size_in_bytes > 0)) continue;
    return {reuse: true, runId: run.id, baseline: run.head_sha, artifact: asset, reason: verdict.reason};
  }
  return {reuse: false, reason: 'No matching prior green PR evidence'};
};
