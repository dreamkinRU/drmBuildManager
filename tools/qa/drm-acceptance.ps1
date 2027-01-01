#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$BuilderRoot = '',
    [string]$StudioRoot = '',
    [string]$OutputDirectory = '',
    [ValidateRange(1, 10)][int]$Repeat = 3,
    [switch]$SelfTest,
    [switch]$PhysicalPreflight,
    [string]$OwnerCommand = '',
    [string]$BuilderExe = '',
    [string]$StudioExe = '',
    [string]$ModelPath = '',
    [string[]]$ProtectedPath = @()
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$script:CommandLog = @()

function Assert-Equal {
    param([object]$Expected, [object]$Actual, [string]$Because)
    if ($Expected -ne $Actual) {
        throw "Expected '$Expected', actual '$Actual': $Because"
    }
}

function Assert-JsonEqual {
    param([object]$Expected, [object]$Actual, [string]$Because)
    $left = $Expected | ConvertTo-Json -Depth 12 -Compress
    $right = $Actual | ConvertTo-Json -Depth 12 -Compress
    if ($left -cne $right) {
        throw "JSON mismatch: $Because"
    }
}

function Resolve-Root {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) {
        return ''
    }
    if (Test-Path -LiteralPath $Path) {
        return (Resolve-Path -LiteralPath $Path).Path
    }
    return [IO.Path]::GetFullPath($Path)
}

function Get-RootConfiguration {
    $repository = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
    $builder = $BuilderRoot
    $studio = $StudioRoot
    if ([string]::IsNullOrWhiteSpace($builder) -and (Test-Path -LiteralPath (Join-Path $repository 'portable-next'))) {
        $builder = $repository
        if ([string]::IsNullOrWhiteSpace($studio)) {
            $studio = Join-Path (Split-Path -Parent $repository) 'drmLLMstudio'
        }
    }
    if ([string]::IsNullOrWhiteSpace($studio) -and (Test-Path -LiteralPath (Join-Path $repository 'apps/desktop'))) {
        $studio = $repository
        if ([string]::IsNullOrWhiteSpace($builder)) {
            $builder = Join-Path (Split-Path -Parent $repository) 'drmBuildManager'
        }
    }
    return [ordered]@{
        scriptRoot = $repository
        builderRoot = (Resolve-Root $builder)
        studioRoot = (Resolve-Root $studio)
    }
}

function Test-PathWithin {
    param([string]$Root, [string]$Path)
    if ([string]::IsNullOrWhiteSpace($Root)) {
        return $false
    }
    $separators = [char[]]@([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd($separators)
    $pathFull = [IO.Path]::GetFullPath($Path)
    if ($pathFull.Equals($rootFull, [StringComparison]::OrdinalIgnoreCase)) {
        return $true
    }
    return $pathFull.StartsWith($rootFull + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)
}

function Assert-NotReparsePoint {
    param([string]$Path, [string]$Reason)
    if (-not (Test-Path -LiteralPath $Path)) {
        return $null
    }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "$Reason reparse point is not accepted: $($item.FullName)"
    }
    return $item
}

function Assert-NoReparsePointsInExistingAncestors {
    param([string]$Path, [string]$Reason)
    $full = [IO.Path]::GetFullPath($Path)
    $root = [IO.Path]::GetPathRoot($full)
    if ([string]::IsNullOrWhiteSpace($root)) {
        throw "$Reason path root is unavailable: $full"
    }
    $current = $root
    $rootItem = Assert-NotReparsePoint $current $Reason
    if ($null -eq $rootItem) {
        throw "$Reason path root does not exist: $root"
    }
    $relative = $full.Substring($root.Length)
    $separators = [char[]]@([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    $segments = $relative.Split($separators, [StringSplitOptions]::RemoveEmptyEntries)
    foreach ($segment in $segments) {
        $current = Join-Path $current $segment
        $item = Assert-NotReparsePoint $current $Reason
        if ($null -eq $item) {
            return
        }
    }
}

function Get-RelativePath {
    param([string]$Root, [string]$Path)
    $separators = [char[]]@([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd($separators)
    $pathFull = [IO.Path]::GetFullPath($Path)
    if ($pathFull.Equals($rootFull, [StringComparison]::OrdinalIgnoreCase)) {
        return '.'
    }
    if (-not (Test-PathWithin $rootFull $pathFull)) {
        throw "Path escapes snapshot root: $pathFull"
    }
    return $pathFull.Substring($rootFull.Length + 1)
}

function Write-AtomicText {
    param([string]$Destination, [string]$Content)
    Assert-NoReparsePointsInExistingAncestors $Destination 'Atomic write destination'
    $parent = Split-Path -Parent $Destination
    if (-not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $temporary = $Destination + '.tmp-' + [guid]::NewGuid().ToString('N')
    $backup = $Destination + '.backup-' + [guid]::NewGuid().ToString('N')
    Assert-NoReparsePointsInExistingAncestors $temporary 'Atomic temporary file'
    Assert-NoReparsePointsInExistingAncestors $backup 'Atomic backup file'
    [IO.File]::WriteAllText($temporary, $Content)
    try {
        Assert-NoReparsePointsInExistingAncestors $Destination 'Atomic write destination'
        if (Test-Path -LiteralPath $Destination) {
            [IO.File]::Replace($temporary, $Destination, $backup)
        } else {
            [IO.File]::Move($temporary, $Destination)
        }
    } finally {
        if (Test-Path -LiteralPath $temporary) {
            [IO.File]::Delete($temporary)
        }
        if (Test-Path -LiteralPath $backup) {
            [IO.File]::Delete($backup)
        }
    }
}

function Get-TreeSnapshot {
    param([string]$Path)
    Assert-NoReparsePointsInExistingAncestors $Path 'Snapshot path'
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Reparse point is not accepted: $($item.FullName)"
    }
    $snapshot = [ordered]@{}
    if (-not $item.PSIsContainer) {
        $hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $snapshot[$item.Name] = [ordered]@{ sha256 = $hash; bytes = [long]$item.Length }
        return $snapshot
    }
    $files = @(Get-ChildItem -LiteralPath $item.FullName -Recurse -Force -File | Sort-Object FullName)
    foreach ($file in $files) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Reparse point is not accepted: $($file.FullName)"
        }
        $relative = Get-RelativePath $item.FullName $file.FullName
        $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $snapshot[$relative] = [ordered]@{ sha256 = $hash; bytes = [long]$file.Length }
    }
    return $snapshot
}

function Get-SnapshotDigest {
    param([object]$Snapshot)
    $json = $Snapshot | ConvertTo-Json -Depth 12 -Compress
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($json))
        return ([BitConverter]::ToString($bytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $algorithm.Dispose()
    }
}

function Get-FileSha256 {
    param([string]$Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Invoke-GitResult {
    param([string]$Root, [string[]]$Arguments)
    $script:CommandLog += @('git ' + ($Arguments -join ' '))
    $output = & git -C $Root @Arguments 2>&1
    $code = $LASTEXITCODE
    return [ordered]@{ exitCode = $code; output = ($output | Out-String) }
}

function Invoke-Git {
    param([string]$Root, [string[]]$Arguments)
    $result = Invoke-GitResult $Root $Arguments
    if ($result['exitCode'] -ne 0) {
        throw "git $($Arguments -join ' ') failed ($($result['exitCode'])): $($result['output'])"
    }
    return $result['output'].Trim()
}

function Initialize-GitRepository {
    param([string]$Root)
    New-Item -ItemType Directory -Path $Root -Force | Out-Null
    Invoke-Git $Root @('init') | Out-Null
    Write-AtomicText (Join-Path $Root 'tracked.txt') 'base'
    Invoke-Git $Root @('add', '--', 'tracked.txt') | Out-Null
    Invoke-Git $Root @('-c', 'user.name=DRM-QA', '-c', 'user.email=qa@example.invalid', 'commit', '-m', 'base') | Out-Null
    return (Invoke-Git $Root @('rev-parse', 'HEAD'))
}

function New-Fixture {
    $temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $id = [guid]::NewGuid().ToString('N')
    $root = Join-Path $temporaryRoot ('drm-acceptance-' + $id)
    Assert-NoReparsePointsInExistingAncestors $root 'Fixture root'
    New-Item -ItemType Directory -Path $root -Force | Out-Null
    $marker = [ordered]@{ schemaVersion = 1; id = $id } | ConvertTo-Json -Compress
    Write-AtomicText (Join-Path $root 'fixture-owner.json') $marker
    return [ordered]@{ Root = $root; Id = $id }
}

function Remove-Fixture {
    param([object]$Fixture)
    $root = [IO.Path]::GetFullPath($Fixture['Root'])
    Assert-NoReparsePointsInExistingAncestors $root 'Fixture root'
    $rootItem = Get-Item -LiteralPath $root -Force
    if (-not $rootItem.PSIsContainer) {
        throw 'Fixture root must be a directory'
    }
    $temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd([char[]]@([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar))
    $parent = [IO.Path]::GetDirectoryName($root)
    Assert-Equal $temporaryRoot $parent 'Fixture cleanup is restricted to the temporary root'
    if (-not ([IO.Path]::GetFileName($root).StartsWith('drm-acceptance-'))) {
        throw 'Fixture name is not owned by this harness'
    }
    $markerPath = Join-Path $root 'fixture-owner.json'
    Assert-NotReparsePoint $markerPath 'Fixture marker' | Out-Null
    $marker = Get-Content -LiteralPath $markerPath -Raw | ConvertFrom-Json
    Assert-Equal $Fixture['Id'] $marker.id 'Fixture owner marker mismatch'
    Assert-NoReparsePointsInExistingAncestors $root 'Fixture root'
    Assert-NotReparsePoint $markerPath 'Fixture marker' | Out-Null
    Remove-Item -LiteralPath $root -Recurse -Force
}

function New-DirectoryReparsePoint {
    param([string]$Link, [string]$Target)
    Assert-NoReparsePointsInExistingAncestors $Target 'Reparse fixture target'
    Assert-NoReparsePointsInExistingAncestors $Link 'Reparse fixture link'
    if ($env:OS -eq 'Windows_NT') {
        New-Item -ItemType Junction -Path $Link -Target $Target | Out-Null
    } else {
        New-Item -ItemType SymbolicLink -Path $Link -Target $Target | Out-Null
    }
}

function Get-HardwareInventory {
    $inventory = [ordered]@{
        status = 'UNAVAILABLE'
        os = [Environment]::OSVersion.ToString()
        platform = [Environment]::OSVersion.Platform.ToString()
        is64Bit = [Environment]::Is64BitOperatingSystem
        windows10 = $false
        rx7800xt = $false
        ramBytes = $null
        cpu = @()
        gpu = @()
    }
    if ($env:OS -ne 'Windows_NT') {
        return $inventory
    }
    try {
        $os = Get-CimInstance Win32_OperatingSystem
        $inventory['os'] = "$($os.Caption) $($os.Version) build $($os.BuildNumber)"
        $inventory['windows10'] = ($os.Caption -match 'Windows 10')
        if ($null -ne $os.TotalVisibleMemorySize) {
            $inventory['ramBytes'] = [long]$os.TotalVisibleMemorySize * 1024
        }
        $cpu = @(foreach ($item in @(Get-CimInstance Win32_Processor)) {
            [ordered]@{
                name = [string]$item.Name
                cores = $item.NumberOfCores
                logicalProcessors = $item.NumberOfLogicalProcessors
                maxClockMHz = $item.MaxClockSpeed
            }
        })
        $inventory['cpu'] = $cpu
        $gpu = @(foreach ($item in @(Get-CimInstance Win32_VideoController)) {
            $memory = $null
            if ($null -ne $item.AdapterRAM) {
                $memory = [long]$item.AdapterRAM
            }
            if (([string]$item.Name) -match 'RX\s*7800\s*XT') {
                $inventory['rx7800xt'] = $true
            }
            [ordered]@{
                name = [string]$item.Name
                driverVersion = [string]$item.DriverVersion
                adapterRAM = $memory
            }
        })
        $inventory['gpu'] = $gpu
        $inventory['status'] = 'PASS'
    } catch {
        $inventory['status'] = 'UNAVAILABLE'
        $inventory['error'] = $_.Exception.Message
    }
    return $inventory
}

function Get-RepositoryIdentity {
    param([string]$Root)
    if ([string]::IsNullOrWhiteSpace($Root) -or -not (Test-Path -LiteralPath $Root)) {
        return [ordered]@{ status = 'BLOCKED'; root = $Root; error = 'Repository root is unavailable' }
    }
    $top = Invoke-GitResult $Root @('rev-parse', '--show-toplevel')
    if ($top['exitCode'] -ne 0) {
        return [ordered]@{ status = 'BLOCKED'; root = $Root; error = $top['output'] }
    }
    $head = Invoke-GitResult $Root @('rev-parse', 'HEAD')
    $branch = Invoke-GitResult $Root @('branch', '--show-current')
    $status = Invoke-GitResult $Root @('status', '--porcelain')
    $main = Invoke-GitResult $Root @('rev-parse', '--verify', 'main')
    if ($head['exitCode'] -ne 0 -or $branch['exitCode'] -ne 0 -or $status['exitCode'] -ne 0) {
        return [ordered]@{ status = 'BLOCKED'; root = $Root; error = 'Git identity readback failed' }
    }
    $mainSha = $null
    if ($main['exitCode'] -eq 0) {
        $mainSha = $main['output'].Trim()
    }
    return [ordered]@{
        status = 'PASS'
        root = $Root
        head = $head['output'].Trim()
        branch = $branch['output'].Trim()
        dirty = (-not [string]::IsNullOrWhiteSpace($status['output']))
        main = $mainSha
    }
}

function New-ProductGates {
    $definitions = @(
        [ordered]@{ id = 'baseline-speed'; title = 'Baseline скорости'; evidence = 'Два сопоставимых журнала с точными EXE, SHA, профилем, состоянием кэша и длительностями' },
        [ordered]@{ id = 'worktree-isolation'; title = 'Изоляция worktree'; evidence = 'Отдельный worktree, неизменный dirty source и независимые HEAD/readback' },
        [ordered]@{ id = 'cache-preservation'; title = 'Сохранность кэшей'; evidence = 'Рекурсивные SHA-256 до и после; отсутствие clean/GC и потери файлов' },
        [ordered]@{ id = 'ui-update'; title = 'Обновление UI'; evidence = 'Фактическое окно, смена SHA/CSS/JS и сохранение предыдущего вида при ошибке' },
        [ordered]@{ id = 'state-preservation'; title = 'Сохранение состояния'; evidence = 'Настройки, черновик, чат и панели после безопасного перезапуска' },
        [ordered]@{ id = 'failure-recovery'; title = 'Восстановление после сбоя'; evidence = 'Прерванная операция, journal/backup и независимый readback восстановления' },
        [ordered]@{ id = 'branch-switching'; title = 'Переключение веток'; evidence = 'develop/feature SHA до и после, отказ dirty switch без потери изменений' },
        [ordered]@{ id = 'zero-compilation'; title = 'Отсутствие лишней компиляции'; evidence = 'Receipts и счётчики compile для warm/UI-only; Runtime/Shader без отдельного разрешения не собираются' },
        [ordered]@{ id = 'windows-rx-acceptance'; title = 'Windows 10 + RX 7800 XT'; evidence = 'Build ОС, драйвер GPU, фиксированный GGUF/prompt, Vulkan tokens/s, VRAM и завершённый ответ' },
        [ordered]@{ id = 'independent-review'; title = 'Независимый отчёт лиду'; evidence = 'REVIEW на exact HEAD с diff, командами, временами, рисками и ссылкой независимого ревью' }
    )
    return @(foreach ($definition in $definitions) {
        [ordered]@{
            id = $definition['id']
            title = $definition['title']
            status = 'NOT_RUN'
            requiredEvidence = $definition['evidence']
        }
    })
}

function New-BaseReport {
    param([string]$Mode, [string]$Status, [bool]$IncludeRepositories = $true)
    $roots = Get-RootConfiguration
    $repositories = @()
    if ($IncludeRepositories) {
        if (-not [string]::IsNullOrWhiteSpace($roots['builderRoot'])) {
            $builderIdentity = Get-RepositoryIdentity $roots['builderRoot']
            $repositories += @($builderIdentity)
        }
        if (-not [string]::IsNullOrWhiteSpace($roots['studioRoot'])) {
            $studioIdentity = Get-RepositoryIdentity $roots['studioRoot']
            $repositories += @($studioIdentity)
        }
    }
    return [ordered]@{
        schemaVersion = '1.0'
        taskId = 'drmBuildManager#109'
        workerId = 'A4'
        generatedAt = [DateTime]::UtcNow.ToString('o')
        mode = $Mode
        status = $Status
        productAcceptance = 'NOT_RUN'
        physicalAcceptance = 'NOT_RUN'
        hardware = (Get-HardwareInventory)
        repositories = $repositories
        productGates = @(New-ProductGates)
    }
}

function Assert-OutputDirectory {
    param([string]$Path, [string[]]$ProtectedPaths = $ProtectedPath)
    if ([string]::IsNullOrWhiteSpace($Path)) {
        return
    }
    $full = [IO.Path]::GetFullPath($Path)
    Assert-NoReparsePointsInExistingAncestors $full 'OutputDirectory'
    $roots = Get-RootConfiguration
    foreach ($root in @($roots['builderRoot'], $roots['studioRoot'])) {
        if (Test-PathWithin $root $full) {
            throw 'OutputDirectory must be outside Builder and Studio checkouts'
        }
    }
    foreach ($protected in @($ProtectedPaths)) {
        if ([string]::IsNullOrWhiteSpace($protected)) {
            continue
        }
        $protectedFull = [IO.Path]::GetFullPath($protected)
        Assert-NoReparsePointsInExistingAncestors $protectedFull 'ProtectedPath'
        if ((Test-PathWithin $protectedFull $full) -or (Test-PathWithin $full $protectedFull)) {
            throw 'OutputDirectory must not overlap ProtectedPath'
        }
    }
    if (Test-Path -LiteralPath $full) {
        $item = Get-Item -LiteralPath $full -Force
        if (-not $item.PSIsContainer) {
            throw 'OutputDirectory must be a directory'
        }
    }
}

function Write-Report {
    param([object]$Report, [string]$Mode)
    if ([string]::IsNullOrWhiteSpace($OutputDirectory)) {
        return $null
    }
    Assert-OutputDirectory $OutputDirectory $ProtectedPath
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    Assert-OutputDirectory $OutputDirectory $ProtectedPath
    $stamp = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssffffZ')
    $name = "drm-acceptance-$Mode-$stamp-$([guid]::NewGuid().ToString('N').Substring(0, 8)).json"
    $path = Join-Path $OutputDirectory $name
    $json = $Report | ConvertTo-Json -Depth 12
    Write-AtomicText $path $json
    return $path
}

function Invoke-FixtureCase {
    param([string]$Name, [string]$GateId, [string]$Root, [scriptblock]$Case)
    $caseRoot = Join-Path $Root $Name
    New-Item -ItemType Directory -Path $caseRoot -Force | Out-Null
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $result = [ordered]@{ name = $Name; gateId = $GateId; status = 'PASS'; durationMs = 0; evidence = $null; error = $null }
    try {
        $result['evidence'] = & $Case $caseRoot
    } catch {
        $result['status'] = 'FAIL'
        $result['error'] = $_.Exception.Message
    } finally {
        $watch.Stop()
        $result['durationMs'] = [math]::Round($watch.Elapsed.TotalMilliseconds, 3)
    }
    return $result
}

function Get-Median {
    param([double[]]$Values)
    $sorted = @($Values | Sort-Object)
    if ($sorted.Count -eq 0) {
        return 0
    }
    $middle = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) {
        return [double]($sorted[$middle])
    }
    return [math]::Round(([double]($sorted[$middle - 1]) + [double]($sorted[$middle])) / 2, 3)
}

function Invoke-SelfTest {
    $runs = @()
    for ($iteration = 1; $iteration -le $Repeat; $iteration++) {
        $script:CommandLog = @()
        $fixture = $null
        $cases = @()
        $watch = [Diagnostics.Stopwatch]::StartNew()
        try {
            $fixture = New-Fixture
        } catch {
            $cases += [ordered]@{ name = 'fixture-setup'; gateId = 'worktree-isolation'; status = 'FAIL'; durationMs = 0; evidence = $null; error = $_.Exception.Message }
        }
        if ($null -ne $fixture) {
            $root = $fixture['Root']
            $cases += Invoke-FixtureCase 'worktree' 'worktree-isolation' $root {
                param($caseRoot)
                $source = Join-Path $caseRoot 'source'
                $base = Initialize-GitRepository $source
                $dirty = Join-Path $source 'dirty.txt'
                Write-AtomicText $dirty 'preserve'
                $worktree = Join-Path $caseRoot 'worktree'
                Invoke-Git $source @('worktree', 'add', '--detach', $worktree, $base) | Out-Null
                Assert-Equal 'preserve' (Get-Content -LiteralPath $dirty -Raw) 'Dirty source changed'
                Assert-Equal 'base' (Get-Content -LiteralPath (Join-Path $source 'tracked.txt') -Raw) 'Source tracked file changed'
                Write-AtomicText (Join-Path $worktree 'tracked.txt') 'worktree'
                Assert-Equal 'base' (Get-Content -LiteralPath (Join-Path $source 'tracked.txt') -Raw) 'Worktree write leaked into source'
                Assert-Equal $base (Invoke-Git $source @('rev-parse', 'HEAD')) 'Source HEAD changed'
                Assert-Equal $base (Invoke-Git $worktree @('rev-parse', 'HEAD')) 'Worktree HEAD mismatch'
                return [ordered]@{ separateWorktree = $true; dirtyPreserved = $true; sourceHead = $base; worktreeHead = $base }
            }
            $cases += Invoke-FixtureCase 'cache' 'cache-preservation' $root {
                param($caseRoot)
                $cache = Join-Path $caseRoot 'cache'
                New-Item -ItemType Directory -Path (Join-Path $cache 'nested') -Force | Out-Null
                Write-AtomicText (Join-Path $cache 'blob.bin') 'cache-blob'
                Write-AtomicText (Join-Path $cache 'nested/receipt.json') '{"hit":true}'
                $before = Get-TreeSnapshot $cache
                $source = Join-Path $caseRoot 'source'
                $base = Initialize-GitRepository $source
                Invoke-Git $source @('checkout', '-b', 'feature/qa') | Out-Null
                Write-AtomicText (Join-Path $source 'tracked.txt') 'feature'
                Invoke-Git $source @('add', '--', 'tracked.txt') | Out-Null
                Invoke-Git $source @('-c', 'user.name=DRM-QA', '-c', 'user.email=qa@example.invalid', 'commit', '-m', 'feature') | Out-Null
                Invoke-Git $source @('worktree', 'add', '--detach', (Join-Path $caseRoot 'worktree'), $base) | Out-Null
                $after = Get-TreeSnapshot $cache
                Assert-JsonEqual $before $after 'Cache bytes changed'
                return [ordered]@{ files = $before.Count; digest = (Get-SnapshotDigest $before); unchanged = $true }
            }
            $cases += Invoke-FixtureCase 'ui' 'ui-update' $root {
                param($caseRoot)
                $ready = Join-Path $caseRoot 'ready.json'
                $lastGood = Join-Path $caseRoot 'last-good.json'
                $old = [ordered]@{ state = 'ready'; sha = ('a' * 40) } | ConvertTo-Json -Compress
                $new = [ordered]@{ state = 'ready'; sha = ('b' * 40) } | ConvertTo-Json -Compress
                $updating = [ordered]@{ state = 'updating'; sha = ('c' * 40) } | ConvertTo-Json -Compress
                Write-AtomicText $ready $old
                Write-AtomicText $lastGood $old
                Write-AtomicText $ready $updating
                Assert-Equal $old (Get-Content -LiteralPath $lastGood -Raw) 'Previous UI snapshot was replaced during updating'
                Write-AtomicText $ready $new
                Assert-Equal $new (Get-Content -LiteralPath $ready -Raw) 'Atomic ready readback mismatch'
                Assert-Equal $old (Get-Content -LiteralPath $lastGood -Raw) 'Last-known-good UI changed'
                return [ordered]@{ atomicReplacement = $true; previousSnapshotPreserved = $true; readySha = ('b' * 40) }
            }
            $cases += Invoke-FixtureCase 'state' 'state-preservation' $root {
                param($caseRoot)
                $state = Join-Path $caseRoot 'state.json'
                $content = [ordered]@{ chat = 'draft'; panel = 'logs'; theme = 'dark' } | ConvertTo-Json -Compress
                Write-AtomicText $state $content
                $before = Get-TreeSnapshot $state
                $restored = Join-Path $caseRoot 'restored/state.json'
                New-Item -ItemType Directory -Path (Split-Path -Parent $restored) -Force | Out-Null
                Copy-Item -LiteralPath $state -Destination $restored
                $after = Get-TreeSnapshot $state
                $restoredSnapshot = Get-TreeSnapshot $restored
                Assert-JsonEqual $before $after 'Original state changed'
                Assert-Equal (Get-SnapshotDigest $before) (Get-SnapshotDigest $restoredSnapshot) 'Restored state differs'
                return [ordered]@{ originalUnchanged = $true; restoredDigest = (Get-SnapshotDigest $before) }
            }
            $cases += Invoke-FixtureCase 'recovery' 'failure-recovery' $root {
                param($caseRoot)
                $live = Join-Path $caseRoot 'live/state.json'
                $backup = Join-Path $caseRoot 'backup/state.json'
                $next = Join-Path $caseRoot 'next/state.json'
                $parents = @((Split-Path -Parent $live), (Split-Path -Parent $backup), (Split-Path -Parent $next))
                New-Item -ItemType Directory -Path $parents -Force | Out-Null
                Write-AtomicText $live 'old'
                Write-AtomicText $backup 'old'
                Write-AtomicText $next 'new'
                $backupHash = Get-FileSha256 $backup
                $nextHash = Get-FileSha256 $next
                Copy-Item -LiteralPath $backup -Destination $live -Force
                Assert-Equal $backupHash (Get-FileSha256 $live) 'Recovery readback mismatch'
                Assert-Equal $backupHash (Get-FileSha256 $backup) 'Backup changed'
                Assert-Equal $nextHash (Get-FileSha256 $next) 'Interrupted payload was lost'
                return [ordered]@{ restored = $true; backupPreserved = $true; interruptedPayloadPreserved = $true }
            }
            $cases += Invoke-FixtureCase 'branches' 'branch-switching' $root {
                param($caseRoot)
                $source = Join-Path $caseRoot 'source'
                $base = Initialize-GitRepository $source
                $baseBranch = Invoke-Git $source @('branch', '--show-current')
                Invoke-Git $source @('checkout', '-b', 'feature/qa') | Out-Null
                Write-AtomicText (Join-Path $source 'tracked.txt') 'feature'
                Invoke-Git $source @('add', '--', 'tracked.txt') | Out-Null
                Invoke-Git $source @('-c', 'user.name=DRM-QA', '-c', 'user.email=qa@example.invalid', 'commit', '-m', 'feature') | Out-Null
                $feature = Invoke-Git $source @('rev-parse', 'HEAD')
                Invoke-Git $source @('checkout', $baseBranch) | Out-Null
                Assert-Equal 'base' (Get-Content -LiteralPath (Join-Path $source 'tracked.txt') -Raw) 'Base branch content mismatch'
                Invoke-Git $source @('checkout', 'feature/qa') | Out-Null
                Assert-Equal 'feature' (Get-Content -LiteralPath (Join-Path $source 'tracked.txt') -Raw) 'Feature branch content mismatch'
                Write-AtomicText (Join-Path $source 'tracked.txt') 'dirty'
                $rejected = Invoke-GitResult $source @('checkout', $baseBranch)
                if ($rejected['exitCode'] -eq 0) {
                    throw 'Dirty branch switch was not rejected'
                }
                Assert-Equal 'dirty' (Get-Content -LiteralPath (Join-Path $source 'tracked.txt') -Raw) 'Dirty edit was lost'
                Assert-Equal $feature (Invoke-Git $source @('rev-parse', 'HEAD')) 'HEAD changed after rejected switch'
                return [ordered]@{ baseSha = $base; featureSha = $feature; dirtySwitchRejected = $true; dirtyPreserved = $true }
            }
            $cases += Invoke-FixtureCase 'reparse-guards' 'worktree-isolation' $root {
                param($caseRoot)
                $target = Join-Path $caseRoot 'target'
                $protected = Join-Path $caseRoot 'protected'
                $directories = @($target, $protected)
                New-Item -ItemType Directory -Path $directories -Force | Out-Null
                Write-AtomicText (Join-Path $target 'sentinel.txt') 'preserve'
                $link = Join-Path $caseRoot 'linked'
                New-DirectoryReparsePoint $link $target
                $candidate = Join-Path $link 'reports'
                $message = ''
                try {
                    Assert-OutputDirectory -Path $candidate -ProtectedPaths @($protected)
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'reparse') {
                    throw "Expected ancestor reparse rejection, actual: $message"
                }
                if (Test-Path -LiteralPath $candidate) {
                    throw 'Output was created through a reparse ancestor'
                }
                $protectedCandidate = Join-Path $protected 'reports'
                $message = ''
                try {
                    Assert-OutputDirectory -Path $protectedCandidate -ProtectedPaths @($protected)
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'ProtectedPath') {
                    throw "Expected ProtectedPath rejection, actual: $message"
                }
                if (Test-Path -LiteralPath $protectedCandidate) {
                    throw 'Output was created under ProtectedPath'
                }
                $message = ''
                try {
                    Remove-Fixture ([ordered]@{ Root = $link; Id = 'invalid' })
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'reparse') {
                    throw "Expected fixture root reparse rejection, actual: $message"
                }
                Assert-Equal 'preserve' (Get-Content -LiteralPath (Join-Path $target 'sentinel.txt') -Raw) 'Reparse target changed'
                $fakeRoot = Join-Path ([IO.Path]::GetTempPath()) ('drm-acceptance-' + [guid]::NewGuid().ToString('N'))
                New-Item -ItemType Directory -Path $fakeRoot -Force | Out-Null
                try {
                    $markerTarget = Join-Path $caseRoot 'marker-target'
                    New-Item -ItemType Directory -Path $markerTarget -Force | Out-Null
                    Write-AtomicText (Join-Path $markerTarget 'sentinel.txt') 'preserve-marker'
                    $markerLink = Join-Path $fakeRoot 'fixture-owner.json'
                    New-DirectoryReparsePoint $markerLink $markerTarget
                    $message = ''
                    try {
                        Remove-Fixture ([ordered]@{ Root = $fakeRoot; Id = 'invalid' })
                    } catch {
                        $message = $_.Exception.Message
                    }
                    if ($message -notmatch 'reparse') {
                        throw "Expected fixture marker reparse rejection, actual: $message"
                    }
                    Assert-Equal 'preserve-marker' (Get-Content -LiteralPath (Join-Path $markerTarget 'sentinel.txt') -Raw) 'Marker reparse target changed'
                } finally {
                    if (Test-Path -LiteralPath $fakeRoot) {
                        Move-Item -LiteralPath $fakeRoot -Destination (Join-Path $caseRoot 'retired-marker-fixture')
                    }
                }
                return [ordered]@{ ancestorReparseRejected = $true; protectedPathOverlapRejected = $true; fixtureRootReparseRejected = $true; fixtureMarkerReparseRejected = $true; sentinelPreserved = $true }
            }
            $cases += Invoke-FixtureCase 'zero-compilation' 'zero-compilation' $root {
                param($caseRoot)
                $forbidden = @(foreach ($entry in $script:CommandLog) {
                    if ($entry -match '(?i)(^|\s)(cargo|npm|cmake|msbuild|rustc|cl|clang)(\.exe)?(\s|$)' -or $entry -match '(?i)(^|\s)(build|compile)(\s|$)') {
                        $entry
                    }
                })
                $forbiddenCount = @($forbidden).Count
                Assert-Equal 0 $forbiddenCount 'A compilation command was observed'
                return [ordered]@{ observedGitCommands = $script:CommandLog.Count; compilationCommands = 0; productCommandsExecuted = $false }
            }
        }
        $watch.Stop()
        if ($null -ne $fixture) {
            try {
                Remove-Fixture $fixture
            } catch {
                $cases += [ordered]@{ name = 'fixture-cleanup'; gateId = 'worktree-isolation'; status = 'FAIL'; durationMs = 0; evidence = $null; error = $_.Exception.Message }
            }
        }
        $runStatus = 'PASS'
        foreach ($case in $cases) {
            if ($case['status'] -ne 'PASS') {
                $runStatus = 'FAIL'
            }
        }
        $runs += [ordered]@{
            iteration = $iteration
            status = $runStatus
            durationMs = [math]::Round($watch.Elapsed.TotalMilliseconds, 3)
            cases = $cases
        }
    }
    $status = 'PASS'
    foreach ($run in $runs) {
        if ($run['status'] -ne 'PASS') {
            $status = 'FAIL'
        }
    }
    $durations = @($runs | ForEach-Object { [double]$_['durationMs'] } | Sort-Object)
    $report = New-BaseReport 'SELF_TEST' $status $false
    $report['fixtureResults'] = $runs
    $report['baseline'] = [ordered]@{
        scope = 'Synthetic fixtures only; not product performance'
        repeat = $Repeat
        durationsMs = $durations
        minMs = $(if ($durations.Count) { [double]($durations[0]) } else { 0 })
        medianMs = (Get-Median $durations)
        maxMs = $(if ($durations.Count) { [double]($durations[$durations.Count - 1]) } else { 0 })
    }
    return $report
}

function Get-ArtifactIdentity {
    param([string]$Path)
    Assert-NoReparsePointsInExistingAncestors $Path 'Artifact path'
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Artifact must be a regular file: $Path"
    }
    return [ordered]@{
        path = $item.FullName
        bytes = [long]$item.Length
        sha256 = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}

function Invoke-PhysicalPreflight {
    if ($OwnerCommand -cne 'Готовим релиз') {
        throw 'PhysicalPreflight requires the exact owner command: Готовим релиз'
    }
    if ([string]::IsNullOrWhiteSpace($OutputDirectory)) {
        throw 'PhysicalPreflight requires OutputDirectory outside both checkouts'
    }
    if (@($ProtectedPath).Count -eq 0) {
        throw 'PhysicalPreflight requires at least one ProtectedPath'
    }
    foreach ($path in @($BuilderRoot, $StudioRoot, $BuilderExe, $StudioExe, $ModelPath)) {
        if ([string]::IsNullOrWhiteSpace($path)) {
            throw 'BuilderRoot, StudioRoot, BuilderExe, StudioExe and ModelPath are required'
        }
    }
    Assert-OutputDirectory $OutputDirectory
    $hardware = Get-HardwareInventory
    if (-not $hardware['windows10'] -or -not $hardware['is64Bit']) {
        throw 'PhysicalPreflight requires Windows 10 x64'
    }
    if (-not $hardware['rx7800xt']) {
        throw 'PhysicalPreflight requires a visible AMD RX 7800 XT'
    }
    $roots = Get-RootConfiguration
    $builderIdentity = Get-RepositoryIdentity $roots['builderRoot']
    $studioIdentity = Get-RepositoryIdentity $roots['studioRoot']
    $repositories = @($builderIdentity, $studioIdentity)
    foreach ($repository in $repositories) {
        if ($repository['status'] -ne 'PASS' -or $repository['head'] -notmatch '^[0-9a-f]{40}$') {
            throw 'Repository identity readback failed'
        }
    }
    $builderArtifact = Get-ArtifactIdentity $BuilderExe
    $studioArtifact = Get-ArtifactIdentity $StudioExe
    $modelArtifact = Get-ArtifactIdentity $ModelPath
    $artifacts = @($builderArtifact, $studioArtifact, $modelArtifact)
    $protected = @()
    foreach ($path in $ProtectedPath) {
        $before = Get-TreeSnapshot $path
        $after = Get-TreeSnapshot $path
        Assert-JsonEqual $before $after 'Protected path changed during read-only preflight'
        $protected += [ordered]@{
            path = (Resolve-Path -LiteralPath $path).Path
            files = $before.Count
            digest = (Get-SnapshotDigest $before)
            unchangedDuringPreflight = $true
            scope = 'No product operation was executed between these snapshots'
        }
    }
    $report = New-BaseReport 'PHYSICAL_PREFLIGHT' 'NOT_RUN' $false
    $report['hardware'] = $hardware
    $report['repositories'] = $repositories
    $report['artifacts'] = $artifacts
    $report['protectedPaths'] = $protected
    $report['preflightStatus'] = 'PASS'
    $report['nextAction'] = 'Выполнить ручной checklist из docs/qa/DEV_RC_ACCEPTANCE.md; этот read-only запуск не закрывает продуктовые gates'
    return $report
}

$mode = 'PLAN'
try {
    if ($SelfTest -and $PhysicalPreflight) {
        throw 'SelfTest and PhysicalPreflight are mutually exclusive'
    }
    if ($SelfTest) {
        $mode = 'SELF_TEST'
        $report = Invoke-SelfTest
    } elseif ($PhysicalPreflight) {
        $mode = 'PHYSICAL_PREFLIGHT'
        $report = Invoke-PhysicalPreflight
    } else {
        $report = New-BaseReport 'PLAN' 'NOT_RUN' $true
        $report['nextAction'] = 'Запустить SelfTest для fixtures; физическая приёмка остается NOT_RUN до фактического выполнения checklist'
    }
    $reportPath = Write-Report $report $mode
    if ($null -ne $reportPath) {
        $report['reportPath'] = $reportPath
    }
    Write-Output ($report | ConvertTo-Json -Depth 12)
    if ($mode -eq 'SELF_TEST') {
        if ($report['status'] -eq 'PASS') {
            exit 0
        }
        exit 1
    }
    exit 2
} catch {
    $report = New-BaseReport $mode 'FAIL' $false
    $report['error'] = $_.Exception.Message
    try {
        $reportPath = Write-Report $report $mode
        if ($null -ne $reportPath) {
            $report['reportPath'] = $reportPath
        }
    } catch {
    }
    Write-Output ($report | ConvertTo-Json -Depth 12)
    exit 1
}
