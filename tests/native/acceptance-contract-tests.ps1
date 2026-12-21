$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$repoRoot=(Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$acceptance=Join-Path $repoRoot 'tests/native/five-gate-acceptance.ps1'
$prepare=Join-Path $repoRoot 'tests/native/prepare-studio.ps1'
$root=Join-Path ([IO.Path]::GetTempPath()) ('dbm-acceptance-'+[guid]::NewGuid().ToString())
$evidence=Join-Path $root 'evidence'
$workspace=Join-Path $root 'workspace'

function Test-Contract([bool]$Condition,[string]$Message) {
  if(!$Condition){throw $Message}
}
function New-FixtureFile([string]$Path,[int]$Size) {
  $bytes=[byte[]]::new($Size)
  [IO.File]::WriteAllBytes($Path,$bytes)
}
function Save-FixtureJson([string]$Path,$Value) {
  $Value | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $Path -Encoding UTF8
}
function Read-AcceptanceReport {
  Get-Content (Join-Path $evidence 'five-gate-acceptance.json') -Raw | ConvertFrom-Json
}
function Invoke-RestMethod {
  param($Uri,$Headers,$TimeoutSec)
  throw 'Network access is forbidden during builder acceptance tests'
}

try {
  $acceptanceText=Get-Content -LiteralPath $acceptance -Raw
  $prepareText=Get-Content -LiteralPath $prepare -Raw
  Test-Contract ($acceptanceText -notmatch 'Invoke-RestMethod|api\.github\.com') 'Acceptance still depends on an external API'
  Test-Contract ($prepareText -notmatch 'refs/pull/[0-9]+|api\.github\.com') 'Pinned fetch still depends on an external PR number'

  New-Item -ItemType Directory -Force -Path $evidence,$workspace | Out-Null
  & git -C $workspace init --quiet
  if($LASTEXITCODE){throw 'git init failed'}
  & git -C $workspace config user.email 'builder-tests@localhost'
  if($LASTEXITCODE){throw 'git config email failed'}
  & git -C $workspace config user.name 'Builder Tests'
  if($LASTEXITCODE){throw 'git config name failed'}
  New-FixtureFile (Join-Path $workspace 'fixture.txt') 7
  & git -C $workspace add -- fixture.txt
  if($LASTEXITCODE){throw 'git add failed'}
  & git -C $workspace commit --quiet -m 'fixture'
  if($LASTEXITCODE){throw 'git commit failed'}
  $sha=(& git -C $workspace rev-parse HEAD).Trim()
  if($LASTEXITCODE){throw 'git rev-parse failed'}
  Test-Contract ($sha -match '^[0-9a-f]{40}$') 'Invalid fixture SHA'

  $profileDir=Join-Path $evidence 'profiles/drmllmstudio'
  New-Item -ItemType Directory -Force -Path $profileDir | Out-Null
  Save-FixtureJson -Path (Join-Path $profileDir 'profile.json') -Value @{sourceSha=$sha}
  $guiPath=Join-Path $evidence 'studio-acceptance.json'
  $gui=@{pass=$true;status='Готово';progress='100%';profile=@{id='drmllmstudio';sha=$sha};liveLog=$true;buildScreen=$true;elapsedVisible=$true;events=@('Результат: fixture.exe','Запущен fixture.exe')}
  Save-FixtureJson -Path $guiPath -Value $gui

  $builder=Join-Path $evidence 'drmbuildmanager.exe'
  New-FixtureFile $builder 4
  $builderHash=(Get-FileHash -LiteralPath $builder -Algorithm SHA256).Hash
  Save-FixtureJson -Path (Join-Path $evidence 'evidence.json') -Value @{sha256=$builderHash}

  $release=Join-Path $workspace 'apps/desktop/src-tauri/target/release'
  $worker=Join-Path $workspace 'apps/desktop/src-tauri/binaries'
  New-Item -ItemType Directory -Force -Path $release,$worker | Out-Null
  New-FixtureFile (Join-Path $release 'drmLLMstudio.exe') 100001
  New-FixtureFile (Join-Path $worker 'drm-stdio-local-worker-x86_64-pc-windows-msvc.exe') 100001
  Copy-Item (Join-Path $worker 'drm-stdio-local-worker-x86_64-pc-windows-msvc.exe') (Join-Path $release 'drm-stdio-local-worker.exe')

  & $acceptance -Evidence $evidence -Workspace $workspace
  $report=Read-AcceptanceReport
  Test-Contract ($report.gate_result -eq 'PASS') 'Valid deterministic evidence was rejected'
  Test-Contract ($report.gates.Count -eq 5) 'Expected five acceptance gates'
  Test-Contract ($report.builderSha256 -eq $builderHash) 'Builder SHA256 was not recorded'
  Test-Contract ($report.PSObject.Properties.Name -notcontains 'remoteStudioSha') 'External HEAD data is still recorded'
  $manifest=Get-Content (Join-Path $evidence 'studio-delivery/manifest.json') -Raw | ConvertFrom-Json
  Test-Contract ($manifest.builderSha256 -eq $builderHash) 'Delivery manifest is not bound to the builder hash'
  Test-Contract (Test-Path (Join-Path $evidence 'studio-delivery/drm-stdio-local-worker.exe')) 'Portable runtime worker is not staged under the correct filename'
  New-FixtureFile (Join-Path $release 'drm-stdio-local-worker.exe') 100002
  $rejected=$false
  try { & $acceptance -Evidence $evidence -Workspace $workspace } catch { $rejected=$true }
  Test-Contract $rejected 'Mismatched runtime worker accepted'
  $report=Read-AcceptanceReport
  Test-Contract ($report.failure -like '*Runtime worker differs*') 'Runtime worker rejection did not occur at G5'
  Copy-Item (Join-Path $worker 'drm-stdio-local-worker-x86_64-pc-windows-msvc.exe') (Join-Path $release 'drm-stdio-local-worker.exe') -Force


  New-FixtureFile $builder 5
  $rejected=$false
  try { & $acceptance -Evidence $evidence -Workspace $workspace } catch { $rejected=$true }
  Test-Contract $rejected 'Modified builder executable was accepted'
  $report=Read-AcceptanceReport
  Test-Contract ($report.failure -like '*Builder checksum mismatch*') 'Builder hash rejection did not fail at G5'

  New-FixtureFile $builder 4
  $gui.events=@('Результат: fixture.exe')
  Save-FixtureJson -Path $guiPath -Value $gui
  $rejected=$false
  try { & $acceptance -Evidence $evidence -Workspace $workspace } catch { $rejected=$true }
  Test-Contract $rejected 'Missing native launch evidence was accepted'
  $report=Read-AcceptanceReport
  Test-Contract ($report.failure -like '*No native Studio launch event*') 'Launch rejection did not fail at G5'
} finally {
  Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Output 'Deterministic acceptance contracts: PASS (valid evidence, builder and worker hash rejection, launch rejection, no external HEAD)'
exit 0
