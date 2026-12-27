import path from 'node:path';

// Never let a previous Windows GUI fixture activate autorun, change the
// Portable configuration directory, or inject update/recovery controls.
// Windows environment keys are case-insensitive; do not mutate process.env.
export function updateTestEnvironment(parent, root, {rollback = false} = {}) {
  const clean = Object.fromEntries(Object.entries(parent).filter(([key]) => {
    const name = key.toUpperCase();
    return !name.startsWith('DBM_') &&
      name !== 'PSMODULEPATH' && name !== 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS';
  }));
  function envValue(name, fallback) {
    return Object.entries(parent).find(([key]) => key.toUpperCase() === name)?.[1] || fallback;
  }
  // Match Explorer / Windows PowerShell 5.1, not the inherited pwsh 7 module path.
  const systemRoot = envValue('SYSTEMROOT', 'C:\\Windows');
  const programFiles = envValue('PROGRAMFILES', 'C:\\Program Files');
  clean.PSModulePath = [
    path.win32.join(systemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'Modules'),
    path.win32.join(programFiles, 'WindowsPowerShell', 'Modules')
  ].join(';');
  clean.DBM_CONFIG_DIR = root;
  clean.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility';
  if (rollback) clean.DBM_UPDATE_MODE = 'rollback';
  return clean;
}
