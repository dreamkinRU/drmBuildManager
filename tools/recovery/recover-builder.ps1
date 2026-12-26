param([Parameter(Mandatory=$true)][string]$Root,[Parameter(Mandatory=$true)][string]$Stage)
$ErrorActionPreference='Stop'
$Root=(Resolve-Path -LiteralPath $Root).Path
$Stage=(Resolve-Path -LiteralPath $Stage).Path
if ((Split-Path -Parent $Stage) -ne $Root -or (Split-Path -Leaf $Stage) -notmatch '^\.app-update-\d+-\d+$') { throw 'Invalid transaction path' }
if ((Get-Item -LiteralPath $Stage -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse point rejected' }
$state=Get-Content -LiteralPath (Join-Path $Stage 'journal.json') -Raw | ConvertFrom-Json
if ($state.schemaVersion -ne 1 -or $state.phase -notin @('backup','apply','started','staging','committed','rolled-back')) { throw 'Invalid journal' }
foreach ($idValue in @($state.ownerPid,$state.helperPid)) {
    if ($idValue -gt 0 -and (Get-Process -Id $idValue -ErrorAction SilentlyContinue)) { throw "Transaction process $idValue still exists" }
}
foreach ($proc in @(Get-Process -Name drmbuildmanager -ErrorAction SilentlyContinue)) {
    if (!$proc.Path -or $proc.Path -eq (Join-Path $Root 'drmbuildmanager.exe')) { throw "Exit Builder PID $($proc.Id) first" }
}
$env:DBM_UPDATE_ROOT=$Root
$env:DBM_UPDATE_STAGE=$Stage
$env:DBM_UPDATE_MODE='rollback'
& (Join-Path $PSScriptRoot '../../portable-next/src/app_update_helper.ps1')
