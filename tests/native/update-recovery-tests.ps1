# Exercise power-loss recovery and multi-instance lock serialization of the portable updater
# through the real application boot guard (DBM_CI_UPDATE_RECOVERY_ROOT) and the real helper.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Evidence)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Windows required' }
$app = (Resolve-Path -LiteralPath $Exe).Path
$out = (Resolve-Path -LiteralPath $Evidence).Path
$utf8 = [Text.UTF8Encoding]::new($false)
$keys = 'CI','DBM_CI_UPDATE_RECOVERY_ROOT','DBM_CI_UPDATE_LOCK_TIMEOUT_MS','DBM_CI_UPDATE_RECOVERY_EVIDENCE'
$saved = @{}
foreach ($key in $keys) { $saved[$key] = [Environment]::GetEnvironmentVariable($key) }

function Write-Text([string]$Path, [string]$Content) { [IO.File]::WriteAllText($Path, $Content, $utf8) }
function New-InterruptedFixture([string]$Root, [string]$Marker) {
    $stage = Join-Path $Root '.app-update-fixture'
    New-Item -ItemType Directory -Force -Path $Root, (Join-Path $Root 'profiles/drmbuildmanager'), (Join-Path $Root 'profiles/drmllmstudio'), (Join-Path $stage 'backup/profiles/drmbuildmanager'), (Join-Path $stage 'backup/profiles/drmllmstudio') | Out-Null
    Copy-Item (Join-Path $out 'fixture-a.exe') (Join-Path $Root 'drmbuildmanager.exe')
    Copy-Item (Join-Path $out 'fixture-a.exe') (Join-Path $stage 'backup/drmbuildmanager.exe')
    Write-Text (Join-Path $Root 'profiles/drmbuildmanager/profile.json') "old-self-$Marker"
    Write-Text (Join-Path $Root 'profiles/drmllmstudio/profile.json') "old-studio-$Marker"
    Write-Text (Join-Path $stage 'backup/profiles/drmbuildmanager/profile.json') "old-self-$Marker"
    Write-Text (Join-Path $stage 'backup/profiles/drmllmstudio/profile.json') "old-studio-$Marker"
    Copy-Item (Join-Path $out 'fixture-b.exe') (Join-Path $Root 'drmbuildmanager.exe') -Force
    Write-Text (Join-Path $Root 'profiles/drmbuildmanager/profile.json') "new-self-$Marker"
    $journal = [ordered]@{
        schemaVersion = 1
        phase = 'apply'
        ownerPid = 1
        helperPid = 0
        files = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json','profiles/drmllmstudio/profile.json')
        touched = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json')
        existed = @{'drmbuildmanager.exe'=$true;'profiles/drmbuildmanager/profile.json'=$true;'profiles/drmllmstudio/profile.json'=$true}
        backupHashes = @{
            'drmbuildmanager.exe' = (Get-FileHash -LiteralPath (Join-Path $stage 'backup/drmbuildmanager.exe') -Algorithm SHA256).Hash
            'profiles/drmbuildmanager/profile.json' = (Get-FileHash -LiteralPath (Join-Path $stage 'backup/profiles/drmbuildmanager/profile.json') -Algorithm SHA256).Hash
            'profiles/drmllmstudio/profile.json' = (Get-FileHash -LiteralPath (Join-Path $stage 'backup/profiles/drmllmstudio/profile.json') -Algorithm SHA256).Hash
        }
    }
    Write-Text (Join-Path $stage 'journal.json') ($journal | ConvertTo-Json -Depth 4 -Compress)
    return $stage
}
function Invoke-BootGuard([string]$Root, [string]$Case, [int]$LockTimeoutMs) {
    $evidence = Join-Path $out "recovery-$Case.txt"
    $env:CI = 'true'
    $env:DBM_CI_UPDATE_RECOVERY_ROOT = $Root
    $env:DBM_CI_UPDATE_RECOVERY_EVIDENCE = $evidence
    $env:DBM_CI_UPDATE_LOCK_TIMEOUT_MS = "$LockTimeoutMs"
    & $app 2>$null | Out-Null
    $code = $LASTEXITCODE
    $result = if (Test-Path -LiteralPath $evidence) { Get-Content -LiteralPath $evidence -Raw } else { '' }
    return @{ Code = $code; Result = $result }
}
function Wait-Converged([string]$Root, [string]$Stage, [string]$Marker) {
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    while ((Test-Path -LiteralPath $Stage) -or (Get-Content -LiteralPath (Join-Path $Root 'profiles/drmbuildmanager/profile.json') -Raw) -ne "old-self-$Marker") {
        if ([DateTime]::UtcNow -gt $deadline) { Get-ChildItem -LiteralPath (Join-Path $Root "logs") -Filter "*.log" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_.FullName; Get-Content -LiteralPath $_.FullName | Write-Host }; throw "Rollback helper did not converge: $Marker" }
        Start-Sleep -Milliseconds 250
    }
    if ((Get-FileHash -LiteralPath (Join-Path $Root 'drmbuildmanager.exe')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $out 'fixture-a.exe')).Hash) { throw "EXE was not restored: $Marker" }
    if ((Get-Content -LiteralPath (Join-Path $Root 'profiles/drmllmstudio/profile.json') -Raw) -ne "old-studio-$Marker") { throw "Untouched profile changed: $Marker" }
    $lockAcquired = $false
    $lockDeadline = [DateTime]::UtcNow.AddSeconds(30)
    while (!$lockAcquired) {
        try {
            $lock = [System.IO.File]::Open((Join-Path $Root '.app-update.lock'), [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
            $lock.Dispose()
            $lockAcquired = $true
        } catch {
            if ([DateTime]::UtcNow -gt $lockDeadline) { throw "Installation lock stayed held: $Marker" }
            Start-Sleep -Milliseconds 250
        }
    }
}

try {
    $fixtureA = Join-Path $out 'fixture-a.rs'
    Write-Text $fixtureA 'fn main(){}'
    & rustc $fixtureA -o (Join-Path $out 'fixture-a.exe')
    if ($LASTEXITCODE) { throw 'Fixture A compile failed' }
    $fixtureB = Join-Path $out 'fixture-b.rs'
    Write-Text $fixtureB 'fn main(){std::process::exit(7);}'
    & rustc $fixtureB -o (Join-Path $out 'fixture-b.exe')
    if ($LASTEXITCODE) { throw 'Fixture B compile failed' }

    $rollbackRoot = Join-Path $out 'recovery-rollback'
    $rollbackStage = New-InterruptedFixture $rollbackRoot 'rollback'
    $run = Invoke-BootGuard $rollbackRoot 'rollback' 10000
    if ($run.Code -ne 0 -or $run.Result -ne 'helper-spawned') { throw "Boot guard did not spawn the rollback helper: code=$($run.Code) result=$($run.Result)" }
    Wait-Converged $rollbackRoot $rollbackStage 'rollback'
    Write-Host 'PASS power loss mid-apply rolls back through the boot guard and helper'

    $parallelRoot = Join-Path $out 'recovery-parallel'
    $parallelStage = New-InterruptedFixture $parallelRoot 'parallel'
    $env:CI = 'true'
    $env:DBM_CI_UPDATE_RECOVERY_ROOT = $parallelRoot
    $env:DBM_CI_UPDATE_LOCK_TIMEOUT_MS = '30000'
    $env:DBM_CI_UPDATE_RECOVERY_EVIDENCE = Join-Path $out 'recovery-parallel-a.txt'
    $first = Start-Process -FilePath $app -PassThru
    $env:DBM_CI_UPDATE_RECOVERY_EVIDENCE = Join-Path $out 'recovery-parallel-b.txt'
    $second = Start-Process -FilePath $app -PassThru
    foreach ($proc in @($first,$second)) { if (!$proc.WaitForExit(60000)) { $proc.Kill(); throw 'Parallel boot timed out' }; if ($proc.ExitCode -ne 0) { throw 'Parallel boot failed' } }
    Wait-Converged $parallelRoot $parallelStage 'parallel'
    if (@(Get-ChildItem -LiteralPath (Join-Path $parallelRoot 'logs') -Filter 'app-update-recovery-*.log').Count -ne 1) { throw 'Duplicate recovery helper spawned' }
    Write-Host 'PASS simultaneous recovery boots spawn exactly one helper'

    $committedRoot = Join-Path $out 'recovery-committed'
    $committedStage = New-InterruptedFixture $committedRoot 'committed'
    $journal = Get-Content -LiteralPath (Join-Path $committedStage 'journal.json') -Raw | ConvertFrom-Json
    $journal.phase = 'committed'
    Write-Text (Join-Path $committedStage 'journal.json') ($journal | ConvertTo-Json -Depth 4 -Compress)
    Write-Text (Join-Path $committedStage 'ready.txt') 'ready'
    $run = Invoke-BootGuard $committedRoot 'committed' 10000
    if ($run.Code -ne 0 -or $run.Result -ne 'none') { throw "Boot guard did not clean the committed stage: code=$($run.Code) result=$($run.Result)" }
    if (Test-Path -LiteralPath $committedStage) { throw 'Committed stage was not cleaned' }
    if ((Get-FileHash -LiteralPath (Join-Path $committedRoot 'drmbuildmanager.exe')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $out 'fixture-b.exe')).Hash) { throw 'Committed EXE was rolled back' }
    if ((Get-Content -LiteralPath (Join-Path $committedRoot 'profiles/drmbuildmanager/profile.json') -Raw) -ne 'new-self-committed') { throw 'Committed profile was rolled back' }
    Write-Host 'PASS acknowledged update commits and cleans staging without rollback'

    $contendedRoot = Join-Path $out 'recovery-contended'
    $contendedStage = New-InterruptedFixture $contendedRoot 'contended'
    $heldLock = [System.IO.File]::Open((Join-Path $contendedRoot '.app-update.lock'), [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    try {
        $run = Invoke-BootGuard $contendedRoot 'contended' 1500
        if ($run.Code -eq 0 -or $run.Result -notmatch '^error:') { throw "Boot guard did not refuse a contended lock: code=$($run.Code) result=$($run.Result)" }
        if ((Get-Content -LiteralPath (Join-Path $contendedRoot 'profiles/drmbuildmanager/profile.json') -Raw) -ne 'new-self-contended') { throw 'Contended boot guard touched files' }
    } finally {
        $heldLock.Dispose()
    }
    $run = Invoke-BootGuard $contendedRoot 'contended-retry' 10000
    if ($run.Code -ne 0 -or $run.Result -ne 'helper-spawned') { throw "Boot guard did not recover after lock release: code=$($run.Code) result=$($run.Result)" }
    Wait-Converged $contendedRoot $contendedStage 'contended'
    Write-Host 'PASS multi-instance lock contention refuses startup and recovers after release'
} finally {
    foreach ($key in $keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
}
