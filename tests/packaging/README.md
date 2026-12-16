# NSIS acceptance harness

Requires PowerShell 7. Dry-run is default and emits one machine-readable JSON result with `status: NOT RUN`; exit code 0 is not installation acceptance. Supply an actual installer, independently obtained SHA-256, relative smoke executable and uninstaller paths, and an absolute user-data directory.

Example:
```powershell
pwsh -NoProfile -File ./tests/packaging/nsis_acceptance.ps1 `
  -Installer "C:\artifacts\drmLLMstudio Setup.exe" `
  -ExpectedSha256 "<64-hex-sha256>" `
  -SmokeExecutable "drmLLMstudio.exe" `
  -Uninstaller "uninstall.exe" `
  -UserData "$env:APPDATA\drmLLMstudio"
```

Execute only in a disposable Windows VM with no host shares or production credentials. Add `-Execute -DisposableVmConfirmed` only after independently establishing the disposable VM. This flag is operator attestation, not technical VM or host-share detection. NSIS `/D` is a convention, not a sandbox.

The harness uses .NET ProcessStartInfo.ArgumentList (no shell command string), bounded 120-second process waits, process-tree termination on timeout, separate stdout/stderr logs, installer SHA verification, a unique retained temp root, and a user-data snapshot that rejects reparse points. It checks install, a smoke executable, uninstaller exit, install-target removal, and user-data preservation. It does not certify registry, ACL, timestamps, external side effects or complete uninstall. Windows VM execution remains NOT RUN until actually performed.

The smoke executable must implement `--smoke-test` and exit zero; this contract is not verified for drmLLMstudio. The CI harness tests run dry-run only and never execute an installer.
