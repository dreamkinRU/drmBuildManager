param(
    [Parameter(Mandatory=$true)][string]$Destination,
    [Parameter(Mandatory=$true)][string]$Output,
    [Parameter(Mandatory=$true)][string]$SourceSha,
    [Parameter(Mandatory=$true)][string]$Version,
    [string]$BuilderOutput = '',
    [string]$ProfilesRoot = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($SourceSha -notmatch '^[a-fA-F0-9]{40}$') { throw 'SourceSha must be a full Git SHA' }
if ($Version -notmatch '^[A-Za-z0-9._-]{1,64}$') { throw 'Invalid application version' }
if (($BuilderOutput -and !$ProfilesRoot) -or (!$BuilderOutput -and $ProfilesRoot)) { throw 'BuilderOutput and ProfilesRoot must be supplied together' }
$releasePath = Join-Path $Destination 'release-manifest.json'
$release = Get-Content -LiteralPath $releasePath -Raw | ConvertFrom-Json
if ($release.sourceSha -ne $SourceSha.ToLowerInvariant()) { throw 'Release manifest source SHA mismatch' }
if (Test-Path -LiteralPath $Output) {
    if (@(Get-ChildItem -LiteralPath $Output -Force | Select-Object -First 1).Count -ne 0) { throw "Update output is not empty: $Output" }
} else {
    New-Item -ItemType Directory -Path $Output -Force | Out-Null
}

$map = @(
    @{ Source = 'drmbuildmanager.exe'; Asset = 'drmbuildmanager.exe'; Path = 'drmbuildmanager.exe'; Max = 20000000 },
    @{ Source = 'profiles/drmbuildmanager/profile.json'; Asset = 'profile-drmbuildmanager.json'; Path = 'profiles/drmbuildmanager/profile.json'; Max = 1000000 },
    @{ Source = 'profiles/drmllmstudio/profile.json'; Asset = 'profile-drmllmstudio.json'; Path = 'profiles/drmllmstudio/profile.json'; Max = 1000000 }
)
$files = @(foreach ($item in $map) {
    $source = Join-Path $Destination $item.Source
    if ($BuilderOutput -and $item.Source -eq 'drmbuildmanager.exe') {
        $source = Join-Path $BuilderOutput 'drmbuildmanager.exe'
    } elseif ($ProfilesRoot -and $item.Source.StartsWith('profiles/')) {
        $source = Join-Path $ProfilesRoot $item.Source.Substring('profiles/'.Length)
    }
    $file = Get-Item -LiteralPath $source -ErrorAction Stop
    if ($file.Length -le 0 -or $file.Length -gt $item.Max) { throw "Invalid payload size: $($item.Source)" }
    $accepted = @($release.files | Where-Object { $_.path -eq $item.Source })
    if ($accepted.Count -ne 1) { throw "Accepted payload entry is missing: $($item.Source)" }
    $hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($hash -ne $accepted[0].sha256 -or $file.Length -ne $accepted[0].bytes) { throw "Payload differs from accepted manifest: $($item.Source)" }
    $target = Join-Path $Output $item.Asset
    Copy-Item -LiteralPath $source -Destination $target -Force
    $copiedHash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash
    if ($copiedHash -ne $hash) { throw "Update copy hash mismatch: $($item.Asset)" }
    @{ asset = $item.Asset; path = $item.Path; sha256 = $copiedHash.ToLowerInvariant(); bytes = [int64]$file.Length }
})
$manifest = [ordered]@{
    schemaVersion = 1
    version = $Version
    sourceSha = $SourceSha.ToLowerInvariant()
    files = $files
}
$json = ConvertTo-Json -InputObject $manifest -Depth 8
[IO.File]::WriteAllText((Join-Path $Output 'update.json'), $json, [Text.UTF8Encoding]::new($false))
Write-Output "Direct update channel staged: EXE and two profiles, no ZIP"
