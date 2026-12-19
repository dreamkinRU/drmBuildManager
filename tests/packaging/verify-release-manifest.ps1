param([Parameter(Mandatory=$true)][string]$Destination)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-RelativePath([string]$Root, [string]$Path) {
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
    $full = [IO.Path]::GetFullPath($Path)
    if (!$full.StartsWith($rootFull, [StringComparison]::OrdinalIgnoreCase)) { throw "File outside payload root: $Path" }
    return $full.Substring($rootFull.Length).Replace('\', '/')
}
function Get-PayloadPath([string]$Root, [string]$Relative) {
    if (!$Relative -or $Relative.Contains('\') -or $Relative.StartsWith('/') -or $Relative -match '^[A-Za-z]:') { throw "Unsafe manifest path: $Relative" }
    $path = $Root
    foreach ($part in $Relative.Split('/')) {
        if ($part -in @('', '.', '..')) { throw "Unsafe manifest path: $Relative" }
        $path = Join-Path $path $part
    }
    return $path
}

$root = (Resolve-Path -LiteralPath $Destination).Path
$manifestPath = Join-Path $root 'release-manifest.json'
$evidencePath = Join-Path $root 'evidence.json'
$zipPath = Join-Path $root 'drmBuildManager-Portable-win-x64.zip'
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
$evidence = Get-Content -LiteralPath $evidencePath -Raw | ConvertFrom-Json
if ([int]$manifest.schemaVersion -ne 1) { throw 'Unsupported release manifest schema' }
if ($manifest.sourceSha -notmatch '^[a-fA-F0-9]{40}$') { throw 'Invalid source SHA in release manifest' }
if ($manifest.signature.status -ne 'UNSIGNED') { throw 'Signed release requires separate signature evidence; candidate manifest must remain UNSIGNED' }
if ($evidence.signature_status -ne $manifest.signature.status) { throw 'Signature status differs between manifest and evidence' }
foreach ($name in @('windows10', 'windows11', 'production', 'nsis')) {
    $status = $manifest.acceptance.$name
    if ($status -ne 'NOT RUN') { throw "Acceptance $name requires separate evidence; candidate manifest must remain NOT RUN" }
}

$exe = Get-Item -LiteralPath (Join-Path $root 'drmbuildmanager.exe')
$profiles = Join-Path $root 'profiles'
$actualPayload = @($exe) + @(Get-ChildItem -LiteralPath $profiles -Recurse -File)
$expectedFiles = @($manifest.files)
if ($actualPayload.Count -ne $expectedFiles.Count) { throw 'Release manifest file count mismatch' }
$actualPaths = @($actualPayload | ForEach-Object { Get-RelativePath $root $_.FullName } | Sort-Object)
$expectedPaths = @($expectedFiles | ForEach-Object { [string]$_.path } | Sort-Object)
if (($actualPaths -join "`n") -cne ($expectedPaths -join "`n")) { throw 'Release manifest paths differ from payload' }
foreach ($entry in $expectedFiles) {
    $path = Get-PayloadPath $root ([string]$entry.path)
    $file = Get-Item -LiteralPath $path
    if ([int64]$file.Length -ne [int64]$entry.bytes) { throw "Release manifest size mismatch: $($entry.path)" }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    if ($hash -ne [string]$entry.sha256) { throw "Release manifest hash mismatch: $($entry.path)" }
}
$payloadBytes = [int64]($actualPayload | Measure-Object -Property Length -Sum).Sum
if ([int64]$manifest.payloadBytes -ne $payloadBytes) { throw 'Release manifest payload size mismatch' }
if ($payloadBytes -gt [int64]$manifest.sizeLimitBytes) { throw 'Portable payload exceeds declared limit' }
$builderHash = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
if ($builderHash -ne [string]$manifest.builderSha256 -or $builderHash -ne [string]$evidence.sha256) { throw 'Builder hash differs between EXE, manifest and evidence' }

$zipItem = Get-Item -LiteralPath $zipPath
$zipHash = (Get-FileHash -LiteralPath $zipItem.FullName -Algorithm SHA256).Hash
if ($zipHash -ne [string]$evidence.zip_sha256) { throw 'ZIP hash mismatch' }
if ([int64]$zipItem.Length -ne [int64]$evidence.zip_bytes) { throw 'ZIP size mismatch' }
$manifestHash = (Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash
if ($manifestHash -ne [string]$evidence.manifest_sha256) { throw 'External manifest hash mismatch' }

Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zipItem.FullName)
try {
    $entries = @{}
    foreach ($entry in $archive.Entries) { $entries[$entry.FullName.Replace('\', '/')] = $entry }
    foreach ($required in @('drmbuildmanager.exe', 'release-manifest.json', 'profiles/drmbuildmanager/profile.json', 'profiles/drmllmstudio/profile.json')) {
        if (!$entries.Contains($required)) { throw "ZIP entry missing: $required" }
    }
    $stream = $entries['release-manifest.json'].Open()
    try {
        $sha = [Security.Cryptography.SHA256]::Create()
        try { $zipManifestHash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $sha.Dispose() }
    } finally { $stream.Dispose() }
    if ($zipManifestHash -ne $manifestHash) { throw 'ZIP manifest differs from external manifest' }
} finally {
    $archive.Dispose()
}
Write-Output "Portable package integrity: PASS ($($expectedFiles.Count) payload files; signature=$($manifest.signature.status); windows10=$($manifest.acceptance.windows10); production=$($manifest.acceptance.production))"
