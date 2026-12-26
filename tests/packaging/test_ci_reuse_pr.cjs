'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const decide = require('./ci_reuse_pr.cjs');
const oldSha='a'.repeat(40),newSha='b'.repeat(40);
function fixture(o={}) {
  const run={id:123,path:'.github/workflows/local-modular.yml@refs/heads/topic',
    head_sha:oldSha,head_branch:'topic',head_repository:{full_name:'owner/repo'},
    pull_requests:[{number:46}],conclusion:'success',...(o.run||{})};
  return {
    github:{rest:{actions:{
      listWorkflowRunsForRepo:async()=>({data:{workflow_runs:[run]}}),
      listWorkflowRunArtifacts:async()=>({data:{artifacts:[{
        name:o.artifact||'local-modular-native-evidence',size_in_bytes:100,expired:false}]}}),
    }}},
    context:{eventName:'pull_request',repo:{owner:'owner',repo:'repo'},
      payload:{pull_request:{number:46,head:{sha:newSha,ref:'topic',repo:{full_name:'owner/repo'}}}}},
    exec:{getExecOutput:async(cmd,args)=>{
      if(args[0]==='merge-base') return {exitCode:o.notAncestor?1:0,stdout:''};
      if(args[0].endsWith('ci_native_impact.py')) return {exitCode:0,
        stdout:JSON.stringify({reuse:!o.inputChange,reason:'version-only'})};
      if(args[0]==='rev-parse') return {exitCode:0,stdout:'c'.repeat(40)};
      throw Error('Unexpected command');
    }},
    workflow:'.github/workflows/local-modular.yml',artifactKind:'native',
  };
}
test('green exact PR evidence is reused',async()=>assert.equal((await decide(fixture())).reuse,true));
test('product edits require native work',async()=>assert.equal((await decide(fixture({inputChange:true}))).reuse,false));
test('history rewrite fails closed',async()=>assert.equal((await decide(fixture({notAncestor:true}))).reuse,false));
test('cross-PR evidence is rejected',async()=>assert.equal((await decide(fixture({run:{pull_requests:[{number:99}]}}))).reuse,false));
test('cross-repo evidence is rejected',async()=>assert.equal((await decide(fixture({run:{head_repository:{full_name:'other/repo'}}}))).reuse,false));
test('wrong artifact rejected',async()=>assert.equal((await decide(fixture({artifact:'wrong'}))).reuse,false));
test('wrong workflow rejected',async()=>assert.equal((await decide(fixture({run:{path:'other.yml'}}))).reuse,false));
test('builder evidence verified by exact prior tree',async()=>{
  const f=fixture({run:{path:'.github/workflows/portable-next.yml'}});
  f.workflow='.github/workflows/portable-next.yml';f.artifactKind='builder';
  f.github.rest.actions.listWorkflowRunArtifacts=async({name})=>({data:{artifacts:[{name,size_in_bytes:10,expired:false}]}});
  assert.equal((await decide(f)).reuse,true);
});
test('dispatch cannot borrow prior evidence',async()=>{
  const f=fixture();f.context.eventName='workflow_dispatch';
  assert.equal((await decide(f)).reuse,false);
});
