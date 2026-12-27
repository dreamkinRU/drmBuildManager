param([Parameter(Mandatory=$true)][string]$SourceSha,[string]$BuilderOutput="builder-output")
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$stable=gh api "repos/$env:GITHUB_REPOSITORY/releases/tags/latest" | ConvertFrom-Json
$preview=gh api "repos/$env:GITHUB_REPOSITORY/releases/tags/preview" | ConvertFrom-Json
if ($stable.name -ne 'drmBuildManager Stable v0.1.25' -or $preview.name -ne 'drmBuildManager Preview v0.1.26' -or !$preview.prerelease) { throw 'Requires exact public Stable 0.1.25 and Preview 0.1.26 for this regression' }
gh release download preview --repo $env:GITHUB_REPOSITORY --dir discovery-preview
./tests/packaging/verify-update-manifest.ps1 -Destination discovery-preview
$manifest=Get-Content discovery-preview/update.json -Raw | ConvertFrom-Json
if ($manifest.version -ne '0.1.26' -or $manifest.sourceSha -ne '02e21eabc6c3e4801e5a272eb6dc7e097a078aaf' -or (Get-FileHash discovery-preview/drmbuildmanager.exe).Hash.ToLowerInvariant() -ne '17d68d70821921907e2c91cb9f17308d03a4e8e1414a90bd7646f5a798a71212') { throw 'Public Preview changed' }
$version=(Get-Content portable-next/tauri.conf.json -Raw | ConvertFrom-Json).version
if ($version -ne '0.1.25') { throw 'Expected same-version patched Stable test client' }
gh release download latest --repo $env:GITHUB_REPOSITORY --dir discovery-stable
./tests/packaging/verify-update-manifest.ps1 -Destination discovery-stable
if ((Get-FileHash discovery-stable/drmbuildmanager.exe).Hash.ToLowerInvariant() -ne 'fb52c35306175814333ac0081245fcc31a6d2a9c0be85d6a5499b3cf0d5b66bd') { throw 'Public Stable changed' }
foreach($kind in @('drmbuildmanager','drmllmstudio')){
  New-Item -ItemType Directory -Force "discovery-profiles/$kind" | Out-Null
  Copy-Item "discovery-stable/profile-$kind.json" "discovery-profiles/$kind/profile.json"
}
$source=$SourceSha
if ($source -notmatch '^[0-9a-f]{40}$') { throw 'Invalid binary source SHA' }
New-Item -ItemType Directory -Force portable-dist | Out-Null
$tree=git rev-parse HEAD:portable-next
./tests/packaging/stage-portable.ps1 -BuilderOutput $BuilderOutput -ProfilesRoot discovery-profiles -Destination discovery-portable -SourceSha $source -BuilderTree $tree
./tests/packaging/verify-release-manifest.ps1 -Destination discovery-portable
./tests/packaging/stage-update.ps1 -Destination discovery-portable -Output discovery-baseline -SourceSha $source -Version $version
./tests/packaging/verify-update-manifest.ps1 -Destination discovery-baseline
node tests/native/preview-update-e2e.mjs discovery-baseline discovery-preview portable-dist/one-click-discovery.json stable-discovery
$receipt=Get-Content portable-dist/one-click-discovery.json -Raw | ConvertFrom-Json
if (!$receipt.pass -or !$receipt.stableDiscovery -or !$receipt.explicitPreviewConsent -or !$receipt.explicitPreviewCancellation -or !$receipt.consentEvidence.attempted -or !$receipt.realButton -or !$receipt.allSha256) { throw 'Missing real one-click discovery proof' }
