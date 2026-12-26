$ErrorActionPreference = 'Stop'
$mode = if ([string]::IsNullOrWhiteSpace($env:DBM_UPDATE_MODE)) { 'install' } else { $env:DBM_UPDATE_MODE }
if ($mode -notin @('install','rollback')) { throw "Unknown update helper mode: $mode" }
$root = $env:DBM_UPDATE_ROOT
$stage = $env:DBM_UPDATE_STAGE
if ([string]::IsNullOrWhiteSpace($root) -or [string]::IsNullOrWhiteSpace($stage)) { throw 'Update helper arguments are incomplete' }
if (!(Test-Path -LiteralPath $stage -PathType Container)) { if ($mode -eq "rollback") { exit 0 }; throw "Update staging catalog is missing: $stage" }
$allowed = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json','profiles/drmllmstudio/profile.json')
$files = @()
$hashes = $null
$processId = 0
if ($mode -eq 'install') {
    $processId = [int]$env:DBM_UPDATE_PID
    $files = @($env:DBM_UPDATE_FILES -split ';' | Where-Object { $_ })
    $hashes = $env:DBM_UPDATE_HASHES | ConvertFrom-Json
    if ($processId -le 0 -or $files.Count -lt 1 -or $files.Count -gt 3 -or @($files | Select-Object -Unique).Count -ne $files.Count -or @($files | Where-Object { $_ -notin $allowed }).Count -ne 0) { throw 'Update helper arguments are incomplete' }
}
$validBackup = @{}
$backupHashes = @{}
$existed = @{}
$touched = @{}
$journal = Join-Path $stage 'journal.json'
$phase = 'staging'
$ownerPid = 0
$helperPid = $PID

function Assert-RelativePath([string]$Relative) {
    if ($Relative -notmatch '^[A-Za-z0-9._/-]+$' -or $Relative.StartsWith('/') -or $Relative.Contains('..')) { throw "Unsafe update path: $Relative" }
}
function Copy-WithRetry([string]$Source, [string]$Target) {
    $lastError = $null
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        try {
            Copy-Item -LiteralPath $Source -Destination $Target -Force -ErrorAction Stop
            $durable = [IO.File]::Open($Target, [IO.FileMode]::Open, [IO.FileAccess]::Write, [IO.FileShare]::Read)
            try { $durable.Flush($true) } finally { $durable.Dispose() }
            return
        } catch {
            $lastError = $_
            Start-Sleep -Milliseconds 250
        }
    }
    throw $lastError
}
function Move-WithRetry([string]$Source, [string]$Target) {
    $lastError = $null
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        try {
            if ([IO.File]::Exists($Target)) { [IO.File]::Replace($Source, $Target, ($Target + '.atomic-backup')) } else { [IO.File]::Move($Source, $Target) }
            # The journal owns rollback copies; discard the extra File.Replace backup only after a successful swap.
            if ([IO.File]::Exists($Target + '.atomic-backup')) { [IO.File]::Delete($Target + '.atomic-backup') }
            return
        } catch {
            $lastError = $_
            Start-Sleep -Milliseconds 250
        }
    }
    throw "Atomic replacement failed: $Source -> $Target : $lastError"
}
function Get-UpdateSha256([string]$Path) {
    $algorithm = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = [System.IO.File]::OpenRead($Path)
        try { return [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose() }
    } finally { $algorithm.Dispose() }
}
function Assert-SameContent([string]$First, [string]$Second) {
    $firstHash = (Get-UpdateSha256 $First)
    $secondHash = (Get-UpdateSha256 $Second)
    if ($firstHash -ne $secondHash) { throw "Content hash mismatch: $First and $Second" }
}
function Save-Journal {
    # Write-ahead: the journal always describes every target mutation before it happens.
    $state = [ordered]@{
        schemaVersion = 1
        phase = "$phase"
        ownerPid = [int]$ownerPid
        helperPid = [int]$helperPid
        files = @($files)
        touched = @($touched.Keys)
        existed = $existed
        backupHashes = $backupHashes
    }
    $temp = $journal + '.part'
    $bytes = [Text.Encoding]::ASCII.GetBytes(($state | ConvertTo-Json -Depth 4 -Compress))
    $stream = [IO.File]::Open($temp, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try { $stream.Write($bytes, 0, $bytes.Length); $stream.Flush($true) } finally { $stream.Dispose() }
    if ([IO.File]::Exists($journal)) { [IO.File]::Replace($temp, $journal, ($journal + '.previous')) } else { [IO.File]::Move($temp, $journal) }
}
function Read-Journal {
    if (!(Test-Path -LiteralPath $journal -PathType Leaf)) { return $null }
    $state = Get-Content -LiteralPath $journal -Raw | ConvertFrom-Json
    if ($state.schemaVersion -ne 1) { throw 'Unsupported update journal schema' }
    return $state
}
function Assert-NoOtherBuilder {
    $expected = [IO.Path]::GetFullPath((Join-Path $root 'drmbuildmanager.exe'))
    foreach ($proc in @(Get-Process -Name drmbuildmanager -ErrorAction SilentlyContinue)) {
        if (!$proc.Path) { throw "Cannot verify Builder process $($proc.Id); close all Builder instances" }
        if ([IO.Path]::GetFullPath($proc.Path) -eq $expected) { throw "Builder process $($proc.Id) still owns installed EXE; exit all instances" }
    }
}
function Restore-Files {
    $restoreFailed = $false
    foreach ($relative in @($touched.Keys)) {
        try {
            Assert-RelativePath $relative
            if (!$existed.ContainsKey($relative)) { throw "Journal lacks prior-existence record: $relative" }
            $target = Join-Path $root $relative
            if ($existed[$relative]) {
                $saved = $validBackup[$relative]
                if (!$saved) { throw "Missing verified backup: $relative" }
                if (!$backupHashes[$relative] -or (Get-UpdateSha256 $saved) -ne $backupHashes[$relative]) { throw "Backup SHA-256 mismatch: $relative" }
                if ([IO.File]::Exists($target) -and (Get-UpdateSha256 $target) -eq $backupHashes[$relative]) { continue }
                $pending = $target + '.restore'
                Copy-WithRetry $saved $pending
                Assert-SameContent $saved $pending
                if ($relative -eq 'drmbuildmanager.exe') { Assert-NoOtherBuilder }
                Move-WithRetry $pending $target
                Assert-SameContent $saved $target
            } elseif (Test-Path -LiteralPath $target) {
                Remove-Item -LiteralPath $target -Force -ErrorAction Stop
            }
        } catch {
            $restoreFailed = $true
            [Console]::Error.WriteLine($_.Exception.ToString())
        }
    }
    if ($restoreFailed) { throw 'Rollback incomplete; refusing to launch application. Backups retained.' }
}

$backup = Join-Path $stage 'backup'
$child = $null
$marker = Join-Path $stage 'ready.txt'
# Transaction control data must never leak to a relaunched Builder.
# Capture inputs above, then clear the process environment before Start-Process.
foreach ($name in @('DBM_UPDATE_MODE','DBM_UPDATE_ROOT','DBM_UPDATE_STAGE','DBM_UPDATE_PID','DBM_UPDATE_FILES','DBM_UPDATE_HASHES','DBM_UPDATE_SCRIPT','DBM_UPDATE_HEALTH_FILE')) {
    [Environment]::SetEnvironmentVariable($name, $null, 'Process')
}
$oldHealth = $null
# OS releases this exclusive handle even if the helper is killed.
# Keep the lock file: deleting it would introduce a race between contenders.
$lock = $null
$lockDeadline = [DateTime]::UtcNow.AddSeconds(5)
do {
    try { $lock = [System.IO.File]::Open((Join-Path $root '.app-update.lock'), [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None) } catch {
        if ([DateTime]::UtcNow -ge $lockDeadline) { [Console]::Error.WriteLine('Another update helper owns the installation lock.'); exit 2 }
        Start-Sleep -Milliseconds 100
    }
} until ($lock)
if (!(Test-Path -LiteralPath $stage -PathType Container)) { $lock.Dispose(); exit 0 }
try {
    if ($mode -eq 'rollback') {
        try {
            $state = Read-Journal
            $committed = $state -and (@('committed','rolled-back') -contains "$($state.phase)")
            if (!$committed -and (Test-Path -LiteralPath $marker -PathType Leaf)) {
                $committed = (Get-Content -LiteralPath $marker -Raw) -eq 'ready'
            }
            if ($state -and !$committed) {
                foreach ($relative in @($state.touched | Where-Object { $_ })) {
                    Assert-RelativePath $relative
                    if ($relative -notin $allowed) { throw "Unexpected path in update journal: $relative" }
                    $touched[$relative] = $true
                    $record = $state.existed.PSObject.Properties[$relative]
                    if (!$record) { throw "Journal lacks prior-existence record: $relative" }
                    $existed[$relative] = [bool]$record.Value
                    if ($existed[$relative]) {
                        $saved = Join-Path (Join-Path $stage 'backup') $relative
                        if (!(Test-Path -LiteralPath $saved -PathType Leaf)) { throw "Missing verified backup: $relative" }
                        $recordHash = $state.backupHashes.PSObject.Properties[$relative]
                        if (!$recordHash -or $recordHash.Value -notmatch '^[a-fA-F0-9]{64}$' -or (Get-UpdateSha256 $saved) -ne $recordHash.Value) { throw "Backup SHA-256 mismatch: $relative" }
                        $backupHashes[$relative] = $recordHash.Value
                        $validBackup[$relative] = $saved
                    }
                }
                Restore-Files
            }
            foreach ($relative in @($state.files | Where-Object { $_ })) {
                Assert-RelativePath $relative
                if ($relative -notin $allowed) { throw "Unexpected path in update journal: $relative" }
                foreach ($suffix in '.new','.restore') {
                    $pending = (Join-Path $root $relative) + $suffix
                    if (Test-Path -LiteralPath $pending -PathType Leaf) { Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue }
                }
            }
            Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction Stop
            try {
                Assert-NoOtherBuilder
                Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -ErrorAction Stop
            } catch {
                [Console]::Error.WriteLine("Relaunch after recovery failed: $($_.Exception.Message)")
            }
            exit 0
        } catch {
            [Console]::Error.WriteLine($_.Exception.ToString())
            exit 1
        } finally {
            $lock.Dispose()
        }
    }
    try {
    # First action under the lock: mark the helper active so recovery can trust the journal phase.
    $existing = Read-Journal
    if ($existing) { $ownerPid = [int]$existing.ownerPid }
    $helperPid = $PID
    $phase = 'started'
    Save-Journal
    $deadline = [DateTime]::UtcNow.AddMinutes(2)
    while (Get-Process -Id $processId -ErrorAction SilentlyContinue) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Application did not exit before the update deadline' }
        Start-Sleep -Milliseconds 300
    }
    Assert-NoOtherBuilder
    foreach ($relative in $files) {
        Assert-RelativePath $relative
        $source = Join-Path (Join-Path $stage 'new') $relative
        $target = Join-Path $root $relative
        $saved = Join-Path $backup $relative
        if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw "Staged file is missing: $relative" }
        $entry=$hashes.PSObject.Properties[$relative]
        if (!$entry -or $entry.Value -notmatch '^[a-fA-F0-9]{64}$' -or (Get-UpdateSha256 $source) -ne $entry.Value) { throw "Staged SHA-256 mismatch: $relative" }
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $saved) | Out-Null
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
        $existed[$relative] = Test-Path -LiteralPath $target -PathType Leaf
        if ($existed[$relative]) {
            $partial = $saved + '.part'
            Copy-WithRetry $target $partial
            Assert-SameContent $target $partial
            Move-Item -LiteralPath $partial -Destination $saved -Force -ErrorAction Stop
            $backupHashes[$relative] = (Get-UpdateSha256 $target)
            $validBackup[$relative] = $saved
        }
    }
    # Complete and verify every backup before touching any installed file.
    $phase = 'backup'
    Save-Journal
    foreach ($relative in $files) {
        Assert-RelativePath $relative
        $source = Join-Path (Join-Path $stage 'new') $relative
        $target = Join-Path $root $relative
        $pending = $target + '.new'
        Copy-WithRetry $source $pending
        Assert-SameContent $source $pending
        $touched[$relative] = $true
        $phase = 'apply'
        Save-Journal
        if ($relative -eq 'drmbuildmanager.exe') { Assert-NoOtherBuilder }
        Move-WithRetry $pending $target
        Assert-SameContent $source $target
    }
    $env:DBM_UPDATE_HEALTH_FILE=$marker
    $child=Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -PassThru -ErrorAction Stop
    $deadline=[DateTime]::UtcNow.AddSeconds(45)
    while (!(Test-Path -LiteralPath $marker -PathType Leaf)) {
        if ($child.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'New application did not acknowledge WebView readiness' }
        Start-Sleep -Milliseconds 250
    }
    if ((Get-Content -LiteralPath $marker -Raw) -ne 'ready') { throw 'Invalid startup acknowledgement' }
    $env:DBM_UPDATE_HEALTH_FILE=$oldHealth
    $phase = 'committed'
    Save-Journal
} catch {
    [Console]::Error.WriteLine($_.Exception.ToString())
    $env:DBM_UPDATE_HEALTH_FILE=$oldHealth
    if ($child -and !$child.HasExited) { Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue; $child.WaitForExit(5000) | Out-Null }
    Restore-Files
    $phase = 'rolled-back'
    Save-Journal
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    try {
        Assert-NoOtherBuilder
        Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -ErrorAction Stop
    } catch {
        [Console]::Error.WriteLine("Relaunch after failed update skipped: $($_.Exception.Message)")
    }
    exit 1
}
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
} finally {
    $lock.Dispose()
}
