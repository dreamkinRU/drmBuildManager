$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$stage = Join-Path $PSScriptRoot 'stage-portable.ps1'
$verify = Join-Path $PSScriptRoot 'verify-release-manifest.ps1'
$temp = Join-Path ([IO.Path]::GetTempPath()) ('dbm-release-manifest-' + [guid]::NewGuid().ToString('N'))
$builderOutput = Join-Path $temp 'builder-output'
$profilesRoot = Join-Path $temp 'profiles'
$destination = Join-Path $temp 'portable-dist'
$sourceSha = ('a' * 40) -join ''
$builderTree = ('b' * 40) -join ''

function Assert-Contract([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}
function Assert-Rejected([scriptblock]$Operation, [string]$Message) {
    $rejected = $false
    try { & $Operation } catch { $rejected = $true }
    Assert-Contract $rejected $Message
}

try {
    New-Item -ItemType Directory -Force -Path $builderOutput, (Join-Path $profilesRoot 'drmllmstudio'), (Join-Path $profilesRoot 'drmbuildmanager') | Out-Null
    $builder = Join-Path $builderOutput 'drmbuildmanager.exe'
    [IO.File]::WriteAllText($builder, 'portable builder fixture')
    $builderHash = (Get-FileHash -LiteralPath $builder -Algorithm SHA256).Hash
    [IO.File]::WriteAllText((Join-Path $builderOutput 'sha256.txt'), $builderHash)
    $studioProfile = Join-Path $profilesRoot 'drmllmstudio/profile.json'
    [IO.File]::WriteAllText($studioProfile, '{"sourceSha":"' + $sourceSha + '"}')
    [IO.File]::WriteAllText((Join-Path $profilesRoot 'drmbuildmanager/profile.json'), '{"sourceRef":"refs/remotes/origin/main"}')

    & $stage -BuilderOutput $builderOutput -ProfilesRoot $profilesRoot -Destination $destination -SourceSha $sourceSha -BuilderTree $builderTree
    & $verify -Destination $destination
    $manifest = Get-Content -LiteralPath (Join-Path $destination 'release-manifest.json') -Raw | ConvertFrom-Json
    Assert-Contract ($manifest.files.Count -eq 3) 'Expected EXE and two profiles in manifest'
    Assert-Contract ($manifest.sourceSha -eq $sourceSha) 'Source SHA was not preserved'
    Assert-Contract ($manifest.builderTree -eq $builderTree) 'Builder tree was not preserved'
    Assert-Contract ($manifest.signature.status -eq 'UNSIGNED') 'Fixture must not claim a signature'
    Assert-Contract ($manifest.acceptance.windows10 -eq 'NOT RUN') 'Fixture must not claim Windows acceptance'

    $packagedProfile = Join-Path $destination 'profiles/drmllmstudio/profile.json'
    $original = [IO.File]::ReadAllBytes($packagedProfile)
    [IO.File]::WriteAllText($packagedProfile, 'tampered')
    Assert-Rejected { & $verify -Destination $destination 2>$null } 'Tampered profile was accepted'
    [IO.File]::WriteAllBytes($packagedProfile, $original)
    & $verify -Destination $destination

    $evidencePath = Join-Path $destination 'evidence.json'
    $evidence = Get-Content -LiteralPath $evidencePath -Raw | ConvertFrom-Json
    $evidence.zip_sha256 = ('0' * 64) -join ''
    ConvertTo-Json -InputObject $evidence -Depth 8 | Set-Content -LiteralPath $evidencePath -Encoding UTF8
    Assert-Rejected { & $verify -Destination $destination 2>$null } 'Tampered ZIP hash was accepted'
    Write-Output 'Portable release manifest contracts: PASS (valid package, profile tamper rejection, ZIP hash rejection)'
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
