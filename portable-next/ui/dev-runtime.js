const DBMDevRuntime = (() => {
  const pendingKey = 'dbm.dev.pending.v1';
  const lastGoodKey = 'dbm.dev.last-good.v1';

  function readStorage(window, key) {
    try { return window.sessionStorage.getItem(key); } catch { return null; }
  }

  function writeStorage(window, key, value) {
    try {
      if (value === null) window.sessionStorage.removeItem(key);
      else window.sessionStorage.setItem(key, value);
    } catch {}
  }

  function validateBundle(bundle, expectedSha) {
    if (!bundle || bundle.schemaVersion !== 1 || bundle.project !== 'drmBuildManager' ||
        !/^[a-f0-9]{40}$/.test(bundle.sha) || bundle.sha !== (expectedSha || bundle.sha) ||
        typeof bundle.html !== 'string' || typeof bundle.css !== 'string' || typeof bundle.javascript !== 'string' ||
        bundle.html.length > 2 ** 21 || bundle.css.length > 2 ** 21 || bundle.javascript.length > 2 ** 21 ||
        !bundle.html.includes('id="devPanel"') || !bundle.html.includes('id="devLiveStyle"') ||
        !bundle.javascript.includes('async function pollDev') || !bundle.javascript.includes('dev_frontend_bundle')) {
      throw new Error('DEV bundle не прошёл проверку runtime contract');
    }
    return bundle;
  }

  function parseBundle(window, key, expectedSha) {
    const raw = readStorage(window, key);
    if (!raw) return null;
    try { return validateBundle(JSON.parse(raw), expectedSha); } catch { return null; }
  }

  function banner(window, message) {
    const document = window.document;
    const element = document.createElement('div');
    element.id = 'dbmDevRuntimeError';
    element.setAttribute('role', 'alert');
    element.style.cssText = 'position:fixed;right:12px;bottom:12px;z-index:99999;max-width:720px;padding:12px;background:#653b42;color:#fff;font:13px sans-serif;white-space:pre-wrap';
    element.textContent = message;
    document.body.appendChild(element);
  }

  function loadEmbedded(window) {
    const document = window.document;
    try { window.history.replaceState(null, '', window.location.pathname + window.location.hash); } catch {}
    const script = document.createElement('script');
    script.src = 'app.js';
    script.async = false;
    script.dataset.dbmEmbedded = 'true';
    document.body.appendChild(script);
  }

  async function applyBundle(window, bundle) {
    validateBundle(bundle, bundle.sha);
    const document = window.document;
    const parsed = new window.DOMParser().parseFromString(bundle.html, 'text/html');
    if (!parsed.head || !parsed.body) throw new Error('DEV HTML не содержит head/body');
    for (const script of parsed.querySelectorAll('script')) script.remove();
    // Keep the embedded stylesheet as a fallback under strict CSP.
    if (!parsed.querySelector('link[rel="stylesheet"][href="style.css"]')) {
      const link = parsed.createElement('link');
      link.rel = 'stylesheet';
      link.href = 'style.css';
      parsed.head.appendChild(link);
    }
    const sheet = new window.CSSStyleSheet();
    sheet.replaceSync(bundle.css);
    if (!sheet.cssRules.length) throw new Error('DEV CSS не содержит применимых правил');
    document.title = parsed.title;
    document.head.innerHTML = parsed.head.innerHTML;
    document.body.innerHTML = parsed.body.innerHTML;
    document.documentElement.lang = parsed.documentElement.lang || 'ru';
    document.adoptedStyleSheets = [sheet];
    // The injected app can start polling before the native call resolves.
    window.__DBM_DEV_RUNTIME_SHA__ = bundle.sha;
    try {
      await window.__TAURI__.core.invoke('dev_frontend_javascript', { expectedSha: bundle.sha });
    } catch (error) {
      delete window.__DBM_DEV_RUNTIME_SHA__;
      throw error;
    }
    writeStorage(window, lastGoodKey, JSON.stringify(bundle));
    writeStorage(window, pendingKey, null);
    return bundle;
  }

  async function recover(window, error) {
    const message = String(error && error.message || error);
    try { console.error('DEV runtime:', message); } catch {}
    const requested = new URLSearchParams(window.location.search).get('dev');
    window.__DBM_DEV_FAILED_SHA__ = requested || '';
    const lastGood = parseBundle(window, lastGoodKey, '');
    if (lastGood && lastGood.sha !== requested) {
      try {
        await applyBundle(window, lastGood);
        try { window.history.replaceState(null, '', '?dev=' + lastGood.sha); } catch {}
        banner(window, 'DEV bundle отклонён; восстановлена последняя рабочая frontend-ревизия.\n' + message);
        return;
      } catch {}
    }
    writeStorage(window, pendingKey, null);
    const suffix = /^[a-f0-9]{40}$/.test(requested) ? '?devFailed=' + requested : '';
    window.location.replace(window.location.pathname + suffix + window.location.hash);
  }

  async function start(window) {
    const expectedSha = new URLSearchParams(window.location.search).get('dev');
    if (!expectedSha) {
      const failed = new URLSearchParams(window.location.search).get('devFailed');
      if (/^[a-f0-9]{40}$/.test(failed)) window.__DBM_DEV_FAILED_SHA__ = failed;
      loadEmbedded(window);
      if (window.__DBM_DEV_FAILED_SHA__) {
        banner(window, 'Не удалось применить DEV ' + failed.slice(0, 12) + '. Загружен встроенный интерфейс Builder.');
      }
      return;
    }
    try {
      if (!/^[a-f0-9]{40}$/.test(expectedSha)) throw new Error('Некорректный DEV SHA');
      let bundle = parseBundle(window, pendingKey, expectedSha) || parseBundle(window, lastGoodKey, expectedSha);
      if (!bundle) {
        bundle = await window.__TAURI__.core.invoke('dev_frontend_bundle', { expectedSha });
        validateBundle(bundle, expectedSha);
      }
      await applyBundle(window, bundle);
    } catch (error) {
      await recover(window, error);
    }
  }

  return { pendingKey, lastGoodKey, validateBundle, applyBundle, loadEmbedded, start };
})();

if (typeof module !== 'undefined' && module.exports) module.exports = DBMDevRuntime;
if (typeof window !== 'undefined' && window.document) void DBMDevRuntime.start(window);
