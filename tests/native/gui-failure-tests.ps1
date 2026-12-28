# Exercise the packaged WebView2 Save -> Build handlers with isolated Git projects.
# The built-in positive test must fail for the intended reason in each case.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Evidence)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Windows WebView2 required' }
$app = (Resolve-Path -LiteralPath $Exe).Path
$out = (Resolve-Path -LiteralPath $Evidence).Path
$utf8 = [Text.UTF8Encoding]::new($false)
$keys = 'CI','DBM_CONFIG_DIR','DBM_CI_GUI_WORKSPACE','DBM_CI_GUI_EVIDENCE','DBM_CI_VERSION_CASE','DBM_CI_CAPTURE'
$saved = @{}
foreach ($key in $keys) { $saved[$key] = [Environment]::GetEnvironmentVariable($key) }
try {
    $env:CI = 'true'
    $env:DBM_CI_VERSION_CASE = 'false'
    $env:DBM_CI_CAPTURE = $null
    # Проверяем реальное раскрытие панели до публикации, без установки обновлений.
    $env:DBM_CONFIG_DIR = Join-Path $out 'uia-panel-config'
    New-Item -ItemType Directory -Path $env:DBM_CONFIG_DIR -Force | Out-Null
    $panelProcess = Start-Process -FilePath $app -WorkingDirectory (Split-Path $app) -PassThru
    try {
        $limit = [DateTime]::UtcNow.AddSeconds(60)
        do {
            Start-Sleep -Milliseconds 500
            if ($panelProcess.HasExited) { throw 'Builder exited before panel acceptance' }
            $raw = & powershell.exe -NoProfile -NonInteractive -File (Join-Path $PSScriptRoot 'preview-uia.ps1') -Action ready -AppPid $panelProcess.Id
            if ($LASTEXITCODE -ne 0) { throw 'Windows UIA panel check failed' }
            $view = $raw | ConvertFrom-Json
            if ($view.updateEnabled) { break }
        } while ([DateTime]::UtcNow -lt $limit)
        if (!$view.updateEnabled) { throw "Update panel unavailable: $raw" }
        Write-Host 'PASS Windows PowerShell UIA update panel ready'
    } finally {
        if (!$panelProcess.HasExited) { $panelProcess.Kill(); $panelProcess.WaitForExit() }
        $panelProcess.Dispose()
    }
    foreach ($case in 'compiler','missing-output') {
        $dir = Join-Path $out "gui-negative-$case"
        $project = Join-Path $dir 'source'
        $profile = Join-Path $dir 'profiles/gui-negative'
        if (Test-Path -LiteralPath $dir) { throw "Use fresh evidence directory: $dir" }
        New-Item -ItemType Directory -Path $project,$profile | Out-Null
        $code = if ($case -eq 'compiler') { 'compile_error!("DBM_NEGATIVE_COMPILER"); fn main(){}' }
                else { 'fn main(){std::fs::write("unexpected-launch","bad").unwrap();}' }
        [IO.File]::WriteAllText((Join-Path $project 'main.rs'),$code,$utf8)
        git -C $project init -b main
        if ($LASTEXITCODE) { throw 'Fixture init failed' }
        git -C $project add main.rs
        if ($LASTEXITCODE) { throw 'Fixture staging failed' }
        git -C $project -c user.name=Fixture -c user.email=fixture@example.invalid commit -m $case
        if ($LASTEXITCODE) { throw 'Fixture commit failed' }
        $sha = (git -C $project rev-parse HEAD).Trim()
        if ($LASTEXITCODE -or $sha -notmatch '^[a-f0-9]{40}$') { throw 'No fixture revision' }
        $config = @{
            sourceSha=$sha
            steps=@(@{operation='process';cwd='.';executable='rustc';args=@('main.rs','-o','compiled.exe')})
            outputs=@(@{kind='desktop';path='missing.exe'})
        }
        $file = Join-Path $profile 'profile.json'
        [IO.File]::WriteAllText($file,($config | ConvertTo-Json -Depth 6),$utf8)
        $env:DBM_CONFIG_DIR = $dir
        $env:DBM_CI_GUI_WORKSPACE = $project
        $env:DBM_CI_GUI_EVIDENCE = Join-Path $dir 'webview.json'
        $process = Start-Process -FilePath $app -WorkingDirectory $dir -PassThru
        try {
            $deadline = [DateTime]::UtcNow.AddSeconds(150)
            do {
                if ($process.HasExited) { throw "Builder exited before evidence: $case" }
                if ([DateTime]::UtcNow -gt $deadline) { throw "WebView timeout: $case" }
                Start-Sleep -Milliseconds 250
            } until (Test-Path -LiteralPath $env:DBM_CI_GUI_EVIDENCE)
            Start-Sleep -Milliseconds 500
            $gui = Get-Content -LiteralPath $env:DBM_CI_GUI_EVIDENCE -Raw -Encoding UTF8 | ConvertFrom-Json
            $events = $gui.events -join "`n"
            if ($gui.pass -ne $false -or $gui.status -ne 'Ошибка' -or $gui.progress -eq '100%' -or
                $gui.project.sha -ne $sha -or $gui.profile.id -ne 'gui-negative' -or
                $events -match 'Сборка завершена успешно|Запущен ' -or $events -notmatch 'Build failed:') {
                throw "Incorrect WebView failure state: $case"
            }
            $records = @(Get-ChildItem (Join-Path $dir 'logs') -File -Filter 'build-*.manifest.json')
            if ($records.Count -ne 1) { throw 'Expected one fresh run' }
            $m = Get-Content $records[0].FullName -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($m.status -ne 'FAIL' -or !$m.error -or $m.source.sha -ne $sha -or
                $m.profile.sha256 -ne (Get-FileHash $file).Hash -or $m.steps.Count -ne 1 -or
                $m.artifacts.Count -ne 0 -or (Test-Path (Join-Path $project 'unexpected-launch'))) {
                throw "Invalid failure manifest: $case"
            }
            $log = Get-Content (Join-Path $dir "logs/build-$($m.runId).log") -Raw -Encoding UTF8
            $expected = if ($case -eq 'compiler') { 'DBM_NEGATIVE_COMPILER' } else { 'missing.exe' }
            if (!$events.Contains($expected) -or !$log.Contains($expected) -or !$log.Contains('Build failed:')) {
                throw "Missing diagnostic: $expected"
            }
            if ($case -eq 'compiler') {
                if ($m.steps[0].status -ne 'FAIL' -or $m.steps[0].exitCode -ne 1) { throw 'Expected rustc failure' }
            } elseif ($m.steps[0].status -ne 'PASS' -or $m.steps[0].exitCode -ne 0 -or
                      !(Test-Path (Join-Path $project 'compiled.exe'))) { throw 'Expected successful compile before output failure' }
            Write-Host "PASS WebView2 rejected $case and preserved the failed manifest and log"
        } finally {
            if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
            $process.Dispose()
        }
    }
} finally {
    foreach ($key in $keys) { [Environment]::SetEnvironmentVariable($key,$saved[$key]) }
}
