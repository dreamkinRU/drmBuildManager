$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$schema = Get-Content (Join-Path $repoRoot 'profiles/drmllmstudio/profile.schema.json') -Raw | ConvertFrom-Json -AsHashtable
$profilePaths = @('profiles/drmllmstudio/profile.json', 'profiles/drmbuildmanager/profile.json', 'profiles/drmllmstudio-historical/profile.json', 'profiles/drmllmstudio-history-v0-1-16/profile.json')

function Assert-Keys($Value, [string[]]$Allowed, [string[]]$Required, [string]$Label) {
    $actual = @($Value.Keys)
    $unknown = @($actual | Where-Object { $_ -notin $Allowed })
    $missing = @($Required | Where-Object { $_ -notin $actual })
    if ($unknown.Count -gt 0) { throw "$Label contains unknown keys: $($unknown -join ', ')" }
    if ($missing.Count -gt 0) { throw "$Label misses required keys: $($missing -join ', ')" }
}

function Assert-Profile([string]$RelativePath) {
    $profile = Get-Content (Join-Path $repoRoot $RelativePath) -Raw | ConvertFrom-Json -AsHashtable
    $rootProps = @($schema.properties.Keys)
    Assert-Keys $profile $rootProps @($schema.required) $RelativePath

    if ($profile.Contains('releaseTag')) {
        if ($profile.releaseTag -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+ $profile.Contains('sourceSha')
    $hasRef = $profile.Contains('sourceRef')
    if ($hasSha -eq $hasRef) { throw "$RelativePath must contain exactly one of sourceSha or sourceRef." }
    if ($hasSha -and $profile.sourceSha -notmatch '^[a-f0-9]{40}$') { throw "$RelativePath sourceSha violates schema pattern." }
    if ($hasRef -and $profile.sourceRef -notmatch '^refs/(heads|remotes/origin|tags)/[A-Za-z0-9._/-]+$') { throw "$RelativePath sourceRef violates schema pattern." }
    if ($profile.Contains('repository') -and ($profile.repository -isnot [string] -or [string]::IsNullOrWhiteSpace($profile.repository))) { throw "$RelativePath repository must be a non-empty string." }
    if ($profile.target -ne $schema.properties.target.const) { throw "$RelativePath target violates schema const." }
    if ($profile.steps.Count -lt $schema.properties.steps.minItems) { throw "$RelativePath steps violates minItems." }
    if ($profile.outputs.Count -lt $schema.properties.outputs.minItems) { throw "$RelativePath outputs violates minItems." }

    if ($profile.Contains('prerequisites')) {
        $prerequisites = $profile.prerequisites
        $prerequisiteProps = @($schema.properties.prerequisites.properties.Keys)
        Assert-Keys $prerequisites $prerequisiteProps @() "$RelativePath prerequisites"
        foreach ($entry in $prerequisites.GetEnumerator()) {
            if ($entry.Value -isnot [string]) { throw "$RelativePath prerequisite $($entry.Name) must be a string." }
        }
        if ($prerequisites.Contains('sdkSha256') -and $prerequisites.sdkSha256 -notmatch '^[a-f0-9]{64}$') { throw "$RelativePath sdkSha256 violates schema pattern." }
    }

    $stepSchema = $schema.properties.steps.items
    $stepProps = @($stepSchema.properties.Keys)
    foreach ($step in $profile.steps) {
        Assert-Keys $step $stepProps @($stepSchema.required) "$RelativePath step"
        if ($step.operation -notin $stepSchema.properties.operation.enum) { throw "$RelativePath step.operation violates enum." }
        if ($step.verification -notin $stepSchema.properties.verification.enum) { throw "$RelativePath step.verification violates enum." }
        if ($step.execution -ne $stepSchema.properties.execution.const) { throw "$RelativePath step.execution violates const." }
        $hasExecutable = $step.Contains('executable') -and -not [string]::IsNullOrWhiteSpace([string]$step.executable)
        $hasArgs = $step.Contains('args') -and $null -ne $step.args
        $hasFrom = $step.Contains('from') -and -not [string]::IsNullOrWhiteSpace([string]$step.from)
        $hasTo = $step.Contains('to') -and -not [string]::IsNullOrWhiteSpace([string]$step.to)
        if ($step.operation -eq 'process' -and (!$hasExecutable -or !$hasArgs)) { throw "$RelativePath process step requires executable and args." }
        if ($step.operation -eq 'copy' -and (!$hasFrom -or !$hasTo)) { throw "$RelativePath copy step requires from and to." }
        if ($step.operation -eq 'mkdir' -and !$hasTo) { throw "$RelativePath mkdir step requires to." }
        if ($hasArgs) {
            foreach ($arg in $step.args) {
                if ($arg -isnot [string]) { throw "$RelativePath process arg must be a string." }
            }
        }
        if ($step.Contains('env') -and $null -ne $step.env) {
            foreach ($entry in $step.env.GetEnumerator()) {
                if ($entry.Value -isnot [string]) { throw "$RelativePath env value for $($entry.Name) must be a string." }
            }
        }
    }

    $outputSchema = $schema.properties.outputs.items
    $outputProps = @($outputSchema.properties.Keys)
    foreach ($output in $profile.outputs) {
        Assert-Keys $output $outputProps @($outputSchema.required) "$RelativePath output"
        if ($output.kind -notin $outputSchema.properties.kind.enum) { throw "$RelativePath output.kind violates enum." }
        if ($output.verification -notin $outputSchema.properties.verification.enum) { throw "$RelativePath output.verification violates enum." }
        if ($output.execution -ne $outputSchema.properties.execution.const) { throw "$RelativePath output.execution violates const." }
    }
    Write-Output "Profile schema contract: PASS ($RelativePath; $($profile.steps.Count) steps, $($profile.outputs.Count) outputs)"
}

foreach ($path in $profilePaths) { Assert-Profile $path }
exit 0
 -or !$profile.Contains('sourceSha')) { throw "$RelativePath invalid release identity." }
        $desktopBuild = @($profile.steps | Where-Object { $_.Contains('component') -and $_.component -eq 'desktop' -and $_.Contains('executable') -and $_.executable -eq 'cargo' -and $_.args -contains 'build' })
        if ($desktopBuild.Count -ne 1 -or !$desktopBuild[0].Contains('env') -or $desktopBuild[0].env.DRM_BUILD_RELEASE_TAG -ne $profile.releaseTag) { throw "$RelativePath missing release build environment." }
    }
    $hasSha = $profile.Contains('sourceSha')
    $hasRef = $profile.Contains('sourceRef')
    if ($hasSha -eq $hasRef) { throw "$RelativePath must contain exactly one of sourceSha or sourceRef." }
    if ($hasSha -and $profile.sourceSha -notmatch '^[a-f0-9]{40}$') { throw "$RelativePath sourceSha violates schema pattern." }
    if ($hasRef -and $profile.sourceRef -notmatch '^refs/(heads|remotes/origin|tags)/[A-Za-z0-9._/-]+$') { throw "$RelativePath sourceRef violates schema pattern." }
    if ($profile.Contains('repository') -and ($profile.repository -isnot [string] -or [string]::IsNullOrWhiteSpace($profile.repository))) { throw "$RelativePath repository must be a non-empty string." }
    if ($profile.target -ne $schema.properties.target.const) { throw "$RelativePath target violates schema const." }
    if ($profile.steps.Count -lt $schema.properties.steps.minItems) { throw "$RelativePath steps violates minItems." }
    if ($profile.outputs.Count -lt $schema.properties.outputs.minItems) { throw "$RelativePath outputs violates minItems." }

    if ($profile.Contains('prerequisites')) {
        $prerequisites = $profile.prerequisites
        $prerequisiteProps = @($schema.properties.prerequisites.properties.Keys)
        Assert-Keys $prerequisites $prerequisiteProps @() "$RelativePath prerequisites"
        foreach ($entry in $prerequisites.GetEnumerator()) {
            if ($entry.Value -isnot [string]) { throw "$RelativePath prerequisite $($entry.Name) must be a string." }
        }
        if ($prerequisites.Contains('sdkSha256') -and $prerequisites.sdkSha256 -notmatch '^[a-f0-9]{64}$') { throw "$RelativePath sdkSha256 violates schema pattern." }
    }

    $stepSchema = $schema.properties.steps.items
    $stepProps = @($stepSchema.properties.Keys)
    foreach ($step in $profile.steps) {
        Assert-Keys $step $stepProps @($stepSchema.required) "$RelativePath step"
        if ($step.operation -notin $stepSchema.properties.operation.enum) { throw "$RelativePath step.operation violates enum." }
        if ($step.verification -notin $stepSchema.properties.verification.enum) { throw "$RelativePath step.verification violates enum." }
        if ($step.execution -ne $stepSchema.properties.execution.const) { throw "$RelativePath step.execution violates const." }
        $hasExecutable = $step.Contains('executable') -and -not [string]::IsNullOrWhiteSpace([string]$step.executable)
        $hasArgs = $step.Contains('args') -and $null -ne $step.args
        $hasFrom = $step.Contains('from') -and -not [string]::IsNullOrWhiteSpace([string]$step.from)
        $hasTo = $step.Contains('to') -and -not [string]::IsNullOrWhiteSpace([string]$step.to)
        if ($step.operation -eq 'process' -and (!$hasExecutable -or !$hasArgs)) { throw "$RelativePath process step requires executable and args." }
        if ($step.operation -eq 'copy' -and (!$hasFrom -or !$hasTo)) { throw "$RelativePath copy step requires from and to." }
        if ($step.operation -eq 'mkdir' -and !$hasTo) { throw "$RelativePath mkdir step requires to." }
        if ($hasArgs) {
            foreach ($arg in $step.args) {
                if ($arg -isnot [string]) { throw "$RelativePath process arg must be a string." }
            }
        }
        if ($step.Contains('env') -and $null -ne $step.env) {
            foreach ($entry in $step.env.GetEnumerator()) {
                if ($entry.Value -isnot [string]) { throw "$RelativePath env value for $($entry.Name) must be a string." }
            }
        }
    }

    $outputSchema = $schema.properties.outputs.items
    $outputProps = @($outputSchema.properties.Keys)
    foreach ($output in $profile.outputs) {
        Assert-Keys $output $outputProps @($outputSchema.required) "$RelativePath output"
        if ($output.kind -notin $outputSchema.properties.kind.enum) { throw "$RelativePath output.kind violates enum." }
        if ($output.verification -notin $outputSchema.properties.verification.enum) { throw "$RelativePath output.verification violates enum." }
        if ($output.execution -ne $outputSchema.properties.execution.const) { throw "$RelativePath output.execution violates const." }
    }
    Write-Output "Profile schema contract: PASS ($RelativePath; $($profile.steps.Count) steps, $($profile.outputs.Count) outputs)"
}

foreach ($path in $profilePaths) { Assert-Profile $path }
exit 0
