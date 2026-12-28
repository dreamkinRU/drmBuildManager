$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$temp = Join-Path ([IO.Path]::GetTempPath()) ('dbm-update-contract-' + [guid]::NewGuid().ToString('N'))
$stagePortable = Join-Path $PSScriptRoot 'stage-portable.ps1'
$stageUpdate = Join-Path $PSScriptRoot 'stage-update.ps1'
$verifyUpdate = Join-Path $PSScriptRoot 'verify-update-manifest.ps1'
$helper = Join-Path $PSScriptRoot '../../portable-next/src/app_update_helper.ps1'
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
function Set-HelperEnvironment([string]$Root, [string]$Stage, [string]$Selected=$files) {
    $env:DBM_UPDATE_ROOT = $Root
    $env:DBM_UPDATE_STAGE = $Stage
    $env:DBM_UPDATE_PID = '999999'
    $env:DBM_UPDATE_FILES = $Selected
    Remove-Item Env:DBM_UPDATE_MODE -ErrorAction SilentlyContinue
    $hashes=@{}
    foreach($relative in ($Selected -split ';')){$hashes[$relative]=(Get-FileHash -LiteralPath (Join-Path $Stage ("new/"+$relative))).Hash}
    $env:DBM_UPDATE_HASHES=$hashes|ConvertTo-Json -Compress
}
function Clear-HelperEnvironment {
    Remove-Item Env:DBM_UPDATE_ROOT -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_STAGE -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_PID -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_FILES -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_HASHES -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_UPDATE_MODE -ErrorAction SilentlyContinue
    Remove-Item Env:DBM_CI_JOURNAL_EVIDENCE -ErrorAction SilentlyContinue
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

    foreach ($script in @($helper)) {
        $tokens = $null
        $errors = $null
        [System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path $script), [ref]$tokens, [ref]$errors) | Out-Null
        Assert-Contract ($errors.Count -eq 0) "PowerShell syntax failed: $script"
    }

    $successRoot = Join-Path $temp 'helper-success'
    $successStage = Join-Path $temp 'helper-success-stage'
    New-HelperPayload $successRoot $successStage 'success'
    $fixtureSource = Join-Path $temp 'fixture.rs'
    # Имитируем живое приложение до возврата helper, публикуем ready атомарно.
    [IO.File]::WriteAllText($fixtureSource, 'fn main() {
    use std::{env,fs,path::PathBuf,thread,time::Duration};
    let marker=PathBuf::from(env::var_os("DBM_UPDATE_HEALTH_FILE").unwrap());
    let evidence=PathBuf::from(env::var_os("DBM_CI_JOURNAL_EVIDENCE").unwrap());
    fs::copy(marker.parent().unwrap().join("journal.json"),&evidence).unwrap();
    let tmp=marker.with_extension("pending");
    fs::write(&tmp,b"ready").unwrap();
    fs::rename(tmp,marker).unwrap();
    for _ in 0..600 {
        if evidence.with_extension("release").exists() { return; }
        thread::sleep(Duration::from_millis(100));
    }
}')
    & rustc $fixtureSource -o (Join-Path $successStage 'new/drmbuildmanager.exe')
    Assert-Contract ($LASTEXITCODE -eq 0) 'Could not compile helper fixture'
    $expectedHash = (Get-FileHash -LiteralPath (Join-Path $successStage 'new/drmbuildmanager.exe') -Algorithm SHA256).Hash
    Set-HelperEnvironment $successRoot $successStage
    $env:DBM_CI_JOURNAL_EVIDENCE = Join-Path $temp 'journal-evidence.json'
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw)
    $helperExit = $LASTEXITCODE
    [IO.File]::WriteAllText((Join-Path $temp 'journal-evidence.release'), 'done')
    Assert-Contract ($helperExit -eq 0) 'Helper success scenario failed'
    Assert-Contract ((Get-FileHash -LiteralPath (Join-Path $successRoot 'drmbuildmanager.exe') -Algorithm SHA256).Hash -eq $expectedHash) 'Helper did not install the new EXE'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'profiles/drmbuildmanager/profile.json') -Raw) -eq 'new-self-success') 'Self profile was not updated'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'new-studio-success') 'Studio profile was not updated'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $successRoot 'settings.json') -Raw) -eq 'keep-success') 'Settings were changed by helper'
    Assert-Contract (!(Test-Path -LiteralPath $successStage)) 'Successful helper did not clean staging'
    Assert-Contract (!(Test-Path -LiteralPath (Join-Path $successRoot 'drmbuildmanager.exe.new'))) 'Atomic apply left a pending EXE file'
    Assert-Contract (!(Test-Path -LiteralPath (Join-Path $successRoot 'profiles/drmbuildmanager/profile.json.new'))) 'Atomic apply left a pending profile file'
    $journalEvidence = Get-Content -LiteralPath $env:DBM_CI_JOURNAL_EVIDENCE -Raw | ConvertFrom-Json
    Assert-Contract ($journalEvidence.schemaVersion -eq 1) 'Journal schema version was not recorded'
    Assert-Contract ($journalEvidence.phase -eq 'apply') 'Journal was not in apply phase at health acknowledgement'
    Assert-Contract (@($journalEvidence.touched).Count -eq 3) 'Journal did not record every touched file ahead of apply'
    Assert-Contract ([int]$journalEvidence.helperPid -gt 0) 'Journal did not record the helper PID'
    Assert-Contract ([bool]$journalEvidence.existed.'drmbuildmanager.exe') 'Journal lost the prior-existence record'
    Remove-Item Env:DBM_CI_JOURNAL_EVIDENCE -ErrorAction SilentlyContinue

    $partialRoot = Join-Path $temp 'helper-partial'
    $partialStage = Join-Path $temp 'helper-partial-stage'
    New-HelperPayload $partialRoot $partialStage 'partial'
    Copy-Item (Join-Path $successRoot 'drmbuildmanager.exe') (Join-Path $partialRoot 'drmbuildmanager.exe') -Force
    Remove-Item (Join-Path $partialStage 'new/drmbuildmanager.exe'),(Join-Path $partialStage 'new/profiles/drmbuildmanager/profile.json') -Force
    Set-HelperEnvironment $partialRoot $partialStage 'profiles/drmllmstudio/profile.json'
    $env:DBM_CI_JOURNAL_EVIDENCE = Join-Path $temp 'partial-journal.json'
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw)
    $partialExit = $LASTEXITCODE
    [IO.File]::WriteAllText((Join-Path $temp 'partial-journal.release'), 'done')
    Remove-Item Env:DBM_CI_JOURNAL_EVIDENCE -ErrorAction SilentlyContinue
    Assert-Contract ($partialExit -eq 0) 'Profile-only update failed'
    Assert-Contract ((Get-FileHash (Join-Path $partialRoot 'drmbuildmanager.exe')).Hash -eq $expectedHash) 'Unchanged EXE changed'
    Assert-Contract ((Get-Content (Join-Path $partialRoot 'profiles/drmbuildmanager/profile.json') -Raw) -eq 'old-self-partial') 'Unchanged self profile changed'
    Assert-Contract ((Get-Content (Join-Path $partialRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'new-studio-partial') 'Changed Studio profile not replaced'

    $noAckRoot = Join-Path $temp 'helper-no-ack'
    $noAckStage = Join-Path $temp 'helper-no-ack-stage'
    New-HelperPayload $noAckRoot $noAckStage 'no-ack'
    $noAckSource=Join-Path $temp 'no-ack.rs'
    [IO.File]::WriteAllText($noAckSource,'fn main() {}')
    & rustc $noAckSource -o (Join-Path $noAckStage 'new/drmbuildmanager.exe')
    Assert-Contract ($LASTEXITCODE -eq 0) 'Could not compile no-ack fixture'
    Set-HelperEnvironment $noAckRoot $noAckStage
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw) 2>$null
    Assert-Contract ($LASTEXITCODE -ne 0) 'Valid executable without WebView acknowledgement was accepted'
    Assert-Contract ((Get-Content (Join-Path $noAckRoot 'drmbuildmanager.exe') -Raw) -eq 'old-no-ack') 'No-ack EXE rollback failed'
    Assert-Contract ((Get-Content (Join-Path $noAckRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'old-studio-no-ack') 'No-ack profile rollback failed'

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

    $interruptedRoot = Join-Path $temp 'helper-interrupted'
    $interruptedStage = Join-Path $temp 'helper-interrupted-stage'
    New-HelperPayload $interruptedRoot $interruptedStage 'interrupted'
    New-Item -ItemType Directory -Force -Path (Join-Path $interruptedStage 'backup/profiles/drmbuildmanager'), (Join-Path $interruptedStage 'backup/profiles/drmllmstudio') | Out-Null
    Copy-Item (Join-Path $interruptedRoot 'drmbuildmanager.exe') (Join-Path $interruptedStage 'backup/drmbuildmanager.exe')
    Copy-Item (Join-Path $interruptedRoot 'profiles/drmbuildmanager/profile.json') (Join-Path $interruptedStage 'backup/profiles/drmbuildmanager/profile.json')
    Copy-Item (Join-Path $interruptedRoot 'profiles/drmllmstudio/profile.json') (Join-Path $interruptedStage 'backup/profiles/drmllmstudio/profile.json')
    [IO.File]::WriteAllText((Join-Path $interruptedRoot 'drmbuildmanager.exe'), 'new-interrupted')
    [IO.File]::WriteAllText((Join-Path $interruptedRoot 'profiles/drmbuildmanager/profile.json'), 'new-self-interrupted')
    [IO.File]::WriteAllText((Join-Path $interruptedRoot 'drmbuildmanager.exe.new'), 'pending-leftover')
    $interruptedJournal = [ordered]@{
        schemaVersion = 1
        phase = 'apply'
        ownerPid = 1
        helperPid = 0
        files = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json','profiles/drmllmstudio/profile.json')
        touched = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json')
        existed = @{'drmbuildmanager.exe'=$true;'profiles/drmbuildmanager/profile.json'=$true;'profiles/drmllmstudio/profile.json'=$true}
        backupHashes = @{
            'drmbuildmanager.exe' = (Get-FileHash -LiteralPath (Join-Path $interruptedStage 'backup/drmbuildmanager.exe') -Algorithm SHA256).Hash
            'profiles/drmbuildmanager/profile.json' = (Get-FileHash -LiteralPath (Join-Path $interruptedStage 'backup/profiles/drmbuildmanager/profile.json') -Algorithm SHA256).Hash
            'profiles/drmllmstudio/profile.json' = (Get-FileHash -LiteralPath (Join-Path $interruptedStage 'backup/profiles/drmllmstudio/profile.json') -Algorithm SHA256).Hash
        }
    }
    [IO.File]::WriteAllText((Join-Path $interruptedStage 'journal.json'), ($interruptedJournal | ConvertTo-Json -Depth 4 -Compress))
    $env:DBM_UPDATE_ROOT = $interruptedRoot
    $env:DBM_UPDATE_STAGE = $interruptedStage
    $env:DBM_UPDATE_MODE = 'rollback'
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw)
    Assert-Contract ($LASTEXITCODE -eq 0) 'Rollback mode failed on an interrupted apply'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $interruptedRoot 'drmbuildmanager.exe') -Raw) -eq 'old-interrupted') 'Rollback mode did not restore the EXE'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $interruptedRoot 'profiles/drmbuildmanager/profile.json') -Raw) -eq 'old-self-interrupted') 'Rollback mode did not restore the self profile'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $interruptedRoot 'profiles/drmllmstudio/profile.json') -Raw) -eq 'old-studio-interrupted') 'Rollback mode changed an untouched profile'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $interruptedRoot 'settings.json') -Raw) -eq 'keep-interrupted') 'Rollback mode changed settings'
    Assert-Contract (!(Test-Path -LiteralPath (Join-Path $interruptedRoot 'drmbuildmanager.exe.new'))) 'Rollback mode left a pending file'
    Assert-Contract (!(Test-Path -LiteralPath $interruptedStage)) 'Rollback mode did not clean staging'

    $committedRoot = Join-Path $temp 'helper-committed'
    $committedStage = Join-Path $temp 'helper-committed-stage'
    New-HelperPayload $committedRoot $committedStage 'committed'
    $committedJournal = [ordered]@{}
    foreach ($key in $interruptedJournal.Keys) { $committedJournal[$key] = $interruptedJournal[$key] }
    $committedJournal['phase'] = 'committed'
    [IO.File]::WriteAllText((Join-Path $committedStage 'journal.json'), ($committedJournal | ConvertTo-Json -Depth 4 -Compress))
    [IO.File]::WriteAllText((Join-Path $committedStage 'ready.txt'), 'ready')
    $env:DBM_UPDATE_ROOT = $committedRoot
    $env:DBM_UPDATE_STAGE = $committedStage
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw)
    Assert-Contract ($LASTEXITCODE -eq 0) 'Rollback mode failed on a committed stage'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $committedRoot 'drmbuildmanager.exe') -Raw) -eq 'old-committed') 'Rollback mode rewrote a committed EXE'
    Assert-Contract (!(Test-Path -LiteralPath $committedStage)) 'Rollback mode did not clean a committed stage'

    $corruptRoot = Join-Path $temp 'helper-corrupt'
    $corruptStage = Join-Path $temp 'helper-corrupt-stage'
    New-HelperPayload $corruptRoot $corruptStage 'corrupt'
    [IO.File]::WriteAllText((Join-Path $corruptStage 'journal.json'), '{not json')
    $env:DBM_UPDATE_ROOT = $corruptRoot
    $env:DBM_UPDATE_STAGE = $corruptStage
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw) 2>$null
    Assert-Contract ($LASTEXITCODE -ne 0) 'Rollback mode accepted a corrupt journal'
    Assert-Contract ((Get-Content -LiteralPath (Join-Path $corruptRoot 'drmbuildmanager.exe') -Raw) -eq 'old-corrupt') 'Corrupt journal rollback touched the EXE'
    Assert-Contract (Test-Path -LiteralPath $corruptStage) 'Corrupt journal rollback destroyed evidence'

    $contendedRoot = Join-Path $temp 'helper-contended'
    $contendedStage = Join-Path $temp 'helper-contended-stage'
    New-HelperPayload $contendedRoot $contendedStage 'contended'
    Set-HelperEnvironment $contendedRoot $contendedStage
    $heldLock = [System.IO.File]::Open((Join-Path $contendedRoot '.app-update.lock'), [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    try {
        & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $helper -Raw) 2>$null
        Assert-Contract ($LASTEXITCODE -eq 2) 'Helper did not refuse a contended installation lock'
        Assert-Contract ((Get-Content -LiteralPath (Join-Path $contendedRoot 'drmbuildmanager.exe') -Raw) -eq 'old-contended') 'Contended helper touched the EXE'
    } finally {
        $heldLock.Dispose()
    }
    Clear-HelperEnvironment
    Write-Output 'Direct update channel and helper contracts: PASS (manifest, tamper rejection, replacement, changed files only, no-ack rollback, invalid EXE rollback, settings preservation, write-ahead journal, atomic apply, interrupted rollback mode, committed cleanup, corrupt journal refusal, lock contention)'
    exit 0
} finally {
    Clear-HelperEnvironment
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
