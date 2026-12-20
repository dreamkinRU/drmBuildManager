param([Parameter(Mandatory=$true)][string]$Destination)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$manifest = Get-Content -LiteralPath (Join-Path $Destination 'update.json') -Raw | ConvertFrom-Json
if ($manifest.schemaVersion -ne 1) { throw 'Unsupported update manifest schema' }
if ($manifest.version -notmatch '^[A-Za-z0-9._-]{1,64}$') { throw 'Invalid application version' }
if ($manifest.sourceSha -notmatch '^[a-fA-F0-9]{40}$') { throw 'Invalid source SHA' }
if (@($manifest.files).Count -ne 3) { throw 'Expected EXE and two profiles' }
$map = @(
    @{ Asset = 'drmbuildmanager.exe'; Path = 'drmbuildmanager.exe'; Max = 20000000 },
    @{ Asset = 'profile-drmbuildmanager.json'; Path = 'profiles/drmbuildmanager/profile.json'; Max = 1000000 },
    @{ Asset = 'profile-drmllmstudio.json'; Path = 'profiles/drmllmstudio/profile.json'; Max = 1000000 }
)
foreach ($item in $map) {
    $entries = @($manifest.files | Where-Object { $_.asset -eq $item.Asset })
    if ($entries.Count -ne 1) { throw "Expected one asset: $($item.Asset)" }
    $entry = $entries[0]
    if ($entry.path -ne $item.Path) { throw "Unsafe update path: $($entry.path)" }
    if ($entry.bytes -le 0 -or $entry.bytes -gt $item.Max) { throw "Invalid declared size: $($item.Asset)" }
    if ($entry.sha256 -notmatch '^[a-fA-F0-9]{64}$') { throw "Invalid SHA-256: $($item.Asset)" }
    $file = Get-Item -LiteralPath (Join-Path $Destination $item.Asset) -ErrorAction Stop
    if ($file.Length -ne $entry.bytes) { throw "File size mismatch: $($item.Asset)" }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    if ($hash -ne $entry.sha256) { throw "File hash mismatch: $($item.Asset)" }
}
if (Get-ChildItem -LiteralPath $Destination -Filter '*.zip' -File -Recurse | Select-Object -First 1) { throw 'ZIP is forbidden in the direct update channel' }
Write-Output 'Direct update manifest contracts: PASS'
