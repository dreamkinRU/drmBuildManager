$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$profile = Get-Content (Join-Path $repoRoot 'profiles/drmllmstudio/profile.json') -Raw | ConvertFrom-Json -AsHashtable
$schema = Get-Content (Join-Path $repoRoot 'profiles/drmllmstudio/profile.schema.json') -Raw | ConvertFrom-Json -AsHashtable

function Assert-Keys($Value, [string[]]$Allowed, [string[]]$Required, [string]$Label) {
    $actual = @($Value.Keys)
    $unknown = @($actual | Where-Object { $_ -notin $Allowed })
    $missing = @($Required | Where-Object { $_ -notin $actual })
    if ($unknown.Count -gt 0) { throw "$Label contains unknown keys: $($unknown -join ', ')" }
    if ($missing.Count -gt 0) { throw "$Label misses required keys: $($missing -join ', ')" }
}

$rootProps = @($schema.properties.Keys)
Assert-Keys $profile $rootProps @($schema.required) 'profile'
if ($profile.sourceSha -notmatch '^[a-f0-9]{40}$') { throw 'sourceSha violates schema pattern.' }
if ($profile.target -ne $schema.properties.target.const) { throw 'target violates schema const.' }
if ($profile.steps.Count -lt $schema.properties.steps.minItems) { throw 'steps violates minItems.' }
if ($profile.outputs.Count -lt $schema.properties.outputs.minItems) { throw 'outputs violates minItems.' }

$stepSchema = $schema.properties.steps.items
$stepProps = @($stepSchema.properties.Keys)
foreach ($step in $profile.steps) {
    Assert-Keys $step $stepProps @($stepSchema.required) 'step'
    if ($step.operation -notin $stepSchema.properties.operation.enum) { throw 'step.operation violates enum.' }
    if ($step.verification -notin $stepSchema.properties.verification.enum) { throw 'step.verification violates enum.' }
    if ($step.execution -ne $stepSchema.properties.execution.const) { throw 'step.execution violates const.' }
    if ($step.operation -eq 'process' -and (!$step.executable -or $null -eq $step.args)) { throw 'process step requires executable and args.' }
    if ($step.operation -eq 'copy' -and (!$step.from -or !$step.to)) { throw 'copy step requires from and to.' }
    if ($step.operation -eq 'mkdir' -and !$step.to) { throw 'mkdir step requires to.' }
    if ($null -ne $step.env) {
        foreach ($entry in $step.env.GetEnumerator()) {
            if ($entry.Value -isnot [string]) { throw "env value for $($entry.Name) must be a string." }
        }
    }
}

$outputSchema = $schema.properties.outputs.items
$outputProps = @($outputSchema.properties.Keys)
foreach ($output in $profile.outputs) {
    Assert-Keys $output $outputProps @($outputSchema.required) 'output'
    if ($output.kind -notin $outputSchema.properties.kind.enum) { throw 'output.kind violates enum.' }
    if ($output.verification -notin $outputSchema.properties.verification.enum) { throw 'output.verification violates enum.' }
    if ($output.execution -ne $outputSchema.properties.execution.const) { throw 'output.execution violates const.' }
}

Write-Output "Profile schema contract: PASS ($($profile.steps.Count) steps, $($profile.outputs.Count) outputs; supported declared constraints)"
exit 0
