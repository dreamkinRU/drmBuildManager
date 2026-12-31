'use strict';
// Один проверенный producer для всей Native Matrix и staging.
// Main может использовать только точный SHA успешного PR с полным набором gate.
const FAST = '.github/workflows/portable-next.yml';
const REQUIRED = [
  'Verify Builder before packaging',
  'Test deterministic One Click Update and fixture isolation',
  'Test native build engine and process supervisor',
  'Test direct app update channel and helper contracts',
  'Capture real GUI build, launch, event log and filled native window',
  'Verify update power-loss recovery and lock serialization',
];
const sha = value => /^[a-f0-9]{40}$/.test(value || '');

async function findProducer({github, context, exec, mode, attempts = 1, sleep = ms => new Promise(resolve => setTimeout(resolve, ms))}) {
  const repo = context.repo;
  const fullName = repo.owner + '/' + repo.repo;
  const pr = context.payload.pull_request;
  const head = mode === 'native' ? pr?.head?.sha : context.sha;
  if (!sha(head) || (mode === 'native' && (context.eventName !== 'pull_request' || !Number.isSafeInteger(pr.number))) ||
      (mode === 'main' && (context.eventName !== 'push' || context.ref !== 'refs/heads/main')) ||
      !['native', 'main'].includes(mode)) throw Error('Invalid Fast producer context');
  if (mode === 'native' && pr.head.repo?.full_name !== fullName) throw Error('Foreign PR producer');
  const actual = await exec.getExecOutput('git', ['rev-parse', 'HEAD']);
  if (actual.stdout.trim() !== head) throw Error('Checkout is not exact source SHA');
  const tree = (await exec.getExecOutput('git', ['rev-parse', 'HEAD:portable-next'])).stdout.trim();
  if (!sha(tree)) throw Error('Invalid Builder source tree');
  const name = 'builder-release-exe-' + tree;
  // GitHub may omit pull_requests from a historical Actions run after merge.
  // Main validates the merged PR directly against the commit instead.
  let merged = [];
  if (mode === 'main') {
    const {data} = await github.rest.repos.listPullRequestsAssociatedWithCommit({...repo, commit_sha: head, per_page: 100});
    merged = data.filter(p => p.merged_at && p.state === 'closed' &&
      p.base?.ref === 'main' && p.base?.repo?.full_name === fullName &&
      p.head?.sha === head && p.head?.repo?.full_name === fullName &&
      p.merge_commit_sha === head);
    if (!merged.length) return null;
  }
  for (let attempt = 0; attempt < attempts; attempt++) {
    const {data} = await github.rest.actions.listWorkflowRunsForRepo({...repo, head_sha: head, per_page: 100});
    const runs = data.workflow_runs.filter(r => r.path.split('@')[0] === FAST &&
      r.head_sha === head && r.head_repository?.full_name === fullName &&
      r.event === 'pull_request' && (mode === 'native' ?
        (r.pull_requests || []).some(p => p.number === pr.number) :
        merged.some(p => p.head.ref === r.head_branch)));
    for (const run of runs.filter(r => r.status === 'completed' && r.conclusion === 'success')) {
      if (mode === 'main') {
        const {data: checks} = await github.rest.actions.listJobsForWorkflowRun({...repo, run_id: run.id, filter: 'latest', per_page: 100});
        if (!checks.jobs.some(j => j.conclusion === 'success' && REQUIRED.every(name =>
          (j.steps || []).some(step => step.name === name && step.conclusion === 'success')))) continue;
      }
      const {data: assets} = await github.rest.actions.listWorkflowRunArtifacts({...repo, run_id: run.id, name, per_page: 100});
      const matched = assets.artifacts.filter(a => a.name === name && !a.expired);
      if (matched.length !== 1 || !(matched[0].size_in_bytes > 0) || !Number.isSafeInteger(matched[0].id) ||
          matched[0].workflow_run?.id !== run.id || matched[0].workflow_run?.head_sha !== head) continue;
      return {run: String(run.id), name, tree, artifact: String(matched[0].id), head};
    }
    if (attempt + 1 === attempts || (runs.length && !runs.some(r => r.status !== 'completed'))) break;
    await sleep(20000);
  }
  return null;
}
module.exports = {findProducer, REQUIRED};
