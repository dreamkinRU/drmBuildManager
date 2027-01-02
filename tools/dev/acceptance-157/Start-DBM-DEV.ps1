$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$exe=Join-Path $root 'drmbuildmanager.exe'
$receipt=Get-Content -LiteralPath (Join-Path $root 'receipt.json') -Raw | ConvertFrom-Json
if ($receipt.source -ne '3d152428f0d934445e65d7eff5a8672ebf325136' -or $receipt.profile -ne 'live-dev' -or $receipt.publication -ne 'NOT_RUN') { throw 'Unexpected DEV receipt' }
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $receipt.exeSha256) { throw 'EXE SHA-256 mismatch' }
$state=Join-Path $root 'test-state'
function New-OrdinaryDirectory([string]$path) {
    if (!(Test-Path -LiteralPath $path)) { New-Item -ItemType Directory -Path $path | Out-Null }
    $item=Get-Item -LiteralPath $path -Force
    if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Unsafe test path: $path" }
}
New-OrdinaryDirectory $state
foreach ($dir in @('config','webview','sessions')) { New-OrdinaryDirectory (Join-Path $state $dir) }
$env:DBM_CONFIG_DIR=Join-Path $state 'config'
$env:WEBVIEW2_USER_DATA_FOLDER=Join-Path $state 'webview'
$env:DBM_DEV_ROOT=Join-Path $state 'sessions'
$env:DBM_OFFLINE='1'
foreach ($name in @('DBM_DEV_SESSION','DBM_DEV_STABLE_EXE','DBM_DEV_STABLE_CONFIG','DBM_DEV_HEALTH_FILE','DBM_DEV_HEALTH_ROOT','DBM_UPDATE_HEALTH_FILE','DBM_CI_CAPTURE','DBM_CI_GUI_WORKSPACE','DBM_CI_UPDATE_RECOVERY_ROOT')) { Remove-Item "Env:$name" -ErrorAction SilentlyContinue }
Start-Process -FilePath $exe -WorkingDirectory $root
Write-Host "DEV candidate started in $root. Do not copy this EXE over your installed Builder."
