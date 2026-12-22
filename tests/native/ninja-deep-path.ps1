$ErrorActionPreference = 'Stop'
$ninja = (Get-Command ninja.exe -CommandType Application -ErrorAction Stop).Source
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
if ($results | Where-Object { $_.exitCode -ne 0 -or !$_.version }) { throw 'Ninja deep working directory regression' }
