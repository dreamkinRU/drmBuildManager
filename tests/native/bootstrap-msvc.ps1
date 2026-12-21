# Windows x64 MSVC preflight for the disposable GitHub runner.
# Exports only approved compiler/SDK variables to subsequent workflow steps.
param([switch]$ExportGitHub)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'MSVC bootstrap requires Windows' }
$programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
if ([string]::IsNullOrWhiteSpace($programFilesX86)) { throw 'ProgramFiles(x86) is missing' }
$vswhere = Join-Path $programFilesX86 'Microsoft Visual Studio\Installer\vswhere.exe'
if (!(Test-Path -LiteralPath $vswhere -PathType Leaf)) { throw "Visual Studio Installer vswhere missing: $vswhere" }
$installation = @(& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if ($LASTEXITCODE -ne 0 -or $installation.Count -ne 1 -or [string]::IsNullOrWhiteSpace($installation[0])) {
    throw 'Visual Studio with MSVC x64 tools not found by vswhere'
}
$vcvars = Join-Path $installation[0].Trim() 'VC\Auxiliary\Build\vcvars64.bat'
if (!(Test-Path -LiteralPath $vcvars -PathType Leaf)) { throw "MSVC x64 setup script missing: $vcvars" }
$temporary = Join-Path $env:TEMP ("dbm-msvc-env-{0}-{1}.txt" -f $PID, [guid]::NewGuid().ToString('N'))
try {
    # cmd /u redirects the built-in SET output as UTF-16LE, preserving Unicode paths.
    $command = 'call "' + $vcvars + '" >nul && set > "' + $temporary + '"'
    & cmd.exe /d /u /c $command
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $temporary -PathType Leaf)) {
        throw 'vcvars64 failed to produce the MSVC environment'
    }
    $allow = @('PATH','INCLUDE','LIB','LIBPATH','WindowsSdkDir','WindowsSDKVersion','VCToolsInstallDir','VCToolsVersion','VCINSTALLDIR','VSINSTALLDIR','UniversalCRTSdkDir','UCRTVersion')
    $values = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in [IO.File]::ReadAllLines($temporary,[Text.Encoding]::Unicode)) {
        if ($line -notmatch '^([^=]+)=(.*)$') { continue }
        if ($matches[1] -in $allow) { $values[$matches[1]] = $matches[2] }
    }
    foreach ($required in @('PATH','INCLUDE','LIB','LIBPATH','WindowsSdkDir','VCToolsInstallDir')) {
        if (!$values.ContainsKey($required) -or [string]::IsNullOrWhiteSpace($values[$required])) { throw "vcvars64 did not provide $required" }
    }
    $compiler = @([Environment]::ExpandEnvironmentVariables($values['PATH']) -split ';' |
        Where-Object { $_ -and (Test-Path -LiteralPath (Join-Path $_ 'cl.exe') -PathType Leaf) } |
        ForEach-Object { Join-Path $_ 'cl.exe' })
    if ($compiler.Count -eq 0) { throw 'vcvars64 PATH has no cl.exe' }
    $cl = $compiler[0]
    if ($cl -notmatch '\\bin\\Hostx64\\x64\\cl\.exe$') { throw "Unexpected MSVC architecture: $cl" }
    $sdk = $values['WindowsSdkDir']
    if (!(Test-Path (Join-Path $sdk 'Include') -PathType Container)) { throw "Windows SDK include directory missing: $sdk" }
    if ($ExportGitHub) {
        if ([string]::IsNullOrWhiteSpace($env:GITHUB_ENV)) { throw 'GITHUB_ENV missing' }
        foreach ($key in $allow) {
            if (!$values.ContainsKey($key)) { continue }
            $value = $values[$key]
            if ($value -match '[\r\n]') { throw "Unsafe newline in $key" }
            [IO.File]::AppendAllText($env:GITHUB_ENV,"$key=$value" + [Environment]::NewLine,[Text.UTF8Encoding]::new($false))
        }
    }
    Write-Host "MSVC x64 verified: $cl"
    Write-Host "MSVC SDK verified: $sdk"
    if ($env:GITHUB_STEP_SUMMARY) {
        $summary = "MSVC x64 verified: $cl" + [Environment]::NewLine + "Windows SDK verified: $sdk" + [Environment]::NewLine
        [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY,$summary,[Text.UTF8Encoding]::new($false))
    }
}
finally { Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue }
