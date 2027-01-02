$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$trusted=Join-Path $root 'studio-a1-trusted'
$cache=Join-Path $root 'npm-cache'
$sha='70243e02de65b76022b0d9fe22969cbb625f793a'
$origin='https://github.com/dreamkinRU/drmLLMstudio.git'
if (Test-Path -LiteralPath $trusted) { throw "Trusted directory already exists. It will not be overwritten: $trusted" }
if (Test-Path -LiteralPath $cache) { throw "npm-cache already exists. Use a fresh extracted kit: $cache" }
if (!(Get-Command git -ErrorAction SilentlyContinue) -or !(Get-Command npm.cmd -ErrorAction SilentlyContinue) -or !(Get-Command node -ErrorAction SilentlyContinue)) { throw 'Git and Node.js/npm must be on PATH' }
New-Item -ItemType Directory -Path $trusted | Out-Null
& git -C $trusted init -q --template=
if ($LASTEXITCODE) { throw 'git init failed' }
& git -C $trusted remote add origin $origin
if ($LASTEXITCODE) { throw 'git remote failed' }
& git -C $trusted -c core.hooksPath=NUL -c submodule.recurse=false fetch --depth 1 --no-tags origin $sha
if ($LASTEXITCODE) { throw 'Fetch of pinned Studio SHA failed' }
& git -C $trusted -c core.hooksPath=NUL -c submodule.recurse=false checkout --detach FETCH_HEAD
if ($LASTEXITCODE) { throw 'Checkout failed' }
if ((& git -C $trusted rev-parse HEAD).Trim() -ne $sha) { throw 'Wrong Studio SHA' }
if (!(Test-Path -LiteralPath "$trusted/apps/desktop/dev/live.mjs" -PathType Leaf)) { throw 'Missing A1 runtime' }
& npm.cmd --prefix "$trusted/apps/desktop" --cache $cache ci --no-audit --no-fund
if ($LASTEXITCODE) { throw 'npm ci failed; directory retained for diagnosis' }
if (!(Test-Path -LiteralPath "$trusted/apps/desktop/node_modules/esbuild/package.json" -PathType Leaf)) { throw 'Missing esbuild' }
if (@(& git -C $trusted status --porcelain).Count -ne 0) { throw 'Trusted checkout is dirty' }
Write-Host "Select this exact path in the Studio A1 runtime field: $trusted"
