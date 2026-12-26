param([Parameter(Mandatory=$true)][string]$Evidence,[Parameter(Mandatory=$true)][string]$BuilderOutput)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath($Evidence)
New-Item -ItemType Directory -Path $root | Out-Null
Copy-Item (Join-Path $BuilderOutput 'drmbuildmanager.exe') $root
Copy-Item (Join-Path $BuilderOutput 'profiles') $root -Recurse
$pin=Get-Content tools/modular/studio-preview-745.json -Raw | ConvertFrom-Json
$workspace=Join-Path $env:RUNNER_TEMP 'studio-modular-745'
git clone --filter=blob:none --no-checkout "https://github.com/$($pin.repository).git" $workspace
if ($LASTEXITCODE) { throw 'Modular Studio clone failed' }
git -C $workspace fetch origin $pin.sourceSha
if ($LASTEXITCODE) { throw 'Modular Studio pinned source fetch failed' }
git -C $workspace checkout --detach $pin.sourceSha
if ($LASTEXITCODE -or (& git -C $workspace rev-parse HEAD).Trim() -ne $pin.sourceSha) { throw 'Modular Studio pinned checkout failed' }
$oldWorkspace=$env:DBM_CI_GUI_WORKSPACE
$oldEvidence=$env:DBM_CI_GUI_EVIDENCE
try {
  $env:DBM_CI_GUI_WORKSPACE=$workspace
  $env:DBM_CI_GUI_EVIDENCE=Join-Path $root 'modular-gui.json'
  & "$PSScriptRoot/capture-window.ps1" -Exe (Join-Path $root 'drmbuildmanager.exe') -Evidence $root
  $gui=Get-Content $env:DBM_CI_GUI_EVIDENCE -Raw | ConvertFrom-Json
  if (!$gui.pass -or $gui.profile.id -ne 'drmllmstudio-modular-745' -or !(Test-Path (Join-Path $root 'modular-native-launch.json'))) { throw 'Modular GUI and native launch acceptance failed' }
  if (& git -C $workspace status --porcelain) { throw 'Modular import modified source checkout' }
} finally {
  $env:DBM_CI_GUI_WORKSPACE=$oldWorkspace
  $env:DBM_CI_GUI_EVIDENCE=$oldEvidence
}
