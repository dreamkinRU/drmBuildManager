param([Parameter(Mandatory=$true)][string]$Root,[Parameter(Mandatory=$true)][string]$Gui)
$ErrorActionPreference='Stop'
$proof=Get-Content -LiteralPath $Gui -Raw | ConvertFrom-Json
$pair=@($proof.measurements)
$files=@(Get-ChildItem (Join-Path $Root 'logs') -File -Filter 'build-*.manifest.json' | Sort-Object Name | Select-Object -Last 2)
if (!$proof.pass -or $pair.Count -ne 2 -or $files.Count -ne 2) { throw 'Two GUI runs required' }
$exe=(Get-FileHash (Join-Path $Root 'drmbuildmanager.exe')).Hash.ToLowerInvariant()
$baseline=$null
for ($index=0;$index -lt 2;$index++) {
    $record=Get-Content -LiteralPath $files[$index].FullName -Raw | ConvertFrom-Json
    $log=Get-Content -LiteralPath $record.log -Raw
    $meter=$pair[$index]
    if ($record.status -ne 'PASS' -or $record.source.dirty -or $record.profile.id -ne $proof.profile.id -or $record.source.sha -ne $proof.project.sha) { throw 'Warm source mismatch' }
    if ($log -notmatch "PID (\d+) · EXE SHA-256 $exe") { throw 'No exact Builder identity' }
    $builderPid=$Matches[1]
    if (!$record.runId.EndsWith("-$builderPid") -or $record.toolVersionsStatus -ne 'RECORDED') { throw 'Incomplete Builder identity' }
    if (!$meter.windowMs -or !$meter.profileMs -or $log -notmatch "Performance: complete profile $($meter.profileMs) ms" -or $log -notmatch 'Запущен ') { throw 'Missing profile/window measurement' }
    if ($record.steps.Count -ne $proof.profile.steps -or $record.artifacts.Count -lt 1) { throw 'Missing receipts' }
    foreach ($step in $record.steps) {
        $required=if ($step.productionOnly) {'SKIPPED'} else {'CACHED'}
        if ($step.status -ne $required -or $step.durationMs -ne 0) { throw 'Not a verified warm run' }
    }
    foreach ($item in $record.artifacts) {
        if ((Get-FileHash -LiteralPath $item.path).Hash -ne $item.sha256) { throw 'Output SHA changed' }
    }
    $identity=@($builderPid,$record.source,$record.profile,$record.toolVersions,$record.artifacts) | ConvertTo-Json -Compress -Depth 10
    if ($index -and $identity -cne $baseline) { throw 'Incomparable inputs or outputs' }
    $baseline=$identity
    foreach ($line in ($log -split "\r?\n")) {
        if ($line -match 'Performance: (before profile|post source|artifact SHA|launch Git|build tag|toolchain preparation|toolchain verification|graph initialization|component ).*') {
            Write-Host "Phase $index $($Matches[0])"
        }
    }
    Write-Host "Warm $index profile=$($proof.profile.id) pid=$builderPid profileMs=$($meter.profileMs) clickToFirstStepMs=$($meter.firstStepMs) clickToWindowMs=$($meter.windowMs) cached=$($meter.cached) skipped=$($meter.skipped)"
}
