param([Parameter(Mandatory)][string]$Backup)
$ErrorActionPreference='Stop'
$root=Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$names=@('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')
try {
 New-Item -ItemType Directory -Path $root | Out-Null
 foreach($name in $names) { Copy-Item (Join-Path $Backup $name) $root }
 foreach($name in $names) {
  try {
   Set-Content (Join-Path $root $name) 'simulated partial publication'
   throw 'injected failure'
  } catch {
   foreach($file in $names) { Copy-Item (Join-Path $Backup $file) $root -Force }
  }
  foreach($file in $names) {
   if ((Get-FileHash (Join-Path $root $file)).Hash -ne (Get-FileHash (Join-Path $Backup $file)).Hash) { throw 'Rollback mismatch' }
  }
 }
 Write-Output 'Local rollback fixture PASS; no network writes'
} finally { Remove-Item $root -Recurse -Force }
