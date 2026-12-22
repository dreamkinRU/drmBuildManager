$ErrorActionPreference = 'Stop'
$root = $env:DBM_UPDATE_ROOT
$stage = $env:DBM_UPDATE_STAGE
$processId = [int]$env:DBM_UPDATE_PID
$files = @($env:DBM_UPDATE_FILES -split ';' | Where-Object { $_ })
$hashes = $env:DBM_UPDATE_HASHES | ConvertFrom-Json
$allowed = @('drmbuildmanager.exe','profiles/drmbuildmanager/profile.json','profiles/drmllmstudio/profile.json')
if ([string]::IsNullOrWhiteSpace($root) -or [string]::IsNullOrWhiteSpace($stage) -or $files.Count -lt 1 -or $files.Count -gt 3 -or @($files | Select-Object -Unique).Count -ne $files.Count -or @($files | Where-Object { $_ -notin $allowed }).Count -ne 0) { throw 'Update helper arguments are incomplete' }
$validBackup = @{}
$existed = @{}
$touched = @{}

function Assert-RelativePath([string]$Relative) {
    if ($Relative -notmatch '^[A-Za-z0-9._/-]+$' -or $Relative.StartsWith('/') -or $Relative.Contains('..')) { throw "Unsafe update path: $Relative" }
}
function Copy-WithRetry([string]$Source, [string]$Target) {
    $lastError = $null
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        try {
            Copy-Item -LiteralPath $Source -Destination $Target -Force -ErrorAction Stop
            return
        } catch {
            $lastError = $_
            Start-Sleep -Milliseconds 250
        }
    }
    throw $lastError
}
function Assert-SameContent([string]$First, [string]$Second) {
    $firstHash = (Get-FileHash -LiteralPath $First -Algorithm SHA256).Hash
    $secondHash = (Get-FileHash -LiteralPath $Second -Algorithm SHA256).Hash
    if ($firstHash -ne $secondHash) { throw "Content hash mismatch: $First and $Second" }
}
function Restore-Files {
    $restoreFailed = $false
    foreach ($relative in $files) {
        if (!$touched[$relative]) { continue }
        try {
            Assert-RelativePath $relative
            $target = Join-Path $root $relative
            if ($existed[$relative]) {
                $saved = $validBackup[$relative]
                if (!$saved) { throw "Missing verified backup: $relative" }
                Copy-WithRetry $saved $target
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
$oldHealth = $env:DBM_UPDATE_HEALTH_FILE
# OS releases this exclusive handle even if the helper is killed.
# Keep the lock file: deleting it would introduce a race between contenders.
try {
    $lock = [System.IO.File]::Open((Join-Path $root '.app-update.lock'), [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
} catch {
    [Console]::Error.WriteLine('Another update helper owns the installation lock.')
    exit 2
}
try {
    try {
    $deadline = [DateTime]::UtcNow.AddMinutes(2)
    while (Get-Process -Id $processId -ErrorAction SilentlyContinue) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Application did not exit before the update deadline' }
        Start-Sleep -Milliseconds 300
    }
    foreach ($relative in $files) {
        Assert-RelativePath $relative
        $source = Join-Path (Join-Path $stage 'new') $relative
        $target = Join-Path $root $relative
        $saved = Join-Path $backup $relative
        if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw "Staged file is missing: $relative" }
        $entry=$hashes.PSObject.Properties[$relative]
        if (!$entry -or $entry.Value -notmatch '^[a-fA-F0-9]{64}$' -or (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $entry.Value) { throw "Staged SHA-256 mismatch: $relative" }
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $saved) | Out-Null
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
        $existed[$relative] = Test-Path -LiteralPath $target -PathType Leaf
        if ($existed[$relative]) {
            $partial = $saved + '.part'
            Copy-WithRetry $target $partial
            Assert-SameContent $target $partial
            Move-Item -LiteralPath $partial -Destination $saved -Force -ErrorAction Stop
            $validBackup[$relative] = $saved
        }
    }
    # Complete and verify every backup before touching any installed file.
    foreach ($relative in $files) {
        $source = Join-Path (Join-Path $stage 'new') $relative
        $target = Join-Path $root $relative
        $touched[$relative] = $true
        Copy-WithRetry $source $target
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
} catch {
    [Console]::Error.WriteLine($_.Exception.ToString())
    $env:DBM_UPDATE_HEALTH_FILE=$oldHealth
    if ($child -and !$child.HasExited) { Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue; $child.WaitForExit(5000) | Out-Null }
    Restore-Files
    Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -ErrorAction SilentlyContinue
    exit 1
}
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
} finally {
    $lock.Dispose()
}

