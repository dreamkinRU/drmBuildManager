$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$dll = Join-Path $repoRoot 'src/drmbuildmanager/bin/Release/net10.0/DrmBuildManager.dll'
if (-not (Test-Path $dll)) { throw "CLI assembly missing: $dll" }

function Invoke-Cli([string[]]$Arguments) {
    $output = & dotnet $dll @Arguments 2>&1
    $code = $LASTEXITCODE
    $text = ($output | Out-String).Trim()
    $json = $null
    try { $json = $text | ConvertFrom-Json -ErrorAction Stop } catch { }
    return @{ ExitCode = $code; Text = $text; Json = $json }
}

$profile = Get-Content (Join-Path $repoRoot 'profiles/drmllmstudio/profile.json') -Raw | ConvertFrom-Json
$validSha = [string]$profile.sourceSha

$r = Invoke-Cli @('projects', '--json', '--root', $repoRoot)
if ($r.ExitCode -ne 0 -or $r.Json.status -ne 'PASS' -or $r.Json.profiles.Count -lt 1) { throw "projects contract failed: $($r.Text)" }

$r = Invoke-Cli @('plan', '--project', 'drmllmstudio', '--ref', $validSha, '--mode', 'installer', '--json', '--root', $repoRoot)
if ($r.ExitCode -ne 0 -or $r.Json.status -ne 'PASS' -or $r.Json.steps.Count -ne $profile.steps.Count) { throw "valid installer plan failed: $($r.Text)" }
if (($r.Json.acceptance.installer -ne 'NOT RUN') -or ($r.Json.acceptance.product -ne 'NOT RUN')) { throw 'Plan incorrectly reports installer/product acceptance.' }

$r = Invoke-Cli @('plan', '--project', 'drmllmstudio', '--ref', ('0' * 40), '--mode', 'installer', '--json', '--root', $repoRoot)
if ($r.ExitCode -ne 3 -or $r.Json.status -ne 'BLOCKED') { throw "stale source ref was not blocked: $($r.Text)" }

$r = Invoke-Cli @('plan', '--project', 'drmllmstudio', '--ref', $validSha, '--mode', 'portable', '--json', '--root', $repoRoot)
if ($r.ExitCode -ne 3 -or $r.Json.status -ne 'BLOCKED') { throw "undefined portable output was not blocked: $($r.Text)" }

$r = Invoke-Cli @('plan', '--project', 'drmllmstudio', '--ref', $validSha, '--mode', 'installer', '--extra', 'value', '--json', '--root', $repoRoot)
if ($r.ExitCode -ne 2 -or $r.Json.status -ne 'FAIL') { throw "unknown option was not rejected: $($r.Text)" }

Write-Output 'CLI contract tests: PASS (5 scenarios)'
exit 0
