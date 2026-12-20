$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$dll = Join-Path $root 'src/drmbuildmanager/bin/Release/net10.0/DrmBuildManager.dll'
$output = & dotnet $dll engine-selftest --json
$code = $LASTEXITCODE
$json = ($output | Out-String).Trim() | ConvertFrom-Json
if ($code -ne 0 -or $json.status -ne 'PASS' -or $json.acceptance.engine_fixture -ne 'PASS' -or $json.acceptance.studio_build -ne 'NOT RUN') {
    throw "Actual compiler fixture FAILED: exit=$code result=$($output | Out-String)"
}
Write-Output "Windows compiler fixture: PASS (hash=$($json.fixture_sha256), compile_ms=$($json.compile_duration_ms), run_ms=$($json.execution_duration_ms))"
exit 0
