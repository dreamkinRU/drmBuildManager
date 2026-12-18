param(
    [Parameter(Mandatory=$true)][string]$BuilderOutput,
    [Parameter(Mandatory=$true)][string]$ProfilesRoot,
    [Parameter(Mandatory=$true)][string]$Destination,
    [Parameter(Mandatory=$true)][string]$SourceSha,
    [string]$BuilderTree = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Assert-SourceSha([string]$Value, [string]$Name) {
    if ($Value -notmatch '^[a-fA-F0-9]{40}$') { throw "$Name must be a full Git SHA" }
}
function Write-JsonFile([string]$Path, $Value) {
    ConvertTo-Json -InputObject $Value -Depth 10 | Set-Content -LiteralPath $Path -Encoding UTF8
}
function Get-RelativePath([string]$Root, [string]$Path) {
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
    $full = [IO.Path]::GetFullPath($Path)
    if (!$full.StartsWith($rootFull, [StringComparison]::OrdinalIgnoreCase)) { throw "File outside payload root: $Path" }
    return $full.Substring($rootFull.Length).Replace('\', '/')
}

Assert-SourceSha $SourceSha 'SourceSha'
if ($BuilderTree) { Assert-SourceSha $BuilderTree 'BuilderTree' }
$builder = Join-Path $BuilderOutput 'drmbuildmanager.exe'
$checksumFile = Join-Path $BuilderOutput 'sha256.txt'
if (!(Test-Path -LiteralPath $builder -PathType Leaf)) { throw "Builder EXE missing: $builder" }
if (!(Test-Path -LiteralPath $checksumFile -PathType Leaf)) { throw "Builder checksum missing: $checksumFile" }
$builderHash = (Get-FileHash -LiteralPath $builder -Algorithm SHA256).Hash
if ($builderHash -ne (Get-Content -LiteralPath $checksumFile -Raw).Trim()) { throw 'Builder checksum mismatch before staging' }

if (Test-Path -LiteralPath $Destination) {
    $existing = @(Get-ChildItem -LiteralPath $Destination -Force | Select-Object -First 1)
    if ($existing.Count -ne 0) { throw "Staging destination is not empty: $Destination" }
} else {
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
}
$profilesDestination = Join-Path $Destination 'profiles'
$profileDirectories = @(
    (Join-Path $profilesDestination 'drmllmstudio'),
    (Join-Path $profilesDestination 'drmbuildmanager')
)
New-Item -ItemType Directory -Force -Path $profileDirectories | Out-Null
Copy-Item -LiteralPath (Join-Path $ProfilesRoot 'drmllmstudio/profile.json') -Destination (Join-Path $profilesDestination 'drmllmstudio/profile.json')
Copy-Item -LiteralPath (Join-Path $ProfilesRoot 'drmbuildmanager/profile.json') -Destination (Join-Path $profilesDestination 'drmbuildmanager/profile.json')

$exePath = Join-Path $Destination 'drmbuildmanager.exe'
Copy-Item -LiteralPath $builder -Destination $exePath
$exe = Get-Item -LiteralPath $exePath
$profileFiles = @(Get-ChildItem -LiteralPath $profilesDestination -Recurse -File | Sort-Object FullName)
if ($profileFiles.Count -ne 2) { throw "Expected two production profiles, found $($profileFiles.Count)" }
$payloadPaths = @($exePath) + @($profileFiles | ForEach-Object { $_.FullName })
$payloadBytes = [int64]($payloadPaths | ForEach-Object { (Get-Item -LiteralPath $_).Length } | Measure-Object -Sum).Sum
$profileBytes = [int64]($profileFiles | Measure-Object -Property Length -Sum).Sum
if ($payloadBytes -gt 20000000) { throw "Portable payload exceeds 20 MB: $payloadBytes" }

$files = @(foreach ($path in $payloadPaths) {
    $file = Get-Item -LiteralPath $path
    @{
        path = (Get-RelativePath $Destination $path)
        bytes = [int64]$file.Length
        sha256 = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    }
})
$manifest = [ordered]@{
    schemaVersion = 1
    package = 'drmBuildManager-Portable-win-x64'
    sourceSha = $SourceSha.ToLowerInvariant()
    builderTree = $BuilderTree.ToLowerInvariant()
    builderSha256 = $builderHash
    payloadBytes = $payloadBytes
    sizeLimitBytes = 20000000
    sizeTargetMet = $true
    signature = [ordered]@{ status = 'UNSIGNED'; smartScreen = 'NOT RUN' }
    acceptance = [ordered]@{ windows10 = 'NOT RUN'; windows11 = 'NOT RUN'; production = 'NOT RUN'; nsis = 'NOT RUN' }
    files = $files
}
$manifestPath = Join-Path $Destination 'release-manifest.json'
Write-JsonFile $manifestPath $manifest
$zip = Join-Path $Destination 'drmBuildManager-Portable-win-x64.zip'
Compress-Archive -Path $exePath, $profilesDestination, $manifestPath -DestinationPath $zip -Force
$zipItem = Get-Item -LiteralPath $zip
$evidence = [ordered]@{
    bytes = [int64]$exe.Length
    profile_bytes = $profileBytes
    payload_bytes = $payloadBytes
    sha256 = $builderHash
    source_sha = $SourceSha.ToLowerInvariant()
    zip_bytes = [int64]$zipItem.Length
    zip_sha256 = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    manifest_sha256 = (Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash
    signature_status = 'UNSIGNED'
    engine = 'BUILD PROFILES INCLUDED - NOT ACCEPTED'
    size_target_met = $true
}
Write-JsonFile (Join-Path $Destination 'evidence.json') $evidence
Write-Output "Portable staged: $payloadBytes payload bytes; manifest $manifestPath"
