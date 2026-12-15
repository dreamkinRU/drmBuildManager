$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$dll = Join-Path $root 'src/drmbuildmanager/bin/Release/net10.0/DrmBuildManager.dll'
$profile = Get-Content -LiteralPath (Join-Path $root 'profiles/drmllmstudio/profile.json') -Raw | ConvertFrom-Json
$temp = Join-Path ([IO.Path]::GetTempPath()) ('dbm-git-fixture-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
  & git -C $temp init -q
  if ($LASTEXITCODE -ne 0) { throw 'git init failed' }
  & git -C $temp remote add origin https://example.invalid/repository.git
  if ($LASTEXITCODE -ne 0) { throw 'git origin setup failed' }
  $result = & dotnet $dll update --root $root --project drmllmstudio --ref $profile.sourceSha --workspace $temp --json
  $code = $LASTEXITCODE
  $response = ($result | Out-String).Trim() | ConvertFrom-Json
  if ($code -ne 3 -or $response.status -ne 'BLOCKED') {
    throw "Wrong-origin source update was not blocked: $($result | Out-String)"
  }
  $result = & dotnet $dll update --root $root --project drmllmstudio --ref ('0' * 40) --workspace $temp --json
  $code = $LASTEXITCODE
  $response = ($result | Out-String).Trim() | ConvertFrom-Json
  if ($code -ne 3 -or $response.status -ne 'BLOCKED') { throw 'Stale ref was not blocked.' }
  if (Test-Path -LiteralPath (Join-Path $temp 'FETCH_HEAD')) { throw 'Unexpected fetch occurred.' }
  Write-Output 'Git Source Manager contract: PASS (wrong origin and stale SHA blocked; no fetch)'
  exit 0
} finally {
  Remove-Item -LiteralPath $temp -Recurse -Force
}
