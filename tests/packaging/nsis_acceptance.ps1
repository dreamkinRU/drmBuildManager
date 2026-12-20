#Requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSha256,
    [Parameter(Mandatory)][string]$SmokeExecutable,
    [Parameter(Mandatory)][string]$Uninstaller,
    [Parameter(Mandatory)][string]$UserData,
    [switch]$Execute,
    [switch]$DisposableVmConfirmed
)
$ErrorActionPreference = 'Stop'
$script:logs = $null
$script:journal = $null

function Write-Result([string]$Status, [string]$Message, [string]$RunRoot, [string]$Digest, [int]$ExitCode) {
    $state = 'FAILED'
    if ($Status -eq 'PASS') { $state = 'SUCCESS' }
    elseif ($Status -eq 'NOT RUN') { $state = 'BLOCKED' }
    $stageStatus = 'NOT RUN'
    if ($Status -eq 'PASS') { $stageStatus = 'PASS' }
    $result = [ordered]@{
        schema_version = 1
        command = 'nsis-acceptance'
        status = $Status
        state = $state
        installer_sha256 = $Digest
        run_root = $RunRoot
        message = $Message
        acceptance = @{
            installer = $stageStatus
            smoke = $stageStatus
            uninstall = $stageStatus
            user_data_preservation = $stageStatus
            product = 'NOT RUN'
        }
        warnings = @('DisposableVmConfirmed is operator attestation, not technical VM or host-share detection.')
        exit_code = $ExitCode
    }
    $result | ConvertTo-Json -Depth 8 -Compress | Write-Output
}

function Snapshot([string]$Path) {
    if (!(Test-Path -LiteralPath $Path)) { return 'ABSENT' }
    $root = Get-Item -LiteralPath $Path -Force
    if (!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'User data root must be a non-reparse directory.'
    }
    $rows = [System.Collections.Generic.List[string]]::new()
    $rows.Add('PRESENT')
    $pending = [System.Collections.Generic.Queue[string]]::new()
    $pending.Enqueue($root.FullName)
    while ($pending.Count -gt 0) {
        $current = $pending.Dequeue()
        foreach ($item in (Get-ChildItem -LiteralPath $current -Force | Sort-Object FullName)) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse point in user data tree.' }
            $relative = $item.FullName.Substring($root.FullName.Length).Replace('\','/')
            if ($item.PSIsContainer) {
                $rows.Add("D:$relative")
                $pending.Enqueue($item.FullName)
            } else {
                $digest = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
                $rows.Add("F:${relative}:$digest")
            }
        }
    }
    return (($rows | Sort-Object) -join [Environment]::NewLine)
}

function ChildPath([string]$Root, [string]$Relative) {
    if ([IO.Path]::IsPathRooted($Relative) -or $Relative -match '(^|[\\/])\.\.([\\/]|$)|:') {
        throw 'Expected a safe relative path.'
    }
    $base = [IO.Path]::GetFullPath($Root).TrimEnd([IO.Path]::DirectorySeparatorChar)
    $candidate = [IO.Path]::GetFullPath((Join-Path $base $Relative))
    $prefix = $base + [IO.Path]::DirectorySeparatorChar
    if (!$candidate.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Path escapes install root.'
    }
    return $candidate
}

function Invoke-Checked([string]$File, [string[]]$Arguments, [string]$Stage, [string]$WorkingDirectory = '') {
    if (!(Test-Path -LiteralPath $File -PathType Leaf)) { throw "$Stage executable is missing." }
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = [IO.Path]::GetFullPath($File)
    $start.WorkingDirectory = if ($WorkingDirectory) { $WorkingDirectory } else { Split-Path -Parent $start.FileName }
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in $Arguments) { [void]$start.ArgumentList.Add($argument) }

    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    $timer = [Diagnostics.Stopwatch]::StartNew()
    if (!$process.Start()) { throw "$Stage process failed to start." }
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()
    $timedOut = !$process.WaitForExit(120000)
    if ($timedOut) {
        try {
            $process.Kill($true)
            if (!$process.WaitForExit(10000)) {
                throw 'Process tree did not terminate within the 10-second confirmation window.'
            }
        } catch {
            $process.Dispose()
            throw "Timeout occurred and process-tree termination could not be confirmed: $($_.Exception.Message)"
        }
    }
    $stdout = $stdoutTask.GetAwaiter().GetResult()
    $stderr = $stderrTask.GetAwaiter().GetResult()
    [IO.File]::WriteAllText((Join-Path $script:logs "$Stage.out"), $stdout, [Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllText((Join-Path $script:logs "$Stage.err"), $stderr, [Text.UTF8Encoding]::new($false))
    $timer.Stop()
    Add-Content -LiteralPath $script:journal -Value "$Stage exit=$($process.ExitCode) duration_ms=$($timer.ElapsedMilliseconds) timeout=$timedOut"
    $exit = $process.ExitCode
    $process.Dispose()
    if ($timedOut) { throw "$Stage timed out after 120 seconds; owned process tree was terminated." }
    if ($exit -ne 0) { throw "$Stage returned exit code $exit." }
}

$runRoot = $null
$digest = $null
try {
    $source = (Get-Item -LiteralPath $Installer -ErrorAction Stop).FullName
    if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Installer is not a file.' }
    $digest = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($digest -ne $ExpectedSha256) { throw 'Installer SHA-256 mismatch.' }

    if (!$Execute) {
        Write-Result 'NOT RUN' 'Dry-run validated installer hash and target plan only; no installation attempted.' $null $digest 0
        exit 0
    }
    if (!$DisposableVmConfirmed) { throw 'Execution requires -DisposableVmConfirmed operator attestation for a disposable Windows VM.' }

    $before = Snapshot $UserData
    $runRoot = Join-Path ([IO.Path]::GetTempPath()) ('dbm-nsis-' + [guid]::NewGuid().ToString('N'))
    $target = Join-Path $runRoot 'install'
    $smoke = ChildPath $target $SmokeExecutable
    $remove = ChildPath $target $Uninstaller
    $script:logs = Join-Path $runRoot 'logs'
    New-Item -ItemType Directory -Path $script:logs -Force | Out-Null
    $script:journal = Join-Path $script:logs 'journal.txt'
    Set-Content -LiteralPath (Join-Path $runRoot '.dbm-owned') -Value $runRoot
    Set-Content -LiteralPath $script:journal -Value "installer_sha256=$digest"

    $stagedInstaller = Join-Path $runRoot 'installer.exe'
    Copy-Item -LiteralPath $source -Destination $stagedInstaller
    if ((Get-FileHash -LiteralPath $stagedInstaller -Algorithm SHA256).Hash -ne $digest) {
        throw 'Staged installer hash mismatch.'
    }

    try {
        Invoke-Checked $stagedInstaller @('/S', "/D=$target") 'install'
        if (!(Test-Path -LiteralPath $smoke -PathType Leaf)) { throw 'Installed smoke executable is missing.' }
        if (!(Test-Path -LiteralPath $remove -PathType Leaf)) { throw 'Installed uninstaller is missing.' }
        Invoke-Checked $smoke @('--smoke-test') 'smoke'
    } finally {
        if (Test-Path -LiteralPath $remove -PathType Leaf) {
            Invoke-Checked $remove @('/S') 'uninstall' -WorkingDirectory $runRoot
        } elseif (Test-Path -LiteralPath $target) {
            throw 'Uninstaller missing after an install attempt; install target retained for inspection.'
        }
    }

    # NSIS uninstallers may re-execute a temporary child and return before that child exits.
    $uninstallWait = [Diagnostics.Stopwatch]::StartNew()
    while ((Test-Path -LiteralPath $target) -and $uninstallWait.ElapsedMilliseconds -lt 15000) {
        Start-Sleep -Milliseconds 250
    }
    if (Test-Path -LiteralPath $target) {
        $remaining = @(Get-ChildItem -LiteralPath $target -Recurse -Force -ErrorAction Stop |
            Select-Object -First 12 -ExpandProperty FullName)
        throw ("Install target remains after uninstallation; residual paths: " + ($remaining -join '; '))
    }
    if ((Snapshot $UserData) -cne $before) { throw 'User data snapshot changed.' }
    Write-Result 'PASS' 'Installer, smoke, uninstall, and user-data snapshot assertions passed.' $runRoot $digest 0
    exit 0
} catch {
    $message = $_.Exception.Message
    if ($script:journal) { Add-Content -LiteralPath $script:journal -Value "FAIL=$message" }
    Write-Result 'FAIL' $message $runRoot $digest 1
    exit 1
}
