$ErrorActionPreference = 'Stop'
$scriptPath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../tools/dev/Prepare-Studio-A1.ps1')).Path
$tokens = $null; $errors = $null
[void][System.Management.Automation.Language.Parser]::ParseFile($scriptPath, [ref]$tokens, [ref]$errors)
if ($errors.Count -ne 0) { throw "PowerShell parse failures: $($errors | Out-String)" }

$root = Join-Path $env:RUNNER_TEMP ('studio-a1-idempotency-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
Copy-Item -LiteralPath $scriptPath -Destination (Join-Path $root 'Prepare-Studio-A1.ps1')
$trusted = Join-Path $root 'studio-a1-trusted'
$cache = Join-Path $root 'npm-cache'
New-Item -ItemType Directory -Path $trusted | Out-Null
New-Item -ItemType Directory -Path $cache | Out-Null
Set-Content -LiteralPath (Join-Path $cache 'KEEP-ME') -Value 'preserved'
& git -C $trusted init -q --template=
if ($LASTEXITCODE -ne 0) { throw 'Fixture git init failed' }
& git -C $trusted config user.email ci@example.invalid
& git -C $trusted config user.name 'DEV CI'
& git -C $trusted remote add origin https://github.com/dreamkinRU/drmLLMstudio.git
$desktop = Join-Path $trusted 'apps/desktop'
New-Item -ItemType Directory -Path (Join-Path $desktop 'dev') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $desktop 'dev/live.mjs') -Value 'export const smoke = 1;'
Set-Content -LiteralPath (Join-Path $desktop 'package-lock.json') -Value '{}'
Set-Content -LiteralPath (Join-Path $trusted '.gitignore') -Value 'node_modules/'
foreach ($name in @('esbuild', 'react', 'react-dom')) {
    $packageDir = Join-Path $desktop "node_modules/$name"
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    Set-Content -LiteralPath (Join-Path $packageDir 'package.json') -Value '{"version":"1.0.0"}'
}
& git -C $trusted add .
& git -C $trusted commit -qm 'fixture'
if ($LASTEXITCODE -ne 0) { throw 'Fixture commit failed' }
$sha = (& git -C $trusted rev-parse HEAD).Trim()
for ($i = 0; $i -lt 2; $i++) {
    & pwsh -NoProfile -File (Join-Path $root 'Prepare-Studio-A1.ps1') -StudioSha $sha
    if ($LASTEXITCODE -ne 0) { throw "Clean idempotent invocation $i failed" }
    if ((& git -C $trusted rev-parse HEAD).Trim() -ne $sha) { throw 'Trusted SHA changed' }
    if (-not (Test-Path -LiteralPath (Join-Path $cache 'KEEP-ME'))) { throw 'Cache was lost' }
}
Set-Content -LiteralPath (Join-Path $desktop 'dev/live.mjs') -Value 'export const smoke = 2;'
& pwsh -NoProfile -File (Join-Path $root 'Prepare-Studio-A1.ps1') -StudioSha $sha 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) { throw 'Dirty checkout was accepted' }
if (-not (Test-Path -LiteralPath (Join-Path $cache 'KEEP-ME'))) { throw 'Cache changed after rejection' }
& git -C $trusted restore apps/desktop/dev/live.mjs
& git -C $trusted remote set-url origin https://example.invalid/untrusted.git
& pwsh -NoProfile -File (Join-Path $root 'Prepare-Studio-A1.ps1') -StudioSha $sha 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) { throw 'Incorrect Git remote was accepted' }
& git -C $trusted remote set-url origin https://github.com/dreamkinRU/drmLLMstudio.git
Rename-Item -LiteralPath $trusted -NewName 'real-trusted'
New-Item -ItemType Junction -Path $trusted -Target (Join-Path $root 'real-trusted') | Out-Null
& pwsh -NoProfile -File (Join-Path $root 'Prepare-Studio-A1.ps1') -StudioSha $sha 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) { throw 'Junction trusted root was accepted' }
if (-not (Test-Path -LiteralPath (Join-Path $cache 'KEEP-ME'))) { throw 'Cache changed after junction rejection' }
Write-Host 'PASS: repeated clean reuse, cache preservation, dirty/origin/junction rejection'

exit 0
