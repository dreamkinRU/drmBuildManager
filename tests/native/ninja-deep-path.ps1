$ErrorActionPreference = 'Stop'
$ninja = (Get-Command ninja.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$root = Join-Path $env:RUNNER_TEMP ("dbm-ninja-" + [guid]::NewGuid().ToString("N"))
$nested = Join-Path $root 'worktrees/drmLLMstudio-build-35eaf4444163-2/.dbm-vk/release/build/llama-cpp-sys-2-579c899958a99915/out/build/ggml/src/ggml-vulkan/vulkan-shaders-gen-prefix/src/vulkan-shaders-gen-build'
$deep = $nested
while ($deep.Length -le 280) { $deep = Join-Path $deep 'CMakeFiles/CMakeScratch/TryCompile-regression' }
$results = @()
foreach ($dir in @($root,$nested,$deep)) {
    [System.IO.Directory]::CreateDirectory($dir) | Out-Null
    $p = [System.Diagnostics.ProcessStartInfo]::new()
    $p.FileName = $ninja
    $p.WorkingDirectory = $dir
    $p.Arguments = '--version'
    $p.UseShellExecute = $false
    $p.RedirectStandardOutput = $true
    $p.RedirectStandardError = $true
    try {
        $child = [System.Diagnostics.Process]::Start($p)
        $stdout = $child.StandardOutput.ReadToEnd()
        $stderr = $child.StandardError.ReadToEnd()
        $child.WaitForExit()
        $results += [pscustomobject]@{path=$dir;length=$dir.Length;ninja=$ninja;version=$stdout.Trim();exitCode=$child.ExitCode;error=$stderr}
    } catch {
        $results += [pscustomobject]@{path=$dir;length=$dir.Length;ninja=$ninja;exitCode=-1;error=$_.Exception.ToString()}
    }
}
$results | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $env:RUNNER_TEMP 'ninja-deep-path.json')
$results | Format-List
if ($results | Where-Object { $_.length -le 260 -and ($_.exitCode -ne 0 -or !$_.version) }) { throw 'Ninja ordinary working directory regression' }
# Windows CreateProcess may reject a long current directory. Verify the same
# physical directory through a short drive alias instead of hiding the failure.
$drive = 90..68 | ForEach-Object { [string][char]$_ + ':' } | Where-Object { !(Test-Path ($_ + '\')) } | Select-Object -First 1
if (!$drive) { throw 'No free drive for Ninja long-path regression' }
& subst.exe $drive $nested
if ($LASTEXITCODE -ne 0) { throw 'Cannot map long Ninja working directory' }
try {
    $aliasPath = Join-Path ($drive + '\') ($deep.Substring($nested.Length).TrimStart('\'))
    Push-Location $aliasPath
    try {
        $version = & $ninja --version
        if ($LASTEXITCODE -ne 0 -or !$version) { throw 'Ninja short alias regression' }
        $results += [pscustomobject]@{path=$deep;alias=$aliasPath;length=$deep.Length;ninja=$ninja;version=($version -join ' ');exitCode=0;error=''}
    } finally { Pop-Location }
} finally { & subst.exe $drive /d }
$results | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $env:RUNNER_TEMP 'ninja-deep-path.json')
