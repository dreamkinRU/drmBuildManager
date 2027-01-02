const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const source = fs.readFileSync(path.join(__dirname,'../../portable-next/ui/app.js'),'utf8').replace(/\r\n/g,'\n');
const start = source.indexOf('const doctorRecoveryGuidance=');
const endMarker = "$('doctorRefresh').onclick=refreshEnvironmentDoctor;";
const end = source.indexOf(endMarker,start);
assert.ok(start>=0&&end>start,'Doctor UI must be present');
const doctorSource = source.slice(start,end+endMarker.length);

function harness(checks) {
  const copied=[];
  const identity={version:'0.1.42',path:'builder.exe',sha256:'a'.repeat(64),devSession:true,channel:'UNKNOWN'};
  const nodes = new Map();
  class Element {
    constructor(){this.textContent='';this.disabled=false;this.children=[];}
    replaceChildren(...children){this.children=children;}
    append(...children){this.children.push(...children);}
  }
  const $=id=>{if(!nodes.has(id))nodes.set(id,new Element());return nodes.get(id);};
  const document={createElement:()=>new Element()};
  const context=vm.createContext({
    $,document,console,
    navigator:{clipboard:{writeText:async value=>{copied.push(value);}}},
    invoke:async name=>{if(name==='builder_self_diagnostics')return identity;assert.equal(name,'doctor');return checks;}
  });
  vm.runInContext(doctorSource,context);
  return {nodes,copied,run:()=>vm.runInContext('refreshEnvironmentDoctor()',context)};
}

function rendered(h) {
  return h.nodes.get('doctorChecks').children.slice(1).map(item=>({
    heading:item.children[0].textContent,
    description:item.children[1].textContent
  }));
}

test('Doctor renders precise statuses and does not call failed NSIS optional',async()=>{
  const h=harness([
    {tool:'nsis',status:'ERROR',detail:'makensis: exit 7',version:null,path:null},
    {tool:'git',status:'TIMEOUT',detail:'git: timeout',version:null,path:null},
    {tool:'python',status:'MISSING',detail:'python: missing',version:null,path:null},
    {tool:'node',status:'OK',version:'v22',detail:'',path:null}
  ]);
  await h.run();
  const rows=rendered(h);
  assert.match(rows[0].heading,/ошибка проверки/);
  assert.doesNotMatch(rows[0].heading,/не требуется для Portable/);
  assert.match(rows[0].description,/makensis: exit 7/);
  assert.doesNotMatch(rows[0].description,/Не требуется для Portable-only/);
  assert.match(rows[1].heading,/превышено время ожидания/);
  assert.match(rows[2].heading,/не найден/);
  assert.match(rows[3].heading,/OK/);
  assert.match(h.nodes.get('doctorSummary').textContent,/4 инструментов проверено; 3 требуют внимания/);
  assert.equal(h.nodes.get('doctorRefresh').disabled,false);
});

test('Missing NSIS remains optional while other failures require attention',async()=>{
  const h=harness([
    {tool:'nsis',status:'MISSING',detail:'makensis: missing',version:null,path:null},
    {tool:'git',status:'ERROR',detail:'git: failed',version:null,path:null}
  ]);
  await h.run();
  const rows=rendered(h);
  assert.match(rows[0].heading,/не требуется для Portable/);
  assert.match(rows[0].description,/Не требуется для Portable-only/);
  assert.match(rows[1].heading,/ошибка проверки/);
  assert.match(h.nodes.get('doctorSummary').textContent,/2 инструментов проверено; 1 требуют внимания/);
});

test('NSIS timeout keeps its error visible without optional guidance',async()=>{
  const h=harness([
    {tool:'nsis',status:'TIMEOUT',detail:'makensis: timeout',version:null,path:null}
  ]);
  await h.run();
  const row=rendered(h)[0];
  assert.match(row.heading,/превышено время ожидания/);
  assert.doesNotMatch(row.heading,/не требуется для Portable/);
  assert.match(row.description,/makensis: timeout/);
  assert.doesNotMatch(row.description,/Не требуется для Portable-only/);
  assert.match(h.nodes.get('doctorSummary').textContent,/1 инструментов проверено; 1 требуют внимания/);
});

test('Diagnostic export preserves unknown channel and untested acceptance',async()=>{
  const h=harness([{tool:'git',status:'OK'}]);
  await h.run();
  const button=h.nodes.get('doctorChecks').children[0].children[2];
  assert.equal(button.disabled,false);
  await button.onclick();
  const report=JSON.parse(h.copied[0]);
  assert.equal(report.builderDiagnostics.channel,'UNKNOWN');
  assert.equal(report.builderDiagnostics.sha256,'a'.repeat(64));
  assert.equal(report.smartFast,'NOT_RUN');
  assert.equal(report.physicalAcceptance,'NOT_RUN');
  assert.equal(report.tools[0].tool,'git');
});
