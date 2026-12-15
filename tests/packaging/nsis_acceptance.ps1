#Requires -Version 5.1
[CmdletBinding()]
param(
 [Parameter(Mandatory)][string]$Installer,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSha256,
 [Parameter(Mandatory)][string]$SmokeExecutable,
 [Parameter(Mandatory)][string]$Uninstaller,
 [Parameter(Mandatory)][string]$UserData,
 [switch]$Execute,
 [switch]$DisposableVmConfirmed
)
$ErrorActionPreference = 'Stop'
function Snapshot([string]$Path) {
 if (!(Test-Path -LiteralPath $Path)) { return 'ABSENT' }
 $root = Get-Item -LiteralPath $Path -Force
 if (!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid data root' }
 $rows = @('PRESENT')
 $pending = New-Object 'System.Collections.Generic.Queue[string]'
 $pending.Enqueue($root.FullName)
 while ($pending.Count) {
  foreach ($item in (Get-ChildItem -LiteralPath ($pending.Dequeue()) -Force | Sort-Object Name)) {
   if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse point in data tree' }
   $relative = $item.FullName.Substring($root.FullName.Length)
   if ($item.PSIsContainer) { $rows += "D:$relative"; $pending.Enqueue($item.FullName) }
   else { $rows += "F:${relative}:$((Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash)" }
  }
 }
 return ($rows | Sort-Object | ConvertTo-Json -Compress)
}
function ChildPath([string]$Root,[string]$Relative) {
 if ([IO.Path]::IsPathRooted($Relative) -or $Relative -match '(^|[\\/])\.\.([\\/]|$)|:') { throw 'Unsafe relative path' }
 $p = [IO.Path]::GetFullPath((Join-Path $Root $Relative))
 if (!$p.StartsWith($Root + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Path escapes root' }
 return $p
}
function Invoke-Checked([string]$File,[string]$Arguments,[string]$Stage) {
 if (!(Test-Path -LiteralPath $File -PathType Leaf)) { throw "Missing executable: $File" }
 $p = Start-Process -FilePath $File -ArgumentList $Arguments -PassThru -RedirectStandardOutput (Join-Path $logs "$Stage.out") -RedirectStandardError (Join-Path $logs "$Stage.err")
 if (!$p.WaitForExit(120000)) { & taskkill.exe /PID $p.Id /T /F | Out-Null; throw "$Stage timeout" }
 Add-Content -LiteralPath $journal -Value "$Stage exit=$($p.ExitCode)"
 if ($p.ExitCode -ne 0) { throw "$Stage failed" }
}
try {
 $source = (Get-Item -LiteralPath $Installer).FullName
 if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Installer is not a file' }
 $hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
 if ($hash -ne $ExpectedSha256) { throw 'Installer hash mismatch' }
 $root = Join-Path ([IO.Path]::GetTempPath()) ('dbm-nsis-' + [guid]::NewGuid().ToString('N'))
 $target = Join-Path $root 'install'
 $smoke = ChildPath $target $SmokeExecutable
 $remove = ChildPath $target $Uninstaller
 if (!$Execute) { Write-Output "NOT RUN: verified SHA256=$hash; planned target=$target"; exit 0 }
 if (!$DisposableVmConfirmed) { throw 'Execution requires disposable Windows VM confirmation' }
 $before = Snapshot $UserData
 $logs = Join-Path $root 'logs'
 New-Item -ItemType Directory -Path $logs | Out-Null
 $journal = Join-Path $logs 'journal.txt'
 Set-Content -LiteralPath (Join-Path $root '.dbm-owned') -Value $root
 Set-Content -LiteralPath $journal -Value "SHA256=$hash"
 $copy = Join-Path $root 'installer.exe'
 Copy-Item -LiteralPath $source -Destination $copy
 if ((Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash -ne $hash) { throw 'Staged hash mismatch' }
 try {
  Invoke-Checked $copy "/S /D=$target" 'install'
  Invoke-Checked $smoke '--smoke-test' 'smoke'
 } finally {
  if (Test-Path -LiteralPath $remove -PathType Leaf) { Invoke-Checked $remove '/S' 'uninstall' }
  else { throw 'Uninstaller missing' }
  if ((Snapshot $UserData) -cne $before) { throw 'User data changed' }
 }
 if (Test-Path -LiteralPath $smoke) { throw 'Installed executable remains' }
 Write-Output "PASS: configured assertions; logs=$logs"
 exit 0
} catch {
 Write-Error -ErrorAction Continue $_
 exit 1
}
