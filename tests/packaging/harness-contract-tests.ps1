$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$harness = Join-Path $PSScriptRoot 'nsis_acceptance.ps1'
$temp = Join-Path ([IO.Path]::GetTempPath()) ('dbm harness test ' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp -Force | Out-Null
try {
    $installer = Join-Path $temp 'fake installer.exe'
    [IO.File]::WriteAllText($installer, 'not an executable; dry-run fixture only')
    $hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
    $userData = Join-Path $temp 'user data'
    New-Item -ItemType Directory -Path $userData | Out-Null
    [IO.File]::WriteAllText((Join-Path $userData 'keep.txt'), 'preserve')

    $output = & pwsh -NoProfile -File $harness -Installer $installer -ExpectedSha256 $hash -SmokeExecutable 'bin/app.exe' -Uninstaller 'uninstall.exe' -UserData $userData
    $exit = $LASTEXITCODE
    $json = ($output | Out-String).Trim() | ConvertFrom-Json
    if ($exit -ne 0 -or $json.status -ne 'NOT RUN' -or $json.acceptance.installer -ne 'NOT RUN') {
        throw "Dry-run contract failed: exit=$exit output=$($output | Out-String)"
    }

    $output = & pwsh -NoProfile -File $harness -Installer $installer -ExpectedSha256 (('0' * 64) -join '') -SmokeExecutable 'bin/app.exe' -Uninstaller 'uninstall.exe' -UserData $userData
    $exit = $LASTEXITCODE
    $json = ($output | Out-String).Trim() | ConvertFrom-Json
    if ($exit -ne 1 -or $json.status -ne 'FAIL') { throw 'Wrong installer hash was not rejected.' }

    if ((Get-Content -LiteralPath (Join-Path $userData 'keep.txt') -Raw) -ne 'preserve') {
        throw 'Dry-run changed the user-data fixture.'
    }
    Write-Output 'NSIS harness contract tests: PASS (2 scenarios; no installer executed)'
    exit 0
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
