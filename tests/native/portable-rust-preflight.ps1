# Execute the exact script embedded in the portable Builder, not a mock.
$ErrorActionPreference='Stop'
$root=Join-Path ([IO.Path]::GetTempPath()) ('dbm-cold-rust-'+[guid]::NewGuid().ToString())
$script=(Resolve-Path "$PSScriptRoot/../../portable-next/src/prepare-build-tools.ps1").Path
$legacy=Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$oldPath=$env:Path
$oldDeps=$env:DBM_DEPENDENCIES
$oldNative=$env:DBM_NATIVE_TOOLS
$oldNode=$env:DBM_NODE_VERSION
New-Item -ItemType Directory -Path $root | Out-Null
try {
    $env:Path="$env:SystemRoot\System32;$env:SystemRoot"
    foreach($exe in @('cargo.exe','rustc.exe','rustup.exe','xz.exe')) {
        if(Get-Command $exe -ErrorAction SilentlyContinue){throw "Cold test is not isolated: $exe"}
    }
    $env:DBM_DEPENDENCIES=$root
    $env:DBM_NATIVE_TOOLS='false'
    $env:DBM_NODE_VERSION=''
    $cold=@(& $legacy -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $script)
    $cold | Write-Host
    if($LASTEXITCODE -ne 0){throw 'Cold Rust preflight failed'}
    if($cold -notcontains 'DBM_PHASE:Rust: extracting verified gzip archive with Windows tar'){throw 'Cold test did not use gzip extraction'}
    $rust=Join-Path $root 'rust'
    $rustc=Join-Path $rust 'bin\rustc.exe'
    $cargo=Join-Path $rust 'bin\cargo.exe'
    $rustVersion=& $rustc --version
    if($LASTEXITCODE -ne 0 -or $rustVersion -notmatch '^rustc 1\.100\.1( |$)'){throw "Unexpected rustc: $rustVersion"}
    $cargoVersion=& $cargo --version
    if($LASTEXITCODE -ne 0 -or $cargoVersion -notmatch '^cargo 1\.100\.1( |$)'){throw "Unexpected cargo: $cargoVersion"}
    $hash=(Get-FileHash -LiteralPath $rustc -Algorithm SHA256).Hash
    # Compile a tiny crate to metadata: validates the portable standard library
    # without using installed MSVC or touching the global Cargo cache.
    $source=Join-Path $root 'probe.rs'
    'fn main() { println!("portable rust ready"); }' | Set-Content -LiteralPath $source -Encoding ascii
    & $rustc --emit=metadata --out-dir $root $source
    if($LASTEXITCODE -ne 0){throw 'Portable Rust standard library probe failed'}
    $warm=@(& $legacy -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $script)
    $warm | Write-Host
    if($LASTEXITCODE -ne 0){throw 'Warm Rust preflight failed'}
    if($warm -notcontains 'DBM_PHASE:Rust: portable cache hit; no download' -or ($warm -match 'downloading|extracting')){throw 'Warm preflight did not reuse cache'}
    if((Get-FileHash -LiteralPath $rustc -Algorithm SHA256).Hash -ne $hash){throw 'Warm preflight changed Rust'}
    Write-Host "Cold provision PASS: $rustVersion; $cargoVersion; warm cache PASS"
} finally {
    $env:Path=$oldPath
    $env:DBM_DEPENDENCIES=$oldDeps
    $env:DBM_NATIVE_TOOLS=$oldNative
    $env:DBM_NODE_VERSION=$oldNode
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
