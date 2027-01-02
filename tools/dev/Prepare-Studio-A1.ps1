param(
    [ValidatePattern('^[a-f0-9]{40}$')]
    [string]$StudioSha = '27ff62c44df1350855294343d20294beefd1fec8'
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $PSScriptRoot).Path
$trusted = Join-Path $root 'studio-a1-trusted'
$cache = Join-Path $root 'npm-cache'
$origin = 'https://github.com/dreamkinRU/drmLLMstudio.git'

function Assert-OrdinaryDirectory([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Refusing non-directory or reparse point: $Path"
    }
}

function Git-Output([string]$Folder, [string[]]$Arguments) {
    $lines = @(& git -C $Folder @Arguments 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "Git failed in $Folder ($($Arguments -join ' ')): $($lines -join '; ')" }
    return ($lines -join "`n").Trim()
}

function Assert-TrustedCheckout([string]$Folder) {
    Assert-OrdinaryDirectory $Folder
    $gitDir = Join-Path $Folder '.git'
    if (-not (Test-Path -LiteralPath $gitDir -PathType Container)) { throw "Not a trusted Git checkout: $Folder" }
    Assert-OrdinaryDirectory $gitDir
    $actualRoot = Git-Output $Folder @('rev-parse', '--show-toplevel')
    if (-not [string]::Equals([IO.Path]::GetFullPath($actualRoot), [IO.Path]::GetFullPath($Folder), [StringComparison]::OrdinalIgnoreCase)) {
        throw "Git root mismatch: $actualRoot"
    }
    $actualOrigin = Git-Output $Folder @('remote', 'get-url', 'origin')
    if ($actualOrigin -cne $origin) { throw "Untrusted Git origin: $actualOrigin" }
    if (Git-Output $Folder @('status', '--porcelain', '--untracked-files=normal')) {
        throw "Trusted checkout has local changes; nothing was overwritten: $Folder"
    }
    $head = Git-Output $Folder @('rev-parse', 'HEAD')
    if ($head -cnotmatch '^[a-f0-9]{40}$') { throw 'Invalid trusted revision' }
    return $head
}

function Assert-Runtime([string]$Folder) {
    foreach ($path in @('apps/desktop/dev/live.mjs', 'apps/desktop/package-lock.json')) {
        if (-not (Test-Path -LiteralPath (Join-Path $Folder $path) -PathType Leaf)) {
            throw "Studio A1 file missing: $path"
        }
    }
}

function Install-IfNeeded([string]$Folder, [bool]$Fresh) {
    $deps = @('esbuild', 'react', 'react-dom')
    $missing = $Fresh
    foreach ($name in $deps) {
        if (-not (Test-Path -LiteralPath (Join-Path $Folder "apps/desktop/node_modules/$name/package.json") -PathType Leaf)) {
            $missing = $true
        }
    }
    if ($missing) {
        & npm.cmd --prefix (Join-Path $Folder 'apps/desktop') --cache $cache ci --prefer-offline --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw 'npm ci failed; checkout and existing cache retained' }
    }
    foreach ($name in $deps) {
        if (-not (Test-Path -LiteralPath (Join-Path $Folder "apps/desktop/node_modules/$name/package.json") -PathType Leaf)) {
            throw "Missing trusted dependency: $name"
        }
    }
}

if (!(Get-Command git -ErrorAction SilentlyContinue) -or
    !(Get-Command npm.cmd -ErrorAction SilentlyContinue) -or
    !(Get-Command node -ErrorAction SilentlyContinue)) {
    throw 'Git and Node.js/npm must be on PATH'
}
Assert-OrdinaryDirectory $root
if (Test-Path -LiteralPath $cache) { Assert-OrdinaryDirectory $cache }
if (Test-Path -LiteralPath $trusted) {
    $current = Assert-TrustedCheckout $trusted
    if ($current -ceq $StudioSha) {
        Assert-Runtime $trusted
        Install-IfNeeded $trusted $false
        if ((Assert-TrustedCheckout $trusted) -cne $StudioSha) { throw 'Trusted SHA changed during validation' }
        Write-Host "Studio A1 already prepared: $trusted ($StudioSha)"
        Write-Host "Select this exact path in the Studio A1 runtime field: $trusted"
        exit 0
    }
    Write-Host "Preparing updated Studio A1 $StudioSha; existing $current will be retained as backup."
}

$stageName = 'studio-a1-stage-' + [guid]::NewGuid().ToString('N')
$stage = Join-Path $root $stageName
New-Item -ItemType Directory -Path $stage -ErrorAction Stop | Out-Null
& git -C $stage init -q --template=
if ($LASTEXITCODE -ne 0) { throw "git init failed; staging preserved: $stage" }
& git -C $stage remote add origin $origin
if ($LASTEXITCODE -ne 0) { throw "git remote failed; staging preserved: $stage" }
& git -C $stage -c core.hooksPath=NUL -c submodule.recurse=false fetch --depth 1 --no-tags origin $StudioSha
if ($LASTEXITCODE -ne 0) { throw "Fetch failed; staging preserved: $stage" }
& git -C $stage -c core.hooksPath=NUL -c submodule.recurse=false checkout --detach FETCH_HEAD
if ($LASTEXITCODE -ne 0) { throw "Checkout failed; staging preserved: $stage" }
if ((Assert-TrustedCheckout $stage) -cne $StudioSha) { throw 'Fetched Studio SHA mismatch' }
Assert-Runtime $stage
Install-IfNeeded $stage $true
if ((Assert-TrustedCheckout $stage) -cne $StudioSha) { throw 'Staging checkout changed during npm ci' }

$backup = $null
if (Test-Path -LiteralPath $trusted) {
    if ((Assert-TrustedCheckout $trusted) -ceq $StudioSha) { throw 'Concurrent Studio A1 preparation detected' }
    $backup = 'studio-a1-trusted-backup-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N')
    Rename-Item -LiteralPath $trusted -NewName $backup -ErrorAction Stop
}
try {
    Rename-Item -LiteralPath $stage -NewName 'studio-a1-trusted' -ErrorAction Stop
} catch {
    if ($backup -and -not (Test-Path -LiteralPath $trusted)) {
        Rename-Item -LiteralPath (Join-Path $root $backup) -NewName 'studio-a1-trusted'
    }
    throw
}
if ((Assert-TrustedCheckout $trusted) -cne $StudioSha) { throw 'Post-promotion SHA mismatch' }
if ($backup) { Write-Host "Previous trusted checkout retained: $(Join-Path $root $backup)" }
Write-Host "Studio A1 prepared: $trusted ($StudioSha)"
Write-Host "Select this exact path in the Studio A1 runtime field: $trusted"
