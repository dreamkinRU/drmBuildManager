$ErrorActionPreference = 'Stop'
$root = $env:DBM_UPDATE_ROOT
$stage = $env:DBM_UPDATE_STAGE
$processId = [int]$env:DBM_UPDATE_PID
$files = @($env:DBM_UPDATE_FILES -split ';' | Where-Object { $_ })
if ([string]::IsNullOrWhiteSpace($root) -or [string]::IsNullOrWhiteSpace($stage) -or $files.Count -ne 3) { throw 'Update helper arguments are incomplete' }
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
    foreach ($relative in $files) {
        if (!$touched[$relative]) { continue }
        try {
            Assert-RelativePath $relative
            $target = Join-Path $root $relative
            if ($existed[$relative]) {
                $saved = $validBackup[$relative]
                if ($saved) { Copy-Item -LiteralPath $saved -Destination $target -Force -ErrorAction Stop }
            } elseif (Test-Path -LiteralPath $target) {
                Remove-Item -LiteralPath $target -Force -ErrorAction Stop
            }
        } catch {
            [Console]::Error.WriteLine($_.Exception.ToString())
        }
    }
}

$backup = Join-Path $stage 'backup'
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
        $touched[$relative] = $true
        Copy-WithRetry $source $target
        Assert-SameContent $source $target
    }
    Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -ErrorAction Stop
} catch {
    [Console]::Error.WriteLine($_.Exception.ToString())
    Restore-Files
    Start-Process -FilePath (Join-Path $root 'drmbuildmanager.exe') -WorkingDirectory $root -ErrorAction SilentlyContinue
    exit 1
}
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
