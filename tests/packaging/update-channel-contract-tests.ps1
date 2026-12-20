$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$temp = Join-Path ([IO.Path]::GetTempPath()) ('dbm-update-contract-' + [guid]::NewGuid().ToString('N'))
$stagePortable = Join-Path $PSScriptRoot 'stage-portable.ps1'
$stageUpdate = Join-Path $PSScriptRoot 'stage-update.ps1'
$verifyUpdate = Join-Path $PSScriptRoot 'verify-update-manifest.ps1'
$helper = Join-Path $PSScriptRoot '../../portable-next/src/app_update_helper.ps1'
$downloader = Join-Path $PSScriptRoot '../../portable-next/src/app_update_download.ps1'
$sourceSha = ('a' * 40) -join ''
$files = 'drmbuildmanager.exe;profiles/drmbuildmanager/profile.json;profiles/drmllmstudio/profile.json'

function Assert-Contract([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}
function Assert-Rejected([scriptblock]$Operation, [string]$Message) {
    $rejected = $false
    try { & $Operation } catch { $rejected = $true }
    Assert-Contract $rejected $Message
}
function Set-HelperEnvironment([string]$Root, [string]$Stage) {
    $env:DBM_UPDATE_ROOT = $Root
    $env:DBM_UPDATE_STAGE = $Stage
    $env:DBM_UPDATE_PID = '999999'
    $env:DBM_UPDATE_FILES = $files
}
function Clear-HelperEnvironment {
    Remove-Item Env:DBM_UPDATE_ROOT -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_STAGE -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_PID -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_FILES -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_URL -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_PATH -ErrorAction SilentlyContinue
}
function New-HelperPayload([string]$Root, [string]$Stage, [string]$Marker) {
    New-Item -ItemType Directory -Force -Path $Root, (Join-Path $Root 'profiles/drmbuildmanager'), (Join-Path $Root 'profiles/drmllmstudio'), (Join-Path $Stage 'new/profiles/drmbuildmanager'), (Join-Path $Stage 'new/profiles/drmllmstudio') | Out-Null
    [IO.File]::WriteAllText((Join-Path $Root 'drmbuildmanager.exe'), "old-$Marker")
    [IO.File]::WriteAllText((Join-Path $Root 'profiles/drmbuildmanager/profile.json'), "old-self-$Marker")
    [IO.File]::WriteAllText((Join-Path $Root 'profiles/drmllmstudio/profile.json'), "old-studio-$Marker")
    [IO.File]::WriteAllText((Join-Path $Root 'settings.json'), "keep-$Marker")
    [IO.File]::WriteAllText((Join-Path $Stage 'new/drmbuildmanager.exe'), "new-$Marker")
    [IO.File]::WriteAllText((Join-Path $Stage 'new/profiles/drmbuildmanager/profile.json'), "new-self-$Marker")
    [IO.File]::WriteAllText((Join-Path $Stage 'new/profiles/drmllmstudio/profile.json'), "new-studio-$Marker")
}

try {
    $builderOutput = Join-Path $temp 'builder-output'
    $profilesRoot = Join-Path $temp 'profiles'
    $portable = Join-Path $temp 'portable'
    $channel = Join-Path $temp 'channel'
    New-Item -ItemType Directory -Force -Path $builderOutput, (Join-Path $profilesRoot 'drmllmstudio'), (Join-Path $profilesRoot 'drmbuildmanager') | Out-Null
    $builder = Join-Path $builderOutput 'drmbuildmanager.exe'
    [IO.File]::WriteAllText($builder, 'portable builder fixture')
    $builderHash = (Get-FileHash -LiteralPath $builder -Algorithm SHA256).Hash
    [IO.File]::WriteAllText((Join-Path $builderOutput 'sha256.txt'), $builderHash)
    [IO.File]::WriteAllText((Join-Path $profilesRoot 'drmllmstudio/profile.json'), '{"sourceSha":"fixture"}')
    [IO.File]::WriteAllText((Join-Path $profilesRoot 'drmbuildmanager/profile.json'), '{"sourceRef":"refs/remotes/origin/main"}')
    & $stagePortable -BuilderOutput $builderOutput -ProfilesRoot $profilesRoot -Destination $portable -SourceSha $sourceSha -BuilderTree $sourceSha
    & $stageUpdate -Destination $portable -BuilderOutput $builderOutput -ProfilesRoot $profilesRoot -Output $channel -SourceSha $sourceSha -Version '0.1.0'
    & $verifyUpdate -Destination $channel
    $manifest = Get-Content -LiteralPath (Join-Path $channel 'update.json') -Raw | ConvertFrom-Json
    Assert-Contract ($manifest.files.Count -eq 3) 'Update manifest must contain three files'
    Assert-Contract ($manifest.sourceSha -eq $sourceSha) 'Update source SHA was not preserved'
    Assert-Contract ($manifest.version -eq '0.1.0') 'Update version was not preserved'
    Assert-Contract (!(Test-Path -LiteralPath (Join-Path $channel 'drmBuildManager-Portable-win-x64.zip'))) 'ZIP entered the direct update channel'

    $channelExe = Join-Path $channel 'drmbuildmanager.exe'
    $original = [IO.File]::ReadAllBytes($channelExe)
    [IO.File]::WriteAllText($channelExe, 'tampered')
    Assert-Rejected { & $verifyUpdate -Destination $channel 2>$null } 'Tampered update EXE was accepted'
    [IO.File]::WriteAllBytes($channelExe, $original)
    & $verifyUpdate -Destination $channel

    foreach ($script in @($helper, $downloader)) {
        $tokens = $null
        $errors = $null
        [System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path $script), [ref]$tokens, [ref]$errors) | Out-Null
        Assert-Contract ($errors.Count -eq 0) "PowerShell syntax failed: $script"
    }

    $downloadPath = Join-Path $temp 'downloaded-update.json'
    $env:DBM_UPDATE_URL = 'https://github.com/dreamkinRU/drmBuildManager/releases/download/latest/update.json'
    $env:DBM_UPDATE_PATH = $downloadPath
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $downloader -Raw)
    Assert-Contract ($LASTEXITCODE -eq 0) 'Windows PowerShell could not download update.json'
    $downloaded = Get-Content -LiteralPath $downloadPath -Raw | ConvertFrom-Json
    Assert-Contract ($downloaded.schemaVersion -eq 1 -and $downloaded.files.Count -eq 3) 'Downloaded update manifest is invalid'
    Remove-Item Env:DBM_UPDATE_URL -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_PATH -ErrorAction SilentlyContinue

    $successRoot = Join-Path $temp 'helper-success'
    $successStage = Join-Path $temp 'helper-success-stage'
    New-HelperPayload $successRoot $successStage 'success'
    $fixtureSource = Join-Path $temp 'fixture.rs'
    [IO.File]::WriteAllText($fixtureSource, 'fn main() {}')
    & rustc $fixtureSource -o (Join-Path $successStage 'new/drmbuildmanager.exe')
    Assert-Contract ($LASTEXITCODE -eq 0) 'Could not compile helper fixture'
    $expectedHash = (Get-FileHash -LiteralPath (Join-Path $successStage 'new/drmbuildmanager.exe') -Algorithm SHA256).Hash
    Set-HelperEnvironment $successRoot $successStage
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw)
    Assert-Contract ($LASTEXITCODE -eq 0) 'Helper success scenario failed'
    Assert-Contract ((Get-FileHash -LiteralPath (Join-Path $successRoot 'drmbuildmanager.exe') -Algorithm SHA256).Hash -eq $expectedHash) 'Helper did not install the new EXE'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'profiles/drmbuildmanager/profile.json') -Raw) -eq 'new-self-success') 'Self profile was not updated'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'new-studio-success') 'Studio profile was not updated'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'settings.json') -Raw) -eq 'keep-success') 'Settings were changed by helper'
    Assert-Contract (!(Test-Path -LiteralPath $successStage)) 'Successful helper did not clean staging'

    $rollbackRoot = Join-Path $temp 'helper-rollback'
    $rollbackStage = Join-Path $temp 'helper-rollback-stage'
    New-HelperPayload $rollbackRoot $rollbackStage 'rollback'
    Set-HelperEnvironment $rollbackRoot $rollbackStage
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw) 2>$null
    Assert-Contract ($LASTEXITCODE -ne 0) 'Invalid replacement EXE was accepted'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $rollbackRoot 'drmbuildmanager.exe') -Raw) -eq 'old-rollback') 'EXE rollback failed'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $rollbackRoot 'profiles/drmbuildmanager/profile.json') -Raw) -eq 'old-self-rollback') 'Self profile rollback failed'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $rollbackRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'old-studio-rollback') 'Studio profile rollback failed'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $rollbackRoot 'settings.json') -Raw) -eq 'keep-rollback') 'Settings changed during rollback'
    Write-Output 'Direct update channel and helper contracts: PASS (manifest, tamper rejection, replacement, rollback, settings preservation)'
    exit 0
} finally {
    Clear-HelperEnvironment
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
