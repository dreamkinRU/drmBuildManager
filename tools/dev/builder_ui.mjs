// Визуальный DEV для Builder. Код из рабочей копии не исполняется.
import { lstatSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { Script } from 'node:vm';
import { randomBytes } from 'node:crypto';

function regular(path, directory) {
  const stat = lstatSync(path);
  if (directory ? !stat.isDirectory() : !stat.isFile() || stat.nlink !== 1 || stat.size > 2 ** 21)
    throw Error('Недопустимый путь или размер файла');
}

function read(dir, name) {
  const path = join(dir, name);
  regular(path, false);
  return readFileSync(path, 'utf8');
}

function refresh(root, previous) {
  for (let dir = root; ; dir = dirname(dir)) {
    regular(dir, true);
    if (dirname(dir) === dir) break;
  }
  const marker = read(root, 'ready.json');
  const { project, branch, origin, sha, state, configSha256 } = JSON.parse(marker);
  if (project !== 'drmBuildManager' || origin !== 'https://github.com/dreamkinRU/drmBuildManager.git' ||
      state !== 'ready' || typeof sha !== 'string' || !/^[a-f0-9]{40}$/.test(sha) ||
      typeof configSha256 !== 'string' || !/^[a-f0-9]{64}$/.test(configSha256) ||
      typeof branch !== 'string' || !/^(develop|feature\/[a-zA-Z0-9][\w./-]*)$/.test(branch) ||
      branch.includes('..') || branch.endsWith('.') ||
      branch.split('/').some(part => !part || part.startsWith('.') || part.endsWith('.lock')) ||
      (previous && (branch !== previous.branch || configSha256 !== previous.configSha256))) throw Error('Нет готового снимка');
  if (previous?.sha === sha) return previous;
  let dir = root;
  for (const part of ['source', 'portable-next', 'ui']) {
    dir = join(dir, part);
    regular(dir, true);
  }
  const html = read(dir, 'index.html');
  const css = read(dir, 'style.css');
  const js = read(dir, 'app.js');
  const style = /<link rel="stylesheet" href="style\.css"\s*\/?>/i;
  const script = /<script defer src="dev-runtime\.js"><\/script>/i;
  if (!style.test(html) || !script.test(html) || !/<main\b/i.test(html) || !/<\/html>/i.test(html) ||
      !css.trim() || !js.trim() || /<\/style/i.test(css)) throw Error('Неполный макет');
  new Script(js, { filename: 'app.js' }); // Только разбор синтаксиса.
  if (marker !== read(root, 'ready.json')) throw Error('Снимок обновляется');
  return { sha, branch, configSha256, html: html.replace(script, '').replace(style, () => '<style>' + css + '</style>') };
}

function shell(nonce) {
  return `<!doctype html><html lang="ru"><meta charset="utf-8"><title>DEV · Builder</title>
<style>body{margin:0;background:#111723;color:#eef3fc;font:14px "Segoe UI",sans-serif}
header{height:36px;line-height:36px;padding:0 12px;white-space:nowrap;overflow:hidden}
b{color:#43caa1}span{color:#d0def5}iframe{display:block;width:100%;height:calc(100vh - 36px);border:0}</style>
<header><b>DEV · Builder</b> · Только макет, команды отключены · <span role="status">Ожидание сессии…</span></header>
<iframe sandbox title="Статический макет Builder"></iframe>
<script nonce="${nonce}">
let shown;
async function poll() {
  const status = document.querySelector('span');
  try {
    const {sha, branch, stale} = await (await fetch('/revision')).json();
    if (sha && shown !== sha) {
      document.querySelector('iframe').src = '/frame';
      shown = sha;
    }
    status.textContent = sha ? branch + ' · ' + sha.slice(0,12) + (stale ? ' · Обновление приостановлено' : '')
      : 'Нет готового снимка. Проверьте сессию DEV';
  } catch { status.textContent = 'Соединение прервано'; }
  setTimeout(poll, 1000);
}
poll();
</script></html>`;
}

export function start(session) {
  const root = resolve(session);
  let snapshot;
  const server = createServer((req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Referrer-Policy', 'no-referrer');
    if (req.method !== 'GET' || req.headers.host !== '127.0.0.1:' + server.address().port) {
      res.writeHead(403).end();
      return;
    }
    if (req.url === '/revision') {
      let stale = false;
      try { snapshot = refresh(root, snapshot); } catch { stale = true; }
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ sha: snapshot?.sha, branch: snapshot?.branch, stale }));
      return;
    }
    const csp = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; ";
    if (req.url === '/frame' && snapshot) {
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8',
        'Content-Security-Policy': csp + "sandbox; frame-ancestors 'self'" });
      res.end(snapshot.html);
    } else if (req.url === '/') {
      const nonce = randomBytes(18).toString('base64');
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8',
        'Content-Security-Policy': csp + `script-src 'nonce-${nonce}'; frame-src 'self'; connect-src 'self'; frame-ancestors 'none'` });
      res.end(shell(nonce));
    } else res.writeHead(404).end();
  });
  return server.listen(0, '127.0.0.1');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 4 || process.argv[2] !== '--session' || !process.argv[3])
    throw Error('Использование: node tools/dev/builder_ui.mjs --session <папка сессии>');
  const server = start(process.argv[3]);
  server.once('listening', () => console.log('DEV · Только макет Builder · http://127.0.0.1:' + server.address().port + '/'));
}
