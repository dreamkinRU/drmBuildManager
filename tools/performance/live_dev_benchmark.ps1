[CmdletBinding()]
param(
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path,
    [string]$OutputRoot = (Join-Path $env:LOCALAPPDATA "drmBuildManager\live-dev-benchmark"),
    [ValidateRange(1, 20)]
    [int]$Iterations = 5,
    [string]$Toolchain = "1.100.1",
    [string]$Target = "x86_64-pc-windows-msvc",
    [ValidateRange(0, 128)]
    [int]$Jobs = 0,
    [switch]$SkipLaunch
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw "Windows NOT_RUN: benchmark requires native Windows 10 x64."
}
if ($Target -ne "x86_64-pc-windows-msvc") {
    throw "This benchmark supports only x86_64-pc-windows-msvc."
}

$script:Sequence = 0
$script:RunRoot = $null
$script:Stopwatch = $null
$script:TargetEnv = $Target.ToUpperInvariant().Replace("-", "_")
$script:Utf8 = [System.Text.UTF8Encoding]::new($false)

function Write-Utf8File {
    param([string]$Path, [string]$Content)
    [System.IO.File]::WriteAllText($Path, $Content, $script:Utf8)
}

function Find-MsvcLinker {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path -LiteralPath $vswhere)) {
        throw "vswhere.exe not found; install the MSVC x64 build tools before running the benchmark."
    }
    $installation = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($installation)) {
        throw "MSVC x64 toolchain not found."
    }
    $installation = $installation.Trim()
    $versionFile = Join-Path $installation "VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt"
    if (Test-Path -LiteralPath $versionFile) {
        $version = (Get-Content -LiteralPath $versionFile -Raw).Trim()
        $linker = Join-Path $installation "VC\Tools\MSVC\$version\bin\Hostx64\x64\link.exe"
        if (Test-Path -LiteralPath $linker) {
            return (Resolve-Path -LiteralPath $linker).Path
        }
    }
    $candidates = @(Get-ChildItem -LiteralPath (Join-Path $installation "VC\Tools\MSVC") -Filter link.exe -Recurse -ErrorAction Stop |
        Where-Object { $_.FullName -match "bin\\Hostx64\\x64\\link\.exe$" } |
        Sort-Object FullName -Descending)
    if ($candidates.Count -eq 0) {
        throw "link.exe not found in the MSVC installation."
    }
    return $candidates[0].FullName
}

function Find-RustLld {
    $sysroot = (& rustc "+$Toolchain" --print sysroot)
    if ($LASTEXITCODE -ne 0) {
        throw "rustc +$Toolchain --print sysroot failed."
    }
    $linker = Join-Path ($sysroot.Trim()) "lib\rustlib\$Target\bin\rust-lld.exe"
    if (-not (Test-Path -LiteralPath $linker)) {
        throw "rust-lld.exe not found in the pinned toolchain: $linker"
    }
    return (Resolve-Path -LiteralPath $linker).Path
}

function Copy-BenchmarkSource {
    param([string]$SourceRoot, [string]$Destination)
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    foreach ($name in @("Cargo.toml", "Cargo.lock", "build.rs", "tauri.conf.json", "candidate-version.txt")) {
        Copy-Item -LiteralPath (Join-Path $SourceRoot $name) -Destination $Destination -Force
    }
    foreach ($name in @("src", "ui", "icons", "capabilities")) {
        Copy-Item -LiteralPath (Join-Path $SourceRoot $name) -Destination $Destination -Recurse -Force
    }
    $repositoryRoot = Split-Path -Parent $SourceRoot
    $runRoot = Split-Path -Parent $Destination
    Copy-Item -LiteralPath (Join-Path $repositoryRoot "profiles") -Destination $runRoot -Recurse -Force
    $toolsRoot = Join-Path $runRoot "tools"
    New-Item -ItemType Directory -Path $toolsRoot -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $repositoryRoot "tools\modular") -Destination $toolsRoot -Recurse -Force
    foreach ($cargoConfig in @((Join-Path $repositoryRoot ".cargo"), (Join-Path $SourceRoot ".cargo"))) {
        if (Test-Path -LiteralPath $cargoConfig) {
            $cargoDestination = if ($cargoConfig.StartsWith($SourceRoot)) { $Destination } else { $runRoot }
            Copy-Item -LiteralPath $cargoConfig -Destination $cargoDestination -Recurse -Force
        }
    }
    $main = Join-Path $Destination "src\main.rs"
    Add-Content -LiteralPath $main -Value "`nmod live_dev_benchmark_probe;" -Encoding ASCII
    Set-ProbeValue -SourceRoot $Destination -Value 0
}

function Set-ProbeValue {
    param([string]$SourceRoot, [int]$Value)
    $probe = Join-Path $SourceRoot "src\live_dev_benchmark_probe.rs"
    Write-Utf8File -Path $probe -Content "pub const LIVE_DEV_BENCHMARK_VALUE: u64 = $Value;`n"
}

function Get-NeutralArguments {
    param([string[]]$Arguments)
    return (($Arguments | ForEach-Object { '"' + $_ + '"' }) -join " ")
}

function Invoke-Build {
    param(
        [hashtable]$Configuration,
        [string]$SourceRoot,
        [string]$TargetDirectory,
        [string]$Kind,
        [int]$Iteration
    )
    $script:Sequence++
    $logDirectory = Join-Path $script:RunRoot ("logs\{0:D3}-{1}-{2}" -f $script:Sequence, $Configuration.Name, $Kind)
    $dataDirectory = Join-Path $logDirectory "data"
    New-Item -ItemType Directory -Path $dataDirectory -Force | Out-Null

    $env:RUSTC_WRAPPER = $script:Stopwatch
    $env:RUSTC_WORKSPACE_WRAPPER = $null
    $env:CARGO_BUILD_RUSTC = $null
    $env:RUSTFLAGS = $null
    $env:CARGO_BUILD_RUSTFLAGS = $null
    $env:CARGO_BUILD_TARGET = $null
    $env:CARGO_ENCODED_RUSTFLAGS = "-Clinker-flavor=$($Configuration.Flavor)"
    $env:DBM_BENCH_LINKER = $Configuration.LinkerPath
    $env:DBM_BENCH_LOG_DIR = $logDirectory
    $env:CARGO_TARGET_DIR = $TargetDirectory
    $env:CARGO_INCREMENTAL = "1"
    $env:CARGO_TERM_COLOR = "never"
    $env:DBM_DEV_BUILD = "1"
    $env:DBM_CONFIG_DIR = $dataDirectory
    Set-Item -Path "env:CARGO_TARGET_$($script:TargetEnv)_LINKER" -Value $script:Stopwatch
    Set-Item -Path "env:CARGO_TARGET_$($script:TargetEnv)_RUSTFLAGS" -Value $null
    if ($Jobs -gt 0) {
        $env:CARGO_BUILD_JOBS = "$Jobs"
    } else {
        $env:CARGO_BUILD_JOBS = $null
    }

    $manifest = Join-Path $SourceRoot "Cargo.toml"
    $arguments = @("+$Toolchain", "build", "--profile", "live-dev", "--locked", "--manifest-path", $manifest)
    $stdout = Join-Path $logDirectory "cargo.stdout.log"
    $stderr = Join-Path $logDirectory "cargo.stderr.log"
    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath (Get-Command cargo).Source -ArgumentList (Get-NeutralArguments $arguments) `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr -WorkingDirectory $SourceRoot -NoNewWindow -PassThru
    while (-not $process.HasExited) {
        Start-Sleep -Milliseconds 50
    }
    $process.WaitForExit()
    $stopwatch.Stop()
    $exitCode = $process.ExitCode

    $records = @(Get-ChildItem -LiteralPath $logDirectory -Filter "*.json" -File |
        ForEach-Object { Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json })
    $rustcRecords = @($records | Where-Object { $_.kind -eq "rustc" })
    $linkRecords = @($records | Where-Object { $_.kind -eq "link" })
    $rustcMs = [int64](($rustcRecords | Measure-Object -Property durationMs -Sum).Sum)
    $linkMs = [int64](($linkRecords | Measure-Object -Property durationMs -Sum).Sum)
    [int64]$rustcWithoutLinkMs = 0
    foreach ($record in $rustcRecords) {
        $nested = @($linkRecords | Where-Object { $_.wrapperPid -eq $record.pid })
        $nestedMs = [int64](($nested | Measure-Object -Property durationMs -Sum).Sum)
        $rustcWithoutLinkMs += [Math]::Max(0, [int64]$record.durationMs - $nestedMs)
    }
    $stderrText = ""
    if (Test-Path -LiteralPath $stderr) {
        $stderrText = Get-Content -LiteralPath $stderr -Raw
    }
    $compiled = ([regex]::Matches($stderrText, "(?m)^Compiling ")).Count
    $exe = Join-Path $TargetDirectory "live-dev\drmbuildmanager.exe"
    $exeBytes = $null
    if (Test-Path -LiteralPath $exe) {
        $exeBytes = (Get-Item -LiteralPath $exe).Length
    }
    $result = @{
        kind = $Kind
        iteration = $Iteration
        exitCode = $exitCode
        cargoMs = [int64]$stopwatch.ElapsedMilliseconds
        rustcMs = $rustcMs
        rustcWithoutLinkMs = $rustcWithoutLinkMs
        linkMs = $linkMs
        rustcCount = $rustcRecords.Count
        linkCount = $linkRecords.Count
        compiledCrates = $compiled
        exeBytes = $exeBytes
        incrementalDirectory = Test-Path -LiteralPath (Join-Path $TargetDirectory "live-dev\incremental")
        peakMemoryMiB = $null
        peakMemoryStatus = "NOT_MEASURED"
        logDirectory = $logDirectory
    }
    if ($exitCode -ne 0) {
        Write-Utf8File -Path (Join-Path $logDirectory "result.json") -Content ($result | ConvertTo-Json -Depth 8)
        throw "$($Configuration.Name) $Kind failed with exit code $exitCode; log: $logDirectory"
    }
    if (-not (Test-Path -LiteralPath $exe)) {
        throw "$($Configuration.Name) $Kind succeeded but EXE is missing: $exe"
    }
    return $result
}

function Test-ExeLaunch {
    param([string]$Exe, [string]$ConfigurationName)
    $launchData = Join-Path $script:RunRoot "launch-$ConfigurationName"
    New-Item -ItemType Directory -Path $launchData -Force | Out-Null
    $env:DBM_CONFIG_DIR = $launchData
    $env:DBM_DEV_BUILD = $null
    $env:DBM_DEV_SESSION = $null
    $process = Start-Process -FilePath $Exe -PassThru
    Start-Sleep -Seconds 3
    $running = -not $process.HasExited
    if ($running) {
        $process.CloseMainWindow() | Out-Null
        Start-Sleep -Milliseconds 1500
        if (-not $process.HasExited) {
            $process.Kill()
        }
        $process.WaitForExit()
    }
    return @{
        status = if ($running) { "PASS" } else { "FAIL" }
        runningAfter3s = $running
        note = "Smoke launch only; not physical acceptance."
    }
}

function Get-MetricSummary {
    param([object[]]$Records, [string]$Property)
    $values = @($Records | Where-Object { $_.exitCode -eq 0 } | ForEach-Object { [double]$_.$Property } | Sort-Object)
    if ($values.Count -eq 0) {
        return @{ count = 0; status = "NOT_RUN"; median = $null; min = $null; max = $null }
    }
    $middle = [int]($values.Count / 2)
    $median = $values[$middle]
    if ($values.Count % 2 -eq 0) {
        $median = ($values[$middle - 1] + $values[$middle]) / 2
    }
    return @{
        count = $values.Count
        status = "PASS"
        median = $median
        min = $values[0]
        max = $values[-1]
    }
}

function Get-ConfigurationSummary {
    param([object[]]$Records, [string]$Kind)
    $selected = @($Records | Where-Object { $_.kind -eq $Kind })
    return @{
        cargoMs = Get-MetricSummary -Records $selected -Property "cargoMs"
        rustcMs = Get-MetricSummary -Records $selected -Property "rustcMs"
        rustcWithoutLinkMs = Get-MetricSummary -Records $selected -Property "rustcWithoutLinkMs"
        linkMs = Get-MetricSummary -Records $selected -Property "linkMs"
    }
}

function Format-Metric {
    param($Metric)
    if ($null -eq $Metric -or $Metric.count -eq 0) {
        return "NOT_RUN"
    }
    return ("{0:0.##}/{1:0.##}/{2:0.##}" -f $Metric.median, $Metric.min, $Metric.max)
}

function Assert-NeutralCargoConfiguration {
    param([string]$SourceRoot)
    $configs = @()
    $directory = (Resolve-Path -LiteralPath $SourceRoot).Path
    while ($true) {
        $configs += Join-Path $directory ".cargo\config.toml"
        $configs += Join-Path $directory ".cargo\config"
        $parent = Split-Path -Parent $directory
        if ([string]::IsNullOrEmpty($parent) -or $parent -eq $directory) {
            break
        }
        $directory = $parent
    }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
    $configs += Join-Path $cargoHome "config.toml"
    $configs += Join-Path $cargoHome "config"
    foreach ($config in @($configs | Sort-Object -Unique)) {
        if ((Test-Path -LiteralPath $config) -and ((Get-Content -LiteralPath $config -Raw) -match "(?i)linker|rustflags")) {
            throw "Cargo config contains linker/rustflags; benchmark requires a neutral configuration: $config"
        }
    }
}

$source = Join-Path $RepoRoot "portable-next"
if (-not (Test-Path -LiteralPath (Join-Path $source "Cargo.toml"))) {
    throw "portable-next not found under $RepoRoot"
}
$rustcVerbose = @(& rustc "+$Toolchain" -vV)
if ($LASTEXITCODE -ne 0) {
    throw "Rust toolchain $Toolchain is unavailable."
}
$hostLine = @($rustcVerbose | Where-Object { $_.StartsWith("host: ") })[0]
if ($hostLine -ne "host: $Target") {
    throw "Benchmark host is $hostLine, expected host: $Target"
}
$cargoVersion = (& cargo "+$Toolchain" --version)
if ($LASTEXITCODE -ne 0) {
    throw "Cargo toolchain $Toolchain is unavailable."
}
$sourceSha = (& git -C $RepoRoot rev-parse HEAD)
$sourceTreeSha = (& git -C $RepoRoot rev-parse "HEAD^{tree}")
if ($LASTEXITCODE -ne 0 -or $sourceSha -notmatch "^[a-f0-9]{40}$" -or $sourceTreeSha -notmatch "^[a-f0-9]{40}$") {
    throw "Cannot identify the benchmark source revision."
}
$sourceStatus = (& git -C $RepoRoot status --porcelain | Out-String)
if ($LASTEXITCODE -ne 0) {
    throw "Cannot inspect the benchmark source status."
}
$sha256 = [System.Security.Cryptography.SHA256]::Create()
$sourceStatusSha256 = [BitConverter]::ToString($sha256.ComputeHash($script:Utf8.GetBytes($sourceStatus))).Replace("-", "").ToLowerInvariant()
$sha256.Dispose()
$runName = "run-{0:yyyyMMdd-HHmmss}-{1}" -f (Get-Date), ([guid]::NewGuid().ToString("N").Substring(0, 8))
$script:RunRoot = Join-Path $OutputRoot $runName
New-Item -ItemType Directory -Path $script:RunRoot -Force | Out-Null
$benchmarkSource = Join-Path $script:RunRoot "source"
Copy-BenchmarkSource -SourceRoot $source -Destination $benchmarkSource
Assert-NeutralCargoConfiguration -SourceRoot $benchmarkSource
$script:Stopwatch = Join-Path $script:RunRoot "dbm-build-stopwatch.exe"
$stopwatchSource = Join-Path $PSScriptRoot "rust_build_stopwatch.rs"
& rustc "+$Toolchain" --edition 2021 $stopwatchSource -o $script:Stopwatch
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $script:Stopwatch)) {
    throw "Failed to compile rust_build_stopwatch.rs"
}

$startedAt = Get-Date
$results = @()
foreach ($definition in @(
    @{ Name = "msvc"; Flavor = "msvc"; Finder = "Find-MsvcLinker" },
    @{ Name = "rust-lld"; Flavor = "lld-link"; Finder = "Find-RustLld" }
)) {
    $records = @()
    $configurationResult = @{
        name = $definition.Name
        flavor = $definition.Flavor
        status = "PASS"
        linkerPath = $null
        linkerVersion = $null
        records = $records
        launch = $null
        error = $null
    }
    try {
        $linker = & $definition.Finder
        $configurationResult.linkerPath = $linker
        if ($definition.Name -eq "rust-lld") {
            $configurationResult.linkerVersion = (& $linker -flavor link --version | Out-String).Trim()
            if ($LASTEXITCODE -ne 0) {
                throw "rust-lld.exe version probe failed."
            }
        } else {
            $configurationResult.linkerVersion = (Get-Item -LiteralPath $linker).VersionInfo.ProductVersion
        }
        $configuration = @{
            Name = $definition.Name
            Flavor = $definition.Flavor
            LinkerPath = $linker
        }
        $targetDirectory = Join-Path $script:RunRoot "target-$($definition.Name)"
        Set-ProbeValue -SourceRoot $benchmarkSource -Value 0
        $records += Invoke-Build -Configuration $configuration -SourceRoot $benchmarkSource -TargetDirectory $targetDirectory -Kind "cold" -Iteration 0
        $records += Invoke-Build -Configuration $configuration -SourceRoot $benchmarkSource -TargetDirectory $targetDirectory -Kind "noop" -Iteration 0
        for ($iteration = 1; $iteration -le $Iterations; $iteration++) {
            Set-ProbeValue -SourceRoot $benchmarkSource -Value $iteration
            $records += Invoke-Build -Configuration $configuration -SourceRoot $benchmarkSource -TargetDirectory $targetDirectory -Kind "incremental" -Iteration $iteration
            $records += Invoke-Build -Configuration $configuration -SourceRoot $benchmarkSource -TargetDirectory $targetDirectory -Kind "noop" -Iteration $iteration
        }
        $configurationResult.records = $records
        $configurationResult.summary = @{
            cold = Get-ConfigurationSummary -Records $records -Kind "cold"
            noop = Get-ConfigurationSummary -Records $records -Kind "noop"
            incremental = Get-ConfigurationSummary -Records $records -Kind "incremental"
        }
        $exe = Join-Path $targetDirectory "live-dev\drmbuildmanager.exe"
        $configurationResult.exeBytes = (Get-Item -LiteralPath $exe).Length
        $configurationResult.exeSha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        if ($SkipLaunch) {
            $configurationResult.launch = @{ status = "NOT_RUN"; note = "SkipLaunch was specified." }
        } else {
            $configurationResult.launch = Test-ExeLaunch -Exe $exe -ConfigurationName $definition.Name
            if ($configurationResult.launch.status -ne "PASS") {
                $configurationResult.status = "FAIL"
            }
        }
    } catch {
        $configurationResult.status = "NOT_RUN"
        $configurationResult.error = $_.Exception.Message
        $configurationResult.records = $records
    }
    $results += $configurationResult
}

$env:RUSTC_WRAPPER = $null
$env:DBM_BENCH_LINKER = $null
$env:DBM_BENCH_LOG_DIR = $null
$env:DBM_BENCH_RUSTC_WRAPPER_PID = $null
$env:CARGO_ENCODED_RUSTFLAGS = $null
$env:CARGO_TARGET_DIR = $null
$env:DBM_DEV_BUILD = $null

$incompleteCount = @($results | Where-Object { $_.status -ne "PASS" -or ($null -ne $_.launch -and $_.launch.status -eq "NOT_RUN") }).Count
$report = @{
    schema = 1
    status = if ($incompleteCount -eq 0) { "PASS" } else { "PARTIAL" }
    windowsStatus = "RUN"
    startedAt = $startedAt.ToUniversalTime().ToString("o")
    finishedAt = (Get-Date).ToUniversalTime().ToString("o")
    rustc = ($rustcVerbose -join "`n")
    cargo = $cargoVersion
    sourceSha = $sourceSha
    sourceTreeSha = $sourceTreeSha
    sourceDirty = [bool]$sourceStatus.Trim()
    sourceStatusSha256 = $sourceStatusSha256
    target = $Target
    jobs = $Jobs
    logicalProcessors = [Environment]::ProcessorCount
    iterations = $Iterations
    profile = @{
        name = "live-dev"
        inherits = "dev"
        optLevel = 0
        debug = 0
        incremental = $true
        codegenUnits = 256
        lto = $false
        panic = "unwind (inherited from dev)"
        strip = "none (inherited from dev)"
        buildOverride = @{ optLevel = 0; debug = 0 }
    }
    metricDefinitions = @{
        cargoMs = "Cargo process wall time"
        rustcMs = "Sum of rustc wrapper wall durations; parallel invocations are not wall-time additive"
        rustcWithoutLinkMs = "For each rustc invocation: max(0, rustc wall - nested linker wall)"
        linkMs = "Sum of linker wrapper wall durations"
        peakMemoryMiB = "null: NOT_MEASURED; no Job Object peak-memory counter in this script"
        format = "median/min/max; cold and no-op are reported separately from incremental"
    }
    configurations = $results
    notes = @(
        "The benchmark copies portable-next and changes only the copy; user sources and existing target caches are not cleaned.",
        "Both configurations use the same source path and identical probe values; target directories are isolated.",
        "Local report.json and logs can contain private paths and must not be published without review.",
        "Configuration order is fixed: msvc then rust-lld; thermal and background-load effects are not randomized."
    )
}
$reportPath = Join-Path $script:RunRoot "report.json"
Write-Utf8File -Path $reportPath -Content ($report | ConvertTo-Json -Depth 16)

$lines = @(
    "# Live DEV Rust benchmark",
    "",
    "Статус: $($report.status); Windows: RUN; Rust: $Toolchain; target: $Target; iterations: $Iterations.",
    "",
    "В ячейках: медиана/минимум/максимум, мс. Cold и no-op не смешиваются с incremental.",
    "",
    "| Linker | Cold Cargo | No-op Cargo | Incremental Cargo | Incremental rustc без link | Incremental link | EXE bytes | Launch |",
    "|---|---:|---:|---:|---:|---:|---:|---|"
)
foreach ($result in $results) {
    if ($null -eq $result.summary) {
        $lines += "| $($result.name) | NOT_RUN | NOT_RUN | NOT_RUN | NOT_RUN | NOT_RUN | — | $($result.status) |"
        continue
    }
    $launchStatus = if ($null -eq $result.launch) { $result.status } else { $result.launch.status }
    $lines += "| $($result.name) | $(Format-Metric $result.summary.cold.cargoMs) | $(Format-Metric $result.summary.noop.cargoMs) | $(Format-Metric $result.summary.incremental.cargoMs) | $(Format-Metric $result.summary.incremental.rustcWithoutLinkMs) | $(Format-Metric $result.summary.incremental.linkMs) | $($result.exeBytes) | $launchStatus |"
}
$lines += @(
    "",
    "Пиковое потребление памяти: NOT_MEASURED (null), отдельный Job Object счётчик не используется.",
    "Запуск EXE — только smoke-проверка, не физическая приёмка. Локальные report.json и logs могут содержать частные пути.",
    ""
)
$summaryPath = Join-Path $script:RunRoot "summary.md"
Write-Utf8File -Path $summaryPath -Content ($lines -join "`n")
Write-Host "Report: $reportPath"
Write-Host "Summary: $summaryPath"
if ($report.status -ne "PASS") {
    exit 2
}
