import { test } from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { get } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { cpSync, linkSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { start } from './builder_ui.mjs';

const ready = {
  project: 'drmBuildManager', origin: 'https://github.com/dreamkinRU/drmBuildManager.git',
  branch: 'develop', state: 'ready', sha: 'a'.repeat(40), configSha256: 'b'.repeat(64),
};

async function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'builder-view-'));
  const dir = join(root, 'source', 'portable-next', 'ui');
  cpSync(new URL('../../portable-next/ui/', import.meta.url), dir, { recursive: true });
  const publish = patch => writeFileSync(join(root, 'ready.json'), JSON.stringify({ ...ready, ...patch }));
  publish({});
  const server = start(root);
  t.after(() => {
    server.close();
    rmSync(root, { force: true, recursive: true });
  });
  await once(server, 'listening');
  assert.equal(server.address().address, '127.0.0.1');
  const url = 'http://127.0.0.1:' + server.address().port;
  const revision = async () => (await fetch(url + '/revision')).json();
  return { root, dir, publish, url, revision };
}

test('Виден макет, CSP и sandbox изолируют его от команд и сети', async t => {
  const { url, revision, dir } = await fixture(t);
  writeFileSync(join(dir, 'app.js'), 'throw Error("Этот код не должен исполняться");');
  assert.equal((await revision()).sha, ready.sha);
  assert.match(await (await fetch(url)).text(), /<iframe sandbox/);
  const frame = await fetch(url + '/frame');
  assert.match(frame.headers.get('content-security-policy'), /default-src 'none'.*sandbox/);
  const html = await frame.text();
  assert.match(html, /id="topBuild"/);
  assert.match(html, /<style>/);
  assert.doesNotMatch(html, /src="app.js"|Этот код/);
  for (const path of ['/app.js', '/ready.json', '/source/.git/config', '/..%2Fready.json'])
    assert.equal((await fetch(url + path)).status, 404);
  const [response] = await once(get(url, { headers: { Host: 'bad.example' } }), 'response');
  assert.equal(response.statusCode, 403);
  response.resume();
});

test('Отказ при смене источника, ошибке JS и прерванном обновлении сохраняет снимок', async t => {
  const { publish, dir, revision, url } = await fixture(t);
  const sha = 'd'.repeat(40);
  publish({ state: 'updating' });
  assert.equal((await revision()).stale, true);
  assert.equal((await fetch(url + '/frame')).status, 404);
  publish({});
  assert.equal((await revision()).stale, false);
  for (const patch of [{ origin: 'wrong' }, { branch: 'feature/test' }, { sha: 'x' }, { project: 'drmLLMstudio' }]) {
    publish({ sha, ...patch });
    assert.deepEqual(await revision(), { sha: ready.sha, branch: ready.branch, stale: true });
  }
  writeFileSync(join(dir, 'app.js'), 'let = {');
  publish({ sha });
  assert.equal((await revision()).stale, true);
  assert.match(await (await fetch(url + '/frame')).text(), /id="topBuild"/);
  writeFileSync(join(dir, 'app.js'), 'const a = 1;');
  assert.equal((await revision()).sha, sha);
});

test('Нельзя прочитать файл за пределами макета по жёсткой ссылке', async t => {
  const { dir, root, revision } = await fixture(t);
  const css = join(dir, 'style.css');
  rmSync(css);
  linkSync(join(root, 'ready.json'), css);
  assert.deepEqual(await revision(), { stale: true });
});
