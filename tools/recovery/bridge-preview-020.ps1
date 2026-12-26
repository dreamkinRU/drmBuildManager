# Одноразовый внешний переход со старого updater; запускается только с проверенным payload Preview.
param(
    [Parameter(Mandatory=$true)][string]$Root,
    [Parameter(Mandatory=$true)][string]$Payload,
    [Parameter(Mandatory=$true)][string]$Baseline,
    [Parameter(Mandatory=$true)][int]$OwnerPid
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$Root=(Resolve-Path -LiteralPath $Root).Path
$Payload=(Resolve-Path -LiteralPath $Payload).Path
$Baseline=(Resolve-Path -LiteralPath $Baseline).Path
$exe=Join-Path $Root 'drmbuildmanager.exe'
$owner=Get-Process -Id $OwnerPid -ErrorAction Stop
if ($owner.Path -ne $exe) { throw 'Owner PID is not the selected Builder executable' }
foreach ($p in @(Get-Process -Name drmbuildmanager -ErrorAction SilentlyContinue)) {
    if (!$p.Path -or ($p.Path -eq $exe -and $p.Id -ne $OwnerPid)) { throw 'Close other Builder instances first' }
}
if (Get-ChildItem -LiteralPath $Root -Force -Directory -Filter '.app-update-*' | Select-Object -First 1) { throw 'Pending transaction: use verified rollback recovery before bridging' }
# Validate the original accepted 0.1.17 binary, never downgrade another installation.
& (Join-Path $PSScriptRoot '../../tests/packaging/verify-update-manifest.ps1') -Destination $Baseline
$old=Get-Content -LiteralPath (Join-Path $Baseline 'update.json') -Raw | ConvertFrom-Json
if ($old.version -ne '0.1.17' -or $old.sourceSha -ne '8e6ff48d8d40e3709f11034d03ced2406b50c1c3') { throw 'Unexpected historical baseline' }
$oldExe=@($old.files | Where-Object { $_.path -eq 'drmbuildmanager.exe' })[0]
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $oldExe.sha256) { throw 'Installed EXE differs from original 0.1.17 artifact' }
# Restrict this bridge to the published and accepted 0.1.20 bytes.
& (Join-Path $PSScriptRoot '../../tests/packaging/verify-update-manifest.ps1') -Destination $Payload
$m=Get-Content -LiteralPath (Join-Path $Payload 'update.json') -Raw | ConvertFrom-Json
if ($m.version -ne '0.1.20' -or $m.sourceSha -ne 'bfff775b863b550410a906ba5c217923a171f02f') { throw 'Unexpected Preview source/version' }
$expected=@{
    'drmbuildmanager.exe'='d634a043be1c8cd386e0001132f23337e213f14a4432094aa58b30cb74c15fd0'
    'profile-drmbuildmanager.json'='f11e7d65ba306ef9fffe45bb61310525c5a3c787e1ef82e874b88960a5f0aeda'
    'profile-drmllmstudio.json'='6223f31204a651bf1f92e835176e95ce6c83fd61c21a621a3669869161b2e60d'
}
foreach ($e in $m.files) {
    if ($expected[$e.asset] -ne $e.sha256) { throw "Unaccepted payload: $($e.asset)" }
}
# Reject links/junctions for the installation and the managed path components.
foreach ($rel in @('', 'profiles','profiles/drmbuildmanager','profiles/drmllmstudio','drmbuildmanager.exe','profiles/drmbuildmanager/profile.json','profiles/drmllmstudio/profile.json')) {
    $target=if ($rel) { Join-Path $Root $rel } else { $Root }
    if ((Test-Path -LiteralPath $target) -and ((Get-Item -LiteralPath $target -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Reparse point rejected: $target" }
}
$stage=Join-Path $Root ('.app-update-'+$PID+'-'+[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
$files=@()
$hashes=@{}
try {
    New-Item -ItemType Directory -Path $stage -ErrorAction Stop | Out-Null
    foreach ($e in $m.files) {
        $target=Join-Path $Root $e.path
        if ((Test-Path -LiteralPath $target -PathType Leaf) -and (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -eq $e.sha256) { continue }
        $dest=Join-Path (Join-Path $stage 'new') $e.path
        New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
        Copy-Item -LiteralPath (Join-Path $Payload $e.asset) -Destination $dest
        if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $e.sha256) { throw 'Staged hash mismatch' }
        $files+= $e.path
        $hashes[$e.path]=$e.sha256
    }
    if (!$files.Count) { throw 'All Preview files already installed' }
} catch {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    throw
}
$env:DBM_UPDATE_ROOT=$Root
$env:DBM_UPDATE_STAGE=$stage
$env:DBM_UPDATE_MODE='install'
$env:DBM_UPDATE_PID=[string]$OwnerPid
$env:DBM_UPDATE_FILES=$files -join ';'
$env:DBM_UPDATE_HASHES=ConvertTo-Json -InputObject $hashes -Compress
Write-Output 'Preview verified and staged; close the selected Builder normally to complete the bridge.'
& (Join-Path $PSScriptRoot '../../portable-next/src/app_update_helper.ps1')
