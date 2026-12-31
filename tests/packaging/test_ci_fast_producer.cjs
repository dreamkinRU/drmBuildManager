'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const {findProducer, REQUIRED} = require('./ci_fast_producer.cjs');
const head='a'.repeat(40), tree='b'.repeat(40), name='builder-release-exe-'+tree;
function fixture({mode='native', run={}, asset={}, assets, gates=REQUIRED, actual=head, list, wait, merged=true}={}) {
  const base={id:123,path:'.github/workflows/portable-next.yml@refs/heads/topic', head_sha:head,
    head_repository:{full_name:'owner/repo'}, event:'pull_request', head_branch:'topic', pull_requests:[{number:7}], status:'completed', conclusion:'success', ...run};
  const item={id:456,name,expired:false,size_in_bytes:100,workflow_run:{id:123,head_sha:head},...asset};
  return {mode,context:{repo:{owner:'owner',repo:'repo'},sha:head,ref:'refs/heads/main',eventName:mode==='main'?'push':'pull_request',
      payload:{pull_request:{number:7,head:{sha:head,repo:{full_name:'owner/repo'}}}}},
    exec:{getExecOutput:async(_,args)=>({stdout:args[1]==='HEAD'?actual:tree})},
    github:{rest:{repos:{listPullRequestsAssociatedWithCommit:async()=>({data:merged?[{merged_at:'2026-12-31',state:'closed',base:{ref:'main',repo:{full_name:'owner/repo'}},head:{sha:head,ref:'topic',repo:{full_name:'owner/repo'}},merge_commit_sha:head}]:[]})},actions:{
      listWorkflowRunsForRepo:async()=>({data:{workflow_runs:list?list():[base]}}),
      listWorkflowRunArtifacts:async()=>({data:{artifacts:assets||[item]}}),
      listJobsForWorkflowRun:async()=>({data:{jobs:[{conclusion:'success',steps:gates.map(name=>({name,conclusion:'success'}))}]}})
    }}}, attempts:wait?3:1,sleep:wait};
}
test('exact PR identifies unique producer',async()=>assert.deepEqual(await findProducer(fixture()),{run:'123',name,tree,artifact:'456',head}));
test('main imports exact SHA with all gates',async()=>assert.equal((await findProducer(fixture({mode:'main'}))).run,'123'));
test('merged PR remains discoverable when Actions omits associations',async()=>assert.equal((await findProducer(fixture({mode:'main',run:{pull_requests:[]}}))).run,'123'));
test('unmerged PR cannot supply main binary',async()=>assert.equal(await findProducer(fixture({mode:'main',merged:false})),null));
test('unrelated branch cannot supply main binary',async()=>assert.equal(await findProducer(fixture({mode:'main',run:{head_branch:'other'}})),null));
test('missing full gate falls back',async()=>assert.equal(await findProducer(fixture({mode:'main',gates:REQUIRED.slice(1)})),null));
for (const [label, opts] of Object.entries({
  'wrong revision':{run:{head_sha:'f'.repeat(40)}},
  'wrong PR':{run:{pull_requests:[{number:8}]}},
  'foreign repo':{run:{head_repository:{full_name:'other/repo'}}},
  'wrong workflow':{run:{path:'other.yml'}},
  'failed Fast':{run:{conclusion:'failure'}},
  'expired artifact':{asset:{expired:true}},
  'empty artifact':{asset:{size_in_bytes:0}},
  'wrong artifact provenance':{asset:{workflow_run:{id:999,head_sha:head}}},
  'wrong artifact name':{asset:{name:'wrong'}},
  'ambiguous artifact':{assets:[{name,expired:false},{name,expired:false}]},
})) test(label+' rejected',async()=>assert.equal(await findProducer(fixture(opts)),null));
test('wrong checkout fails closed',async()=>assert.rejects(findProducer(fixture({actual:'f'.repeat(40)}))));
test('one coordinator retries only until producer appears',async()=>{
  let calls=0, waits=0;
  const f=fixture({list:()=>++calls===1?[]:[{id:123,path:'.github/workflows/portable-next.yml',head_sha:head,
    head_repository:{full_name:'owner/repo'},event:'pull_request',pull_requests:[{number:7}],status:'completed',conclusion:'success'}],
    wait:async()=>{waits++}});
  assert.equal((await findProducer(f)).run,'123'); assert.equal(waits,1);
});
