$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$dll = Join-Path $root 'src/drmbuildmanager/bin/Release/net10.0/DrmBuildManager.dll'
$output = & dotnet $dll supervisor-selftest --json
$code = $LASTEXITCODE
$json = ($output | Out-String).Trim() | ConvertFrom-Json
if ($code -ne 0 -or $json.status -ne 'PASS' -or $json.tests.Count -ne 3) {
  throw "Windows supervisor self-test FAILED: exit=$code output=$($output | Out-String)"
}
Write-Output 'Windows Job Object test: PASS (child launch, argv quoting, timeout kill)'
exit 0
