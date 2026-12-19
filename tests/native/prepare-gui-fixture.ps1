param([Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
$root=(Resolve-Path $Evidence).Path
$fixture=Join-Path $root 'gui-fixture'
$profiles=Join-Path $root 'profiles/gui-fixture'
New-Item -ItemType Directory -Force $fixture,$profiles | Out-Null
$code=@'
fn main(){
  let here=std::env::current_exe().unwrap();
  std::fs::write(here.parent().unwrap().join("gui-fixture-launched.txt"),"launched").unwrap();
}
'@
[IO.File]::WriteAllText((Join-Path $fixture 'main.rs'),$code,[Text.UTF8Encoding]::new($false))
& git init -b main $fixture
if ($LASTEXITCODE -ne 0) { throw 'Fixture git init failed' }
& git -C $fixture config user.email 'ci-fixture@example.invalid'
& git -C $fixture config user.name 'GUI Acceptance'
& git -C $fixture add main.rs
& git -C $fixture commit -m 'Pinned compilable Windows fixture'
if ($LASTEXITCODE -ne 0) { throw 'Fixture commit failed' }
$sha=(& git -C $fixture rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $sha -notmatch '^[0-9a-f]{40}$') { throw 'Invalid fixture Git SHA' }
$profile=@{
  sourceSha=$sha
  steps=@(@{operation='process';cwd='.';executable='rustc';args=@('main.rs','-o','fixture.exe')})
  outputs=@(@{kind='desktop';path='fixture.exe'})
} | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText((Join-Path $profiles 'profile.json'),$profile,[Text.UTF8Encoding]::new($false))
$evidence=Join-Path $root 'gui-acceptance.json'
Add-Content -Path $env:GITHUB_ENV -Value "DBM_CI_GUI_WORKSPACE=$fixture"
Add-Content -Path $env:GITHUB_ENV -Value "DBM_CI_GUI_EVIDENCE=$evidence"
Write-Host "Pinned GUI fixture: $sha at $fixture"
