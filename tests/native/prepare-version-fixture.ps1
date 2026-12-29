param([Parameter(Mandatory=$true)][string]$Evidence,[switch]$Dirty,[switch]$MatchingStaged)
$ErrorActionPreference='Stop'
$root=(Resolve-Path $Evidence).Path
if($Dirty -and $MatchingStaged){throw 'Choose exactly one dirty fixture type'}
$suffix=if($Dirty){'-dirty'}elseif($MatchingStaged){'-matching-staged'}else{''}
$origin=Join-Path $root "version-origin$suffix.git"
$workspace=Join-Path $root "version-workspace$suffix"
$source=Join-Path $root "version-source$suffix"
$profiles=Join-Path $root 'profiles/version-fixture'
New-Item -ItemType Directory -Force $source,$profiles | Out-Null
& git init --bare --initial-branch=main $origin
if($LASTEXITCODE) {throw 'origin init failed'}
& git init -b main $source
if($LASTEXITCODE) {throw 'source init failed'}
& git -C $source config user.email ci@example.invalid
& git -C $source config user.name 'GUI Version Acceptance'
[IO.File]::WriteAllText((Join-Path $source 'main.rs'),'fn main(){println!("old");}',[Text.UTF8Encoding]::new($false))
& git -C $source add main.rs
& git -C $source commit -m 'Old local version'
if($LASTEXITCODE) {throw 'old commit failed'}
$old=(& git -C $source rev-parse HEAD).Trim()
& git -C $source remote add origin $origin
& git -C $source push -u origin main
if($LASTEXITCODE) {throw 'initial push failed'}
& git clone --branch main $origin $workspace
if($LASTEXITCODE) {throw 'clone failed'}
[IO.File]::WriteAllText((Join-Path $source 'main.rs'),@'
fn main(){
  let here=std::env::current_exe().unwrap();
  std::fs::write(here.parent().unwrap().join("gui-fixture-launched.txt"),"launched").unwrap();
}
'@,[Text.UTF8Encoding]::new($false))
if($MatchingStaged){
  $rel='docs/quality/UI_ACCEPTANCE_v0.1.23.ps1'
  foreach($dir in @($source,$workspace)){
    $file=Join-Path $dir $rel
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    [IO.File]::WriteAllText($file,'identical acceptance script',[Text.UTF8Encoding]::new($false))
    & git -C $dir add -- $rel
    if($LASTEXITCODE){throw 'matching staged fixture could not be staged'}
  }
}
& git -C $source add main.rs
& git -C $source commit -m 'Recommended compilable version'
if($LASTEXITCODE) {throw 'new commit failed'}
$target=(& git -C $source rev-parse HEAD).Trim()
& git -C $source push origin main
if($LASTEXITCODE) {throw 'target push failed'}
& git -C $workspace update-ref -d refs/remotes/origin/main
if($LASTEXITCODE) {throw 'bootstrap tracking ref cleanup failed'}
$profile=@{
 sourceRef='refs/remotes/origin/main'
 steps=@(@{operation='process';cwd='.';executable='rustc';args=@('main.rs','-o','fixture.exe')})
 outputs=@(@{kind='desktop';path='fixture.exe'})
}|ConvertTo-Json -Depth 8
[IO.File]::WriteAllText((Join-Path $profiles 'profile.json'),$profile,[Text.UTF8Encoding]::new($false))
if((& git -C $workspace rev-parse HEAD).Trim() -ne $old) {throw 'initial workspace SHA mismatch'}
if($Dirty){
  [IO.File]::WriteAllText((Join-Path $workspace 'main.rs'),'staged original')
  & git -C $workspace add main.rs
  if($LASTEXITCODE){throw 'stage local edit failed'}
  [IO.File]::WriteAllText((Join-Path $workspace 'main.rs'),'unstaged original')
  [IO.File]::WriteAllText((Join-Path $workspace 'notes.txt'),'untracked original')
  if ((& git -C $workspace status --porcelain) -notcontains 'MM main.rs'){throw 'dirty staged/unstaged fixture not prepared'}
}
# Isolate this scenario from the earlier fixture and persisted UI state.
Remove-Item (Join-Path $root 'profiles/gui-fixture') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $root 'profiles/drmllmstudio') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $root 'profiles/drmbuildmanager') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $root 'projects.json') -Force -ErrorAction SilentlyContinue
if($Dirty){
  # Legacy registry contains service worktrees first, without the primary entry.
  # The same-name independent clone has the same origin and must survive recovery.
  & git -C $workspace fetch origin main
  if($LASTEXITCODE){throw 'fixture fetch failed'}
  $copies=Join-Path $root 'worktrees'
  New-Item -ItemType Directory -Force $copies | Out-Null
  $copyOld=Join-Path $copies ("ver-"+$old.Substring(0,8))
  $copyTarget=Join-Path $copies ("ver-"+$target.Substring(0,8))
  & git -C $workspace worktree add --detach -- $copyOld $old
  if($LASTEXITCODE){throw 'old service worktree failed'}
  & git -C $workspace worktree add --detach -- $copyTarget $target
  if($LASTEXITCODE){throw 'target service worktree failed'}
  & git -C $workspace update-ref -d refs/remotes/origin/main
  if($LASTEXITCODE){throw 'tracking reset failed'}
  $other=Join-Path $root 'same-name/version-workspace-dirty'
  New-Item -ItemType Directory -Force (Split-Path $other) | Out-Null
  & git clone --branch main $origin $other
  if($LASTEXITCODE){throw 'same name repository clone failed'}
  $legacy=@(
    @{workspace=$copyTarget;origin=$origin;sha=$target;branch='HEAD';dirty=$false},
    @{workspace=$copyOld;origin=$origin;sha=$old;branch='HEAD';dirty=$false},
    @{workspace=$other;origin=$origin;sha=$target;branch='main';dirty=$false}
  ) | ConvertTo-Json -Depth 4
  [IO.File]::WriteAllText((Join-Path $root 'projects.json'),$legacy,[Text.UTF8Encoding]::new($false))
}
$proof=Join-Path $root "version-gui-acceptance$suffix.json"
"DBM_CI_GUI_WORKSPACE=$workspace" >> $env:GITHUB_ENV
"DBM_CI_GUI_EVIDENCE=$proof" >> $env:GITHUB_ENV
"DBM_CI_VERSION_CASE=true" >> $env:GITHUB_ENV
"DBM_CI_DIRTY_CASE=$($Dirty.IsPresent.ToString().ToLowerInvariant())" >> $env:GITHUB_ENV
"DBM_CI_MATCHING_STAGED_CASE=$($MatchingStaged.IsPresent.ToString().ToLowerInvariant())" >> $env:GITHUB_ENV
Write-Host "Version fixture: $old -> $target; origin $origin"
