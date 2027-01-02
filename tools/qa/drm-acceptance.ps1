#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$BuilderRoot = '',
    [string]$StudioRoot = '',
    [string]$OutputDirectory = '',
    [ValidateRange(1, 10)][int]$Repeat = 3,
    [switch]$SelfTest,
    [switch]$PhysicalPreflight,
    [switch]$SelfDiagnostics,
    [string]$OwnerCommand = '',
    [string]$BuilderExe = '',
    [string]$StudioExe = '',
    [string]$ModelPath = '',
    [string]$DevDataPath = '',
    [string]$StableDataPath = '',
    [string]$SessionRoot = '',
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

function Assert-DataRootIsolation {
    param([string]$DevRoot, [string]$StableRoot, [string]$Session)
    foreach ($path in @($DevRoot, $StableRoot, $Session)) {
        if ([string]::IsNullOrWhiteSpace($path)) {
            throw 'DEV, Stable and session paths are required'
        }
        Assert-NoReparsePointsInExistingAncestors $path 'Data root isolation'
    }
    $devFull = [IO.Path]::GetFullPath($DevRoot)
    $stableFull = [IO.Path]::GetFullPath($StableRoot)
    $sessionFull = [IO.Path]::GetFullPath($Session)
    if ((Test-PathWithin $devFull $stableFull) -or (Test-PathWithin $stableFull $devFull)) {
        throw 'DEV and Stable data roots must not overlap'
    }
    if (-not (Test-PathWithin $devFull $sessionFull)) {
        throw 'DEV session must remain inside the DEV data root'
    }
    if (Test-PathWithin $stableFull $sessionFull) {
        throw 'DEV session must not resolve inside Stable data'
    }
    return $true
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

function Assert-NoReparsePointsInTree {
    param([string]$Path, [string]$Reason)
    Assert-NoReparsePointsInExistingAncestors $Path $Reason
    $rootItem = Assert-NotReparsePoint $Path $Reason
    if ($null -eq $rootItem) {
        throw "$Reason path does not exist: $Path"
    }
    if (-not $rootItem.PSIsContainer) {
        return
    }
    $pending = New-Object System.Collections.Stack
    $pending.Push($rootItem.FullName)
    while ($pending.Count -gt 0) {
        $current = [string]$pending.Pop()
        $currentItem = Assert-NotReparsePoint $current $Reason
        if ($null -eq $currentItem -or -not $currentItem.PSIsContainer) {
            throw "$Reason directory changed during traversal: $current"
        }
        foreach ($child in @(Get-ChildItem -LiteralPath $current -Force)) {
            $childItem = Assert-NotReparsePoint $child.FullName $Reason
            if ($null -eq $childItem) {
                throw "$Reason child does not exist: $($child.FullName)"
            }
            if ($childItem.PSIsContainer) {
                $pending.Push($childItem.FullName)
            }
        }
    }
}

function Get-TreeSnapshot {
    param([string]$Path)
    Assert-NoReparsePointsInExistingAncestors $Path 'Snapshot path'
    $item = Assert-NotReparsePoint $Path 'Snapshot path'
    if ($null -eq $item) {
        throw "Snapshot path does not exist: $Path"
    }
    $snapshot = [ordered]@{}
    if (-not $item.PSIsContainer) {
        $hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $snapshot[$item.Name] = [ordered]@{ sha256 = $hash; bytes = [long]$item.Length }
        return $snapshot
    }
    $pending = New-Object System.Collections.Stack
    $pending.Push($item.FullName)
    while ($pending.Count -gt 0) {
        $current = [string]$pending.Pop()
        $currentItem = Assert-NotReparsePoint $current 'Snapshot path'
        if ($null -eq $currentItem -or -not $currentItem.PSIsContainer) {
            throw "Snapshot directory changed during traversal: $current"
        }
        foreach ($child in @(Get-ChildItem -LiteralPath $current -Force | Sort-Object FullName)) {
            $file = Assert-NotReparsePoint $child.FullName 'Snapshot path'
            if ($null -eq $file) {
                throw "Snapshot child does not exist: $($child.FullName)"
            }
            if ($file.PSIsContainer) {
                $pending.Push($file.FullName)
                continue
            }
            $relative = Get-RelativePath $item.FullName $file.FullName
            $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $snapshot[$relative] = [ordered]@{ sha256 = $hash; bytes = [long]$file.Length }
        }
    }
    return $snapshot
}

function Get-SnapshotDigest {
    param([object]$Snapshot)
    $canonical = [ordered]@{}
    foreach ($key in @($Snapshot.Keys | Sort-Object -CaseSensitive)) {
        $canonical[$key] = $Snapshot[$key]
    }
    $json = $canonical | ConvertTo-Json -Depth 12 -Compress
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

function Get-CoreBuildInputDigest {
    param([string]$Root, [string[]]$RelativePaths, [string]$Toolchain, [string]$Target, [string]$RecipeSha256)
    if (@($RelativePaths).Count -eq 0 -or [string]::IsNullOrWhiteSpace($Toolchain) -or [string]::IsNullOrWhiteSpace($Target)) {
        throw 'Core build inputs, toolchain and target are required'
    }
    if ($RecipeSha256 -cnotmatch '^[0-9a-f]{64}$') {
        throw 'Recipe SHA-256 must be lowercase hexadecimal'
    }
    Assert-NoReparsePointsInExistingAncestors $Root 'Core input root'
    $rootFull = [IO.Path]::GetFullPath($Root)
    $files = [ordered]@{}
    foreach ($relative in $RelativePaths) {
        if ([IO.Path]::IsPathRooted($relative)) {
            throw 'Core input path must be relative'
        }
        $full = [IO.Path]::GetFullPath((Join-Path $rootFull $relative))
        if (-not (Test-PathWithin $rootFull $full)) {
            throw 'Core input path escapes its root'
        }
        Assert-NoReparsePointsInExistingAncestors $full 'Core input file'
        $item = Get-Item -LiteralPath $full -Force
        if ($item.PSIsContainer) {
            throw 'Core input must be a regular file'
        }
        $normalized = $relative.Replace('\', '/')
        $files[$normalized] = Get-FileSha256 $full
    }
    $payload = [ordered]@{
        toolchain = $Toolchain
        target = $Target
        recipeSha256 = $RecipeSha256
        files = $files
    }
    $json = $payload | ConvertTo-Json -Depth 5 -Compress
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($json))
        return ([BitConverter]::ToString($bytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $algorithm.Dispose()
    }
}

function Test-CompilationCommand {
    param([string]$Command)
    if ([string]::IsNullOrWhiteSpace($Command)) {
        return $false
    }
    $versionProbe = $Command -match '(?i)^\s*(?:rustc|cargo)(?:\.exe)?\s+(?-i:-vV|--version)\s*$'
    if ($versionProbe) {
        return $false
    }
    $compiler = $Command -match '(?i)(?:^|[\s;&|])(?:rustc|cl|clang|clang-cl)(?:\.exe)?(?:\s|$)'
    $build = $Command -match '(?i)(?:^|[\s;&|])(?:cargo(?:\.exe)?\s+(?:build|check|test|run)|cmake(?:\.exe)?\s+.*--build|msbuild(?:\.exe)?(?:\s|$)|ninja(?:\.exe)?(?:\s|$)|npm(?:\.exe)?\s+run\s+(?:build|compile))'
    $detected = $compiler -or $build
    return [bool]$detected
}

function Get-CompilationAudit {
    param([string[]]$Commands = @(), [object[]]$Receipts = @())
    $forbidden = @(foreach ($command in @($Commands)) {
        if (Test-CompilationCommand $command) {
            $command
        }
    })
    $unknown = @()
    $count = 0
    foreach ($receipt in @($Receipts)) {
        if ($null -eq $receipt -or -not $receipt.Contains('compilationCount')) {
            $unknown += 'missing compilationCount'
            continue
        }
        $value = $receipt['compilationCount']
        if (($value -isnot [int] -and $value -isnot [long]) -or $value -lt 0) {
            $unknown += 'invalid compilationCount'
            continue
        }
        $count += [int]$value
    }
    $status = 'PASS'
    if (@($forbidden).Count -gt 0 -or $count -gt 0) {
        $status = 'FAIL'
    } elseif (@($unknown).Count -gt 0 -or @($Receipts).Count -eq 0) {
        $status = 'UNKNOWN'
    }
    $observed = $null
    if (@($unknown).Count -eq 0 -and @($Receipts).Count -gt 0) {
        $observed = $count
    }
    return [ordered]@{
        status = $status
        compilationCommands = $forbidden
        unknownReceipts = $unknown
        observedCompilationCount = $observed
        receiptCount = @($Receipts).Count
    }
}

function Assert-EndpointIdentity {
    param([string]$Expected, [string]$Actual)
    if ($Expected -cne $Actual) {
        throw 'Endpoint URL does not exactly match the DEV session origin'
    }
    $uri = [Uri]$Expected
    $validHost = $uri.Host -eq '127.0.0.1' -or $uri.Host -eq '[::1]' -or $uri.Host -eq '::1'
    if ($uri.Scheme -cne 'http' -or -not $validHost -or $uri.Port -le 0 -or $uri.AbsolutePath -cnotmatch '^/[a-f0-9]{32}/$' -or
        -not [string]::IsNullOrEmpty($uri.Query) -or -not [string]::IsNullOrEmpty($uri.Fragment) -or -not [string]::IsNullOrEmpty($uri.UserInfo)) {
        throw 'Endpoint URL must be an exact loopback DEV origin'
    }
    return $true
}

function Complete-SyntheticCoreRestart {
    param([object]$State, [string]$VerifiedSha, [bool]$HealthAck, [switch]$UnexpectedExit)
    if (-not $State.Contains('pendingSha') -or -not $State.Contains('runningSha') -or -not $State.Contains('restartRequired')) {
        throw 'Synthetic lifecycle state is incomplete'
    }
    if ($UnexpectedExit) {
        $State['lastExit'] = 'unexpected'
        return $false
    }
    if ($VerifiedSha -cne $State['pendingSha'] -or -not $HealthAck) {
        $State['lastExit'] = 'rejected'
        return $false
    }
    $State['runningSha'] = $VerifiedSha
    $State['pendingSha'] = $null
    $State['restartRequired'] = $null
    $State['lastExit'] = 'healthy'
    return $true
}

function Copy-ContractFields {
    param([System.Collections.IDictionary]$Record)
    $copy = [ordered]@{}
    foreach ($key in $Record.Keys) {
        $copy[$key] = $Record[$key]
    }
    return $copy
}

function Assert-IntegratedRevisionContract {
    param([object]$Pull, [string]$SourceSha)
    if ($Pull['merged'] -ne $true -or $Pull['baseRef'] -cne 'develop') {
        throw 'Integrated develop pull request is required'
    }
    if ($Pull['mergeCommitSha'] -cne $SourceSha) {
        throw 'RC source must be the exact integrated commit'
    }
    if ($Pull['integratedReviewSha'] -cne $SourceSha) {
        throw 'Independent review must cover the exact integrated commit'
    }
    if ($Pull['mergeIdentityVerified'] -ne $true) {
        throw 'Integrated merge identity must be verified'
    }
    if ($Pull['ancestryVerified'] -ne $true -and $Pull['treeIdentityVerified'] -ne $true) {
        throw 'Integrated ancestry or exact tree identity must be verified'
    }
    if ([string]::IsNullOrWhiteSpace([string]$Pull['reviewer']) -or $Pull['reviewer'] -ceq $Pull['author']) {
        throw 'Integrated review must be independent'
    }
    return $true
}

function Assert-PhysicalEvidenceContract {
    param([object]$Evidence, [string]$ExpectedRepository, [string]$ExpectedSourceSha, [string]$ExpectedArtifactSha256, [string[]]$TrustedEvidenceAuthors, [string[]]$TrustedReviewers)
    $author = [string]$Evidence['author']
    $reviewer = [string]$Evidence['reviewer']
    if ([string]::IsNullOrWhiteSpace([string]$Evidence['sourceId'])) {
        throw 'Immutable physical evidence source ID is required'
    }
    if ($Evidence['repository'] -cne $ExpectedRepository -or $Evidence['sourceSha'] -cne $ExpectedSourceSha -or $Evidence['artifactSha256'] -cne $ExpectedArtifactSha256) {
        throw 'Physical evidence repository, source SHA or artifact digest mismatch'
    }
    if ($Evidence['status'] -cne 'PASS' -or $Evidence['windows10'] -ne $true -or $Evidence['rx7800xt'] -ne $true -or $Evidence['vulkan'] -ne $true) {
        throw 'Physical evidence requires PASS Windows 10, RX 7800 XT and Vulkan'
    }
    if (@($TrustedEvidenceAuthors) -notcontains $author -or @($TrustedReviewers) -notcontains $reviewer -or $author -ceq $reviewer) {
        throw 'Physical evidence author and independent reviewer are not trusted'
    }
    if (-not [string]::IsNullOrWhiteSpace([string]$Evidence['sourceError'])) {
        throw 'Trusted physical evidence source failed closed'
    }
    return $true
}

function Restore-BackupFile {
    param([string]$Backup, [string]$Destination, [switch]$InjectFailure, [switch]$InjectReadbackMismatch)
    Assert-NoReparsePointsInExistingAncestors $Backup 'Recovery backup'
    Assert-NoReparsePointsInExistingAncestors $Destination 'Recovery destination'
    $backupItem = Assert-NotReparsePoint $Backup 'Recovery backup'
    if ($null -eq $backupItem -or $backupItem.PSIsContainer) {
        throw 'Recovery backup must be a regular file'
    }
    $expectedHash = Get-FileSha256 $Backup
    if ($InjectFailure) {
        throw 'Injected recovery failure'
    }
    $parent = Split-Path -Parent $Destination
    if (-not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $temporary = $Destination + '.restore-' + [guid]::NewGuid().ToString('N')
    $replacementBackup = $Destination + '.restore-backup-' + [guid]::NewGuid().ToString('N')
    Assert-NoReparsePointsInExistingAncestors $temporary 'Recovery temporary file'
    Assert-NoReparsePointsInExistingAncestors $replacementBackup 'Recovery replacement backup'
    $completed = $false
    try {
        [IO.File]::Copy($Backup, $temporary, $false)
        if ((Get-FileSha256 $temporary) -cne $expectedHash) {
            throw 'Recovery temporary hash mismatch'
        }
        Assert-NoReparsePointsInExistingAncestors $Destination 'Recovery destination'
        if (Test-Path -LiteralPath $Destination) {
            $destinationItem = Assert-NotReparsePoint $Destination 'Recovery destination'
            if ($null -eq $destinationItem -or $destinationItem.PSIsContainer) {
                throw 'Recovery destination must be a regular file'
            }
            [IO.File]::Replace($temporary, $Destination, $replacementBackup)
        } else {
            [IO.File]::Move($temporary, $Destination)
        }
        if ($InjectReadbackMismatch) {
            throw 'Injected recovery readback failure'
        }
        if ((Get-FileSha256 $Destination) -cne $expectedHash) {
            throw 'Recovery readback hash mismatch'
        }
        $completed = $true
        return $expectedHash
    } finally {
        if (Test-Path -LiteralPath $temporary) {
            [IO.File]::Delete($temporary)
        }
        if ($completed -and (Test-Path -LiteralPath $replacementBackup)) {
            [IO.File]::Delete($replacementBackup)
        }
    }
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
    Assert-NoReparsePointsInTree $root 'Fixture root'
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
    Assert-NoReparsePointsInTree $root 'Fixture root'
    Assert-NotReparsePoint $markerPath 'Fixture marker' | Out-Null
    Remove-Item -LiteralPath $root -Recurse -Force
}

function New-DirectoryReparsePoint {
    param([string]$Link, [string]$Target, [ValidateSet('Auto', 'Junction', 'SymbolicLink')][string]$Kind = 'Auto')
    Assert-NoReparsePointsInExistingAncestors $Target 'Reparse fixture target'
    Assert-NoReparsePointsInExistingAncestors $Link 'Reparse fixture link'
    if ($env:OS -eq 'Windows_NT') {
        if ($Kind -eq 'SymbolicLink') {
            New-Item -ItemType SymbolicLink -Path $Link -Target $Target | Out-Null
        } else {
            New-Item -ItemType Junction -Path $Link -Target $Target | Out-Null
        }
    } else {
        if ($Kind -eq 'Junction') {
            throw 'Junction fixture requires Windows'
        }
        New-Item -ItemType SymbolicLink -Path $Link -Target $Target | Out-Null
    }
}

function Remove-OwnedDirectoryReparsePoint {
    param([string]$Link, [string]$Root)
    $full = [IO.Path]::GetFullPath($Link)
    if (-not (Test-PathWithin $Root $full)) {
        throw 'Owned reparse fixture escapes its fixture root'
    }
    $parent = Split-Path -Parent $full
    Assert-NoReparsePointsInExistingAncestors $parent 'Owned reparse fixture parent'
    $item = Get-Item -LiteralPath $full -Force
    if ((-not $item.PSIsContainer) -or (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0)) {
        throw 'Owned reparse fixture is not a directory reparse point'
    }
    [IO.Directory]::Delete($item.FullName)
    if (Test-Path -LiteralPath $full) {
        throw 'Owned reparse fixture removal failed'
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
    $evidenceClass = 'NOT_RUN'
    if ($Mode -eq 'SELF_TEST') {
        $evidenceClass = 'SYNTHETIC'
    } elseif ($Mode -eq 'PHYSICAL_PREFLIGHT') {
        $evidenceClass = 'REAL'
    }
    return [ordered]@{
        schemaVersion = '1.1'
        taskId = 'drmBuildManager#109'
        workerId = 'A4'
        generatedAt = [DateTime]::UtcNow.ToString('o')
        mode = $Mode
        status = $Status
        evidenceClass = $evidenceClass
        productAcceptance = 'NOT_RUN'
        physicalAcceptance = 'NOT_RUN'
        hardware = (Get-HardwareInventory)
        repositories = $repositories
        productGates = @(New-ProductGates)
        results = [ordered]@{ real = @(); synthetic = @(); physical = @() }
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
    foreach ($root in @($roots['scriptRoot'], $roots['builderRoot'], $roots['studioRoot'])) {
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
    # Этот путь выполняется и после ошибки предварительной проверки.
    $outputProtectedPaths = @($ProtectedPath) + @($DevDataPath, $StableDataPath, $SessionRoot)
    Assert-OutputDirectory $OutputDirectory $outputProtectedPaths
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    Assert-OutputDirectory $OutputDirectory $outputProtectedPaths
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
    $result = [ordered]@{ name = $Name; gateId = $GateId; status = 'PASS'; evidenceClass = 'SYNTHETIC'; durationMs = 0; evidence = $null; error = $null }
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
        return $null
    }
    $middle = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) {
        return [double]($sorted[$middle])
    }
    return [math]::Round(([double]($sorted[$middle - 1]) + [double]($sorted[$middle])) / 2, 3)
}

function Get-DurationStats {
    param([double[]]$Values)
    $sorted = @($Values | Sort-Object)
    $minimum = $null
    $maximum = $null
    if ($sorted.Count -gt 0) {
        $minimum = [double]$sorted[0]
        $maximum = [double]$sorted[$sorted.Count - 1]
    }
    return [ordered]@{
        repeat = $sorted.Count
        durationsMs = $sorted
        minMs = $minimum
        medianMs = (Get-Median $sorted)
        maxMs = $maximum
    }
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
            $cases += [ordered]@{ name = 'fixture-setup'; gateId = 'worktree-isolation'; status = 'FAIL'; evidenceClass = 'SYNTHETIC'; durationMs = 0; evidence = $null; error = $_.Exception.Message }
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
                $journal = Join-Path $caseRoot 'live/recovery-journal.json'
                $parents = @((Split-Path -Parent $live), (Split-Path -Parent $backup), (Split-Path -Parent $next))
                New-Item -ItemType Directory -Path $parents -Force | Out-Null
                Write-AtomicText $live 'old'
                Write-AtomicText $backup 'old'
                Write-AtomicText $next 'new'
                Write-AtomicText $journal '{"state":"prepared"}'
                $backupHash = Get-FileSha256 $backup
                $nextHash = Get-FileSha256 $next
                $message = ''
                try {
                    Restore-BackupFile $backup $live -InjectFailure | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'Injected recovery failure') {
                    throw "Recovery fault was not injected: $message"
                }
                Assert-Equal 'old' (Get-Content -LiteralPath $live -Raw) 'Failed recovery changed last-good state'
                Write-AtomicText $live 'partial'
                Write-AtomicText $journal '{"state":"interrupted"}'
                $journalHash = Get-FileSha256 $journal
                $restoredHash = Restore-BackupFile $backup $live
                Assert-Equal $backupHash $restoredHash 'Recovery returned the wrong identity'
                Assert-Equal $backupHash (Get-FileSha256 $live) 'Recovery readback mismatch'
                Assert-Equal $backupHash (Get-FileSha256 $backup) 'Backup changed'
                Assert-Equal $nextHash (Get-FileSha256 $next) 'Interrupted payload was lost'
                Assert-Equal $journalHash (Get-FileSha256 $journal) 'Recovery journal was lost'
                Write-AtomicText $live 'partial-again'
                $message = ''
                try {
                    Restore-BackupFile $backup $live -InjectReadbackMismatch | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'Injected recovery readback failure') {
                    throw "Recovery readback fault was not injected: $message"
                }
                $replacementBackups = @(Get-ChildItem -LiteralPath (Split-Path -Parent $live) -Force -File | Where-Object { $_.Name -like 'state.json.restore-backup-*' })
                Assert-Equal 1 $replacementBackups.Count 'Replacement backup was not preserved after failed readback'
                Assert-Equal 'partial-again' (Get-Content -LiteralPath $replacementBackups[0].FullName -Raw) 'Replacement backup content mismatch'
                Assert-Equal $backupHash (Get-FileSha256 $live) 'Restored destination changed after injected readback failure'
                Assert-Equal $backupHash (Get-FileSha256 $backup) 'Original backup changed after failed readback'
                return [ordered]@{ faultInjected = $true; partialWriteRecovered = $true; restored = $true; backupPreserved = $true; interruptedPayloadPreserved = $true; journalPreserved = $true; readbackFailureInjected = $true; replacementBackupPreserved = $true }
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
            $cases += Invoke-FixtureCase 'dev-stable-isolation' 'state-preservation' $root {
                param($caseRoot)
                $dev = Join-Path $caseRoot 'dev-data'
                $stable = Join-Path $caseRoot 'stable-data'
                $session = Join-Path $dev 'session'
                $appdata = Join-Path $session 'appdata'
                New-Item -ItemType Directory -Path @($stable, $appdata) -Force | Out-Null
                $stableSentinel = Join-Path $stable 'sentinel.txt'
                Write-AtomicText $stableSentinel 'stable-preserve'
                Assert-DataRootIsolation $dev $stable $session | Out-Null
                $before = Get-TreeSnapshot $stable
                Write-AtomicText (Join-Path $appdata 'history.sqlite3') 'dev-only'
                $after = Get-TreeSnapshot $stable
                Assert-JsonEqual $before $after 'DEV write changed Stable data'
                $message = ''
                try {
                    Assert-DataRootIsolation $dev $session $session | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'must not overlap') {
                    throw "DEV/Stable overlap was not rejected: $message"
                }
                $escape = [IO.Path]::GetFullPath((Join-Path $dev '../stable-data'))
                $message = ''
                try {
                    Assert-DataRootIsolation $dev $stable $escape | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'must remain inside') {
                    throw "DEV session escape was not rejected: $message"
                }
                $link = Join-Path $dev 'linked-session'
                New-DirectoryReparsePoint $link $stable
                $message = ''
                try {
                    Assert-DataRootIsolation $dev $stable $link | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'reparse') {
                    throw "DEV appdata reparse escape was not rejected: $message"
                }
                Assert-Equal 'stable-preserve' (Get-Content -LiteralPath $stableSentinel -Raw) 'Stable sentinel changed through reparse fixture'
                Remove-OwnedDirectoryReparsePoint $link $dev
                return [ordered]@{ devWriteIsolated = $true; stableUnchanged = $true; overlapRejected = $true; sessionEscapeRejected = $true; appdataReparseRejected = $true; stableDigest = (Get-SnapshotDigest $before) }
            }
            $cases += Invoke-FixtureCase 'a1-restart-contract' 'failure-recovery' $root {
                param($caseRoot)
                $prefix = '/' + ('a' * 32) + '/'
                $url = "http://127.0.0.1:4321$prefix"
                Assert-EndpointIdentity $url $url | Out-Null
                $message = ''
                try {
                    Assert-EndpointIdentity $url ($url.Replace('4321', '4322')) | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'exactly match') {
                    throw "Endpoint mismatch was not rejected: $message"
                }
                $pending = 'b' * 40
                $running = 'a' * 40
                $state = [ordered]@{ pendingSha = $pending; runningSha = $running; restartRequired = 'core'; lastExit = $null }
                $completed = Complete-SyntheticCoreRestart $state $pending $true -UnexpectedExit
                Assert-Equal $false $completed 'Unexpected exit completed a Core restart'
                Assert-Equal $pending $state['pendingSha'] 'Unexpected exit cleared pending revision'
                Assert-Equal 'core' $state['restartRequired'] 'Unexpected exit cleared restartRequired'
                $completed = Complete-SyntheticCoreRestart $state $running $true
                Assert-Equal $false $completed 'Stale binary completed a Core restart'
                Assert-Equal $pending $state['pendingSha'] 'Stale binary cleared pending revision'
                $completed = Complete-SyntheticCoreRestart $state $pending $false
                Assert-Equal $false $completed 'Missing health ack completed a Core restart'
                $completed = Complete-SyntheticCoreRestart $state $pending $true
                Assert-Equal $true $completed 'Verified binary with health ack did not complete restart'
                Assert-Equal $pending $state['runningSha'] 'Verified running SHA mismatch'
                if ($null -ne $state['pendingSha'] -or $null -ne $state['restartRequired']) {
                    throw 'Verified restart did not clear pending state'
                }
                return [ordered]@{ endpointMismatchRejected = $true; unexpectedExitPreserved = $true; staleBinaryRejected = $true; healthAckRequired = $true; verifiedRestartCompleted = $true; contractScope = 'SYNTHETIC_ONLY_NOT_A1_PRODUCT_TEST' }
            }
            $cases += Invoke-FixtureCase 'a2-build-input-contract' 'zero-compilation' $root {
                param($caseRoot)
                $source = Join-Path $caseRoot 'source'
                $ui = Join-Path $source 'portable-next/ui'
                New-Item -ItemType Directory -Path $ui -Force | Out-Null
                Write-AtomicText (Join-Path $ui 'index.html') 'index-v1'
                Write-AtomicText (Join-Path $ui 'style.css') 'style-v1'
                Write-AtomicText (Join-Path $ui 'app.js') 'app-v1'
                $recipe = Join-Path $source 'recipe.txt'
                Write-AtomicText $recipe 'recipe-v1'
                $provenance = Join-Path $source 'provenance.txt'
                Write-AtomicText $provenance 'revision-a'
                $relative = @('portable-next/ui/index.html', 'portable-next/ui/style.css', 'portable-next/ui/app.js')
                $recipeHash = Get-FileSha256 $recipe
                $before = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v1' 'x86_64-pc-windows-msvc' $recipeHash
                Write-AtomicText $provenance 'revision-b-metadata-only'
                $metadataOnly = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v1' 'x86_64-pc-windows-msvc' $recipeHash
                Assert-Equal $before $metadataOnly 'Metadata-only provenance changed build input digest'
                Write-AtomicText (Join-Path $ui 'app.js') 'app-v2'
                $frontendChanged = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v1' 'x86_64-pc-windows-msvc' $recipeHash
                if ($before -ceq $frontendChanged) {
                    throw 'Embedded frontend change did not change build input digest'
                }
                Write-AtomicText $recipe 'recipe-v2'
                $recipeChanged = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v1' 'x86_64-pc-windows-msvc' (Get-FileSha256 $recipe)
                if ($frontendChanged -ceq $recipeChanged) {
                    throw 'Recipe change did not change build input digest'
                }
                $targetChanged = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v1' 'aarch64-pc-windows-msvc' (Get-FileSha256 $recipe)
                if ($recipeChanged -ceq $targetChanged) {
                    throw 'Target change did not change build input digest'
                }
                $toolchainChanged = Get-CoreBuildInputDigest $source $relative 'rustc-synthetic-v2' 'aarch64-pc-windows-msvc' (Get-FileSha256 $recipe)
                if ($targetChanged -ceq $toolchainChanged) {
                    throw 'Toolchain change did not change build input digest'
                }
                return [ordered]@{ metadataOnlyDigestStable = $true; provenanceSeparate = $true; frontendChangeRejected = $true; recipeChangeRejected = $true; targetChangeRejected = $true; toolchainChangeRejected = $true; inputDigest = $before; contractScope = 'SYNTHETIC_ONLY_NOT_A2_PRODUCT_TEST' }
            }
            $cases += Invoke-FixtureCase 'a3-release-contract' 'independent-review' $root {
                param($caseRoot)
                $feature = 'a' * 40
                $integrated = 'b' * 40
                $artifact = 'c' * 64
                $pull = [ordered]@{
                    merged = $true
                    baseRef = 'develop'
                    headSha = $feature
                    mergeCommitSha = $integrated
                    integratedReviewSha = $integrated
                    mergeIdentityVerified = $true
                    ancestryVerified = $true
                    treeIdentityVerified = $true
                    author = 'agent'
                    reviewer = 'lead'
                }
                Assert-IntegratedRevisionContract $pull $integrated | Out-Null
                $squash = Copy-ContractFields $pull
                $squash['ancestryVerified'] = $false
                Assert-IntegratedRevisionContract $squash $integrated | Out-Null
                $stale = Copy-ContractFields $pull
                $stale['integratedReviewSha'] = $feature
                $message = ''
                try {
                    Assert-IntegratedRevisionContract $stale $integrated | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'exact integrated commit') {
                    throw "Stale integrated review was not rejected: $message"
                }
                $evidence = [ordered]@{
                    sourceId = 'issuecomment-123'
                    repository = 'dreamkinRU/drmBuildManager'
                    sourceSha = $integrated
                    artifactSha256 = $artifact
                    status = 'PASS'
                    windows10 = $true
                    rx7800xt = $true
                    vulkan = $true
                    author = 'owner'
                    reviewer = 'lead'
                    sourceError = ''
                }
                Assert-PhysicalEvidenceContract $evidence 'dreamkinRU/drmBuildManager' $integrated $artifact @('owner') @('lead') | Out-Null
                $negative = @(
                    [ordered]@{ name = 'foreign-author'; field = 'author'; value = 'attacker' },
                    [ordered]@{ name = 'wrong-sha'; field = 'sourceSha'; value = $feature },
                    [ordered]@{ name = 'digest-tamper'; field = 'artifactSha256'; value = ('d' * 64) },
                    [ordered]@{ name = 'missing-source'; field = 'sourceId'; value = '' },
                    [ordered]@{ name = 'source-error'; field = 'sourceError'; value = 'HTTP 403' },
                    [ordered]@{ name = 'self-review'; field = 'reviewer'; value = 'owner' }
                )
                foreach ($case in $negative) {
                    $candidate = Copy-ContractFields $evidence
                    $candidate[$case['field']] = $case['value']
                    $message = ''
                    try {
                        Assert-PhysicalEvidenceContract $candidate 'dreamkinRU/drmBuildManager' $integrated $artifact @('owner') @('lead') | Out-Null
                    } catch {
                        $message = $_.Exception.Message
                    }
                    if ([string]::IsNullOrWhiteSpace($message)) {
                        throw "Invalid physical evidence was accepted: $($case['name'])"
                    }
                }
                return [ordered]@{ mergeContractAccepted = $true; squashContractAccepted = $true; staleIntegratedReviewRejected = $true; negativeEvidenceCases = $negative.Count; trustedApiVerification = 'NOT_RUN'; contractScope = 'SYNTHETIC_ONLY_NOT_A3_PRODUCT_TEST' }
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
                $snapshotRoot = Join-Path $caseRoot 'snapshot'
                New-Item -ItemType Directory -Path $snapshotRoot -Force | Out-Null
                $snapshotLink = Join-Path $snapshotRoot 'nested-link'
                New-DirectoryReparsePoint $snapshotLink $target
                $message = ''
                try {
                    Get-TreeSnapshot $snapshotRoot | Out-Null
                } catch {
                    $message = $_.Exception.Message
                }
                if ($message -notmatch 'reparse') {
                    throw "Expected nested snapshot reparse rejection, actual: $message"
                }
                Assert-Equal 'preserve' (Get-Content -LiteralPath (Join-Path $target 'sentinel.txt') -Raw) 'Nested snapshot followed a reparse target'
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
                Remove-OwnedDirectoryReparsePoint $snapshotLink $caseRoot
                Remove-OwnedDirectoryReparsePoint $link $caseRoot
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
                    Remove-OwnedDirectoryReparsePoint $markerLink $fakeRoot
                } finally {
                    if (Test-Path -LiteralPath $fakeRoot) {
                        Move-Item -LiteralPath $fakeRoot -Destination (Join-Path $caseRoot 'retired-marker-fixture')
                    }
                }
                $junctionStatus = 'NOT_RUN'
                $symbolicLinkStatus = 'PASS'
                $symbolicLinkError = $null
                if ($env:OS -eq 'Windows_NT') {
                    $junctionStatus = 'PASS'
                    $symbolicLinkStatus = 'NOT_RUN'
                    $symbolicLink = Join-Path $caseRoot 'symbolic-link'
                    try {
                        New-DirectoryReparsePoint $symbolicLink $target -Kind SymbolicLink
                        $symbolicLinkStatus = 'PASS'
                    } catch {
                        $symbolicLinkStatus = 'BLOCKED'
                        $symbolicLinkError = $_.Exception.Message
                    }
                    if ($symbolicLinkStatus -eq 'PASS') {
                        $message = ''
                        try {
                            Assert-OutputDirectory -Path (Join-Path $symbolicLink 'reports') -ProtectedPaths @($protected)
                        } catch {
                            $message = $_.Exception.Message
                        }
                        if ($message -notmatch 'reparse') {
                            throw "Expected symbolic link rejection, actual: $message"
                        }
                        Remove-OwnedDirectoryReparsePoint $symbolicLink $caseRoot
                    }
                }
                $platformCoverage = 'PASS'
                if ($junctionStatus -eq 'NOT_RUN' -or $symbolicLinkStatus -eq 'NOT_RUN') {
                    $platformCoverage = 'PARTIAL'
                }
                if ($junctionStatus -eq 'BLOCKED' -or $symbolicLinkStatus -eq 'BLOCKED') {
                    $platformCoverage = 'BLOCKED'
                }
                return [ordered]@{ ancestorReparseRejected = $true; nestedSnapshotReparseRejected = $true; protectedPathOverlapRejected = $true; fixtureRootReparseRejected = $true; fixtureMarkerReparseRejected = $true; sentinelPreserved = $true; junctionStatus = $junctionStatus; symbolicLinkStatus = $symbolicLinkStatus; symbolicLinkError = $symbolicLinkError; platformCoverage = $platformCoverage }
            }
            $cases += Invoke-FixtureCase 'zero-compilation' 'zero-compilation' $root {
                param($caseRoot)
                $receipts = @(
                    [ordered]@{ name = 'warm'; compilationCount = 0 },
                    [ordered]@{ name = 'ui-only'; compilationCount = 0 }
                )
                $actualAudit = Get-CompilationAudit -Commands $script:CommandLog -Receipts $receipts
                Assert-Equal 'PASS' $actualAudit['status'] 'Harness Git commands triggered the compilation detector'
                Assert-Equal 0 $actualAudit['observedCompilationCount'] 'Synthetic warm/UI-only count mismatch'
                $negative = @('cargo build --release', 'rustc main.rs', 'cl.exe /c main.cpp', 'cmake --build out', 'msbuild app.sln', 'npm run build')
                foreach ($command in $negative) {
                    if (-not (Test-CompilationCommand $command)) {
                        throw "Compilation command was not detected: $command"
                    }
                }
                $safe = @('git status', 'rustc -vV', 'cargo --version', 'node tools/dev/builder_ui.test.mjs')
                foreach ($command in $safe) {
                    if (Test-CompilationCommand $command) {
                        throw "Non-compilation command was rejected: $command"
                    }
                }
                $unknownAudit = Get-CompilationAudit -Commands @() -Receipts @([ordered]@{ name = 'missing-counter' })
                Assert-Equal 'UNKNOWN' $unknownAudit['status'] 'Missing compile counter must be UNKNOWN'
                if ($null -ne $unknownAudit['observedCompilationCount']) {
                    throw 'Missing compile counter was converted to zero'
                }
                $failedAudit = Get-CompilationAudit -Commands @() -Receipts @([ordered]@{ name = 'compiled'; compilationCount = 1 })
                Assert-Equal 'FAIL' $failedAudit['status'] 'Observed compilation was not failed'
                Assert-Equal 1 $failedAudit['observedCompilationCount'] 'Observed compilation was hidden'
                return [ordered]@{ observedGitCommands = $script:CommandLog.Count; compilationCommands = 0; productCommandsExecuted = $false; negativeDetectorCases = $negative.Count; safeDetectorCases = $safe.Count; missingCounterIsUnknown = $true; syntheticReceiptCount = $receipts.Count }
            }
        }
        $watch.Stop()
        if ($null -ne $fixture) {
            try {
                Remove-Fixture $fixture
            } catch {
                $cases += [ordered]@{ name = 'fixture-cleanup'; gateId = 'worktree-isolation'; status = 'FAIL'; evidenceClass = 'SYNTHETIC'; durationMs = 0; evidence = $null; error = $_.Exception.Message }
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
            evidenceClass = 'SYNTHETIC'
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
    $report['results']['synthetic'] = $runs
    $stats = Get-DurationStats $durations
    $report['baseline'] = [ordered]@{
        scope = 'Synthetic fixtures only; not product performance'
        evidenceClass = 'SYNTHETIC'
        repeat = $stats['repeat']
        durationsMs = $stats['durationsMs']
        minMs = $stats['minMs']
        medianMs = $stats['medianMs']
        maxMs = $stats['maxMs']
    }
    $operationMap = [ordered]@{
        ui = 'synthetic-hot-update'
        state = 'synthetic-safe-restart'
        recovery = 'synthetic-failure-recovery'
        'a1-restart-contract' = 'synthetic-core-restart'
    }
    $operations = @()
    foreach ($entry in $operationMap.GetEnumerator()) {
        $values = @(foreach ($run in $runs) {
            foreach ($case in @($run['cases'])) {
                if ($case['name'] -eq $entry.Key -and $case['status'] -eq 'PASS') {
                    [double]$case['durationMs']
                }
            }
        })
        $operationStats = Get-DurationStats $values
        $operations += [ordered]@{
            operation = $entry.Value
            evidenceClass = 'SYNTHETIC'
            productMeasurement = $false
            repeat = $operationStats['repeat']
            durationsMs = $operationStats['durationsMs']
            minMs = $operationStats['minMs']
            medianMs = $operationStats['medianMs']
            maxMs = $operationStats['maxMs']
        }
    }
    $report['performance'] = [ordered]@{
        scope = 'Synthetic fixture durations only; product hot-update and safe-restart speed remain NOT_RUN'
        operations = $operations
    }
    $platformCoverage = 'PASS'
    foreach ($run in $runs) {
        foreach ($case in @($run['cases'])) {
            if ($case['name'] -eq 'reparse-guards' -and $null -ne $case['evidence']) {
                $value = $case['evidence']['platformCoverage']
                if ($value -eq 'BLOCKED') {
                    $platformCoverage = 'BLOCKED'
                } elseif ($value -eq 'PARTIAL' -and $platformCoverage -ne 'BLOCKED') {
                    $platformCoverage = 'PARTIAL'
                }
            }
        }
    }
    $report['platformCoverage'] = [ordered]@{
        status = $platformCoverage
        scope = 'Junction/SymbolicLink fixture coverage only; Windows physical acceptance remains NOT_RUN'
    }
    if ($platformCoverage -eq 'BLOCKED') {
        $report['status'] = 'BLOCKED'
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
    foreach ($path in @($BuilderRoot, $StudioRoot, $BuilderExe, $StudioExe, $ModelPath, $DevDataPath, $StableDataPath, $SessionRoot)) {
        if ([string]::IsNullOrWhiteSpace($path)) {
            throw 'Repository, artifact, model, DEV, Stable and session paths are required'
        }
    }
    $outputProtectedPaths = @($ProtectedPath) + @($DevDataPath, $StableDataPath, $SessionRoot)
    Assert-OutputDirectory $OutputDirectory $outputProtectedPaths
    Assert-DataRootIsolation $DevDataPath $StableDataPath $SessionRoot | Out-Null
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
    $dataSnapshots = @()
    foreach ($path in @($DevDataPath, $StableDataPath)) {
        $before = Get-TreeSnapshot $path
        $after = Get-TreeSnapshot $path
        Assert-JsonEqual $before $after 'Data root changed during read-only preflight'
        $dataSnapshots += [ordered]@{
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
    $builderVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($builderArtifact['path'])
    $report['builderDiagnostics'] = [ordered]@{
        executable = $builderArtifact
        fileVersion = $builderVersion.FileVersion
        productVersion = $builderVersion.ProductVersion
        channel = 'UNKNOWN'
        channelEvidence = 'EXE hash requires comparison with a trusted release manifest or DEV cache receipt'
        sessionRoot = (Resolve-Path -LiteralPath $SessionRoot).Path
        physicalAcceptance = 'NOT_RUN'
    }
    $report['protectedPaths'] = $protected
    $report['dataIsolation'] = [ordered]@{
        status = 'PASS'
        evidenceClass = 'REAL'
        devAndStableDistinct = $true
        sessionInsideDev = $true
        reparseAncestorsRejected = $true
        snapshots = $dataSnapshots
        physicalAcceptance = 'NOT_RUN'
    }
    $report['results']['real'] = @([ordered]@{
        name = 'read-only-physical-preflight'
        status = 'PASS'
        evidenceClass = 'REAL'
        scope = 'Inventory, Git identity and SHA-256 snapshots only; no product operation'
        physicalAcceptance = 'NOT_RUN'
    })
    $report['physicalPerformanceRequirements'] = @(
        [ordered]@{ operation = 'hot-update'; status = 'NOT_RUN'; repeat = 2; timestampsUtc = @('sourceReceivedAt', 'applyStartedAt', 'windowReadyAt'); formula = 'windowReadyAt-sourceReceivedAt' },
        [ordered]@{ operation = 'safe-restart'; status = 'NOT_RUN'; repeat = 2; timestampsUtc = @('restartRequestedAt', 'lastGoodClosedAt', 'newProcessHealthAckAt', 'stateRestoredAt'); formula = 'stateRestoredAt-restartRequestedAt' }
    )
    $report['preflightStatus'] = 'PASS'
    $report['nextAction'] = 'Выполнить ручной checklist из docs/qa/DEV_RC_ACCEPTANCE.md; этот read-only запуск не закрывает продуктовые gates'
    return $report
}

$mode = 'PLAN'
try {
    if (([int]$SelfTest.IsPresent + [int]$PhysicalPreflight.IsPresent + [int]$SelfDiagnostics.IsPresent) -gt 1) {
        throw 'SelfTest, PhysicalPreflight and SelfDiagnostics are mutually exclusive'
    }
    if ($SelfTest) {
        $mode = 'SELF_TEST'
        $report = Invoke-SelfTest
    } elseif ($SelfDiagnostics) {
        $mode = 'SELF_DIAGNOSTICS'
        if ([string]::IsNullOrWhiteSpace($BuilderExe)) { throw 'SelfDiagnostics requires BuilderExe' }
        if (-not [string]::IsNullOrWhiteSpace($OutputDirectory)) {
            throw 'SelfDiagnostics emits JSON to stdout only; omit OutputDirectory'
        }
        $artifact = Get-ArtifactIdentity $BuilderExe
        $version = [Diagnostics.FileVersionInfo]::GetVersionInfo($artifact['path'])
        $report = New-BaseReport $mode 'NOT_RUN' $false
        $report['builderDiagnostics'] = [ordered]@{
            executable = $artifact
            fileVersion = $version.FileVersion
            productVersion = $version.ProductVersion
            channel = 'UNKNOWN'
            channelEvidence = 'No trusted manifest or cache receipt compared'
            physicalAcceptance = 'NOT_RUN'
        }
        $report['diagnosticsStatus'] = 'PASS'
        Write-Output ($report | ConvertTo-Json -Depth 12)
        exit 0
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
        $reportPath = if (-not $SelfDiagnostics) { Write-Report $report $mode }
        if ($null -ne $reportPath) {
            $report['reportPath'] = $reportPath
        }
    } catch {
    }
    Write-Output ($report | ConvertTo-Json -Depth 12)
    exit 1
}
