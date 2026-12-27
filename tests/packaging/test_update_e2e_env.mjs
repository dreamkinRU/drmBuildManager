import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {updateTestEnvironment} from '../native/update-e2e-env.mjs';

const parent = Object.freeze({
  Path: 'C:\\Windows\\System32', SystemRoot: 'D:\\Windows', ProgramFiles: 'D:\\Program Files',
  CI: 'true', DBM_RUST: 'pinned', DBM_CI_GUI_WORKSPACE: 'previous-dirty-worktree',
  Dbm_Ci_Gui_Evidence: 'previous-evidence', DBM_CI_VERSION_CASE: 'true',
  DBM_CI_CAPTURE: 'previous-png', DBM_CI_UPDATE_RECOVERY_ROOT: 'previous-recovery',
  DBM_UPDATE_HEALTH_FILE: 'previous-ack', dbm_update_mode: 'rollback',
  dbm_config_dir: 'previous-config', DBM_PHASE: 'previous-phase',
  PSModulePath: 'pwsh-7', webview2_additional_browser_arguments: '--previous-flag'
});

test('Update fixture cannot inherit autorun, global config, recovery or a previous WebView flag', () => {
  const env = updateTestEnvironment(parent, 'isolated-root');
  assert.deepEqual(Object.keys(env).filter(k=>k.toUpperCase().startsWith('DBM_')), ['DBM_CONFIG_DIR']);
  assert.equal(env.DBM_CONFIG_DIR, 'isolated-root');
  assert.equal(env.CI, 'true');
  assert.equal(env.Path, parent.Path);
  assert.equal(env.PSModulePath, 'D:\\Windows\\System32\\WindowsPowerShell\\v1.0\\Modules;D:\\Program Files\\WindowsPowerShell\\Modules');
  assert.equal(env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS, '--force-renderer-accessibility');
  assert.equal(Object.keys(env).filter(k=>k.toUpperCase()==='WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS').length,1);
  assert.equal(parent.DBM_CI_GUI_WORKSPACE, 'previous-dirty-worktree');
});

test('Rollback injection is explicit and does not leak to subsequent scenarios', () => {
  const first = updateTestEnvironment(parent, 'first', {rollback:true});
  assert.equal(first.DBM_UPDATE_MODE, 'rollback');
  assert.equal(first.DBM_CONFIG_DIR, 'first');
  const second = updateTestEnvironment(first, 'second');
  assert.equal(second.DBM_CONFIG_DIR, 'second');
  assert.equal(second.DBM_UPDATE_MODE, undefined);
  assert.equal(first.DBM_CONFIG_DIR, 'first');
});

test('Both real update harnesses use the isolated environment for the Builder', () => {
  for (const name of ['preview-update-e2e.mjs','stable-update-e2e.mjs']) {
    const source = fs.readFileSync(new URL('../native/'+name, import.meta.url), 'utf8');
    assert.match(source, /const appEnv=updateTestEnvironment\(process\.env,root/);
    assert.match(source, /spawn\(exe,\[\],\{cwd:root,stdio:"ignore",env:appEnv\}\)/);
  }
});

test('Fast has deterministic checks and delivery requires the real discovery proof', () => {
  const fast = fs.readFileSync(new URL('../../.github/workflows/portable-next.yml', import.meta.url), 'utf8');
  const delivery = fs.readFileSync(new URL('../../.github/workflows/studio-production.yml', import.meta.url), 'utf8');
  assert.match(fast, /node --test tests\/packaging\/test_one_click_update_ui\.cjs tests\/packaging\/test_update_e2e_env\.mjs/);
  assert.doesNotMatch(fast, /one-click-discovery\.ps1|discovery-target|0\.1\.2[567]/);
  assert.match(delivery, /const required = \[[^\n]*'Test deterministic One Click Update and fixture isolation'[^\n]*'Test native build engine and process supervisor'[^\n]*'Test direct app update channel and helper contracts'/);
  assert.match(delivery, /node tests\/native\/preview-update-e2e\.mjs baseline-channel published-channel preview-update-evidence\.json stable-discovery/);
  assert.match(delivery, /!\$receipt\.explicitPreviewConsent -or !\$receipt\.explicitPreviewCancellation/);
});
