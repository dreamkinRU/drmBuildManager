# drmBuildManager CLI — initial slice

Target: .NET 10. Commands in this slice: `doctor --json`, `projects --json`, and `plan --project ID --ref <40-hex-sha> --mode portable|installer --json`.

This version is read-only. It does not install tools, fetch Git refs, checkout source, execute profile steps, build, package, install, or launch applications.

## Usage

```powershell
dotnet run --project src/drmbuildmanager -- doctor --json
dotnet run --project src/drmbuildmanager -- projects --json
dotnet run --project src/drmbuildmanager -- plan --project drmllmstudio --ref 54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1 --mode installer --json
```

The repository root is discovered by walking up from the current directory until a `profiles/` directory is found. Use `--root <path>` to specify it explicitly.

Exit codes: 0 operation completed; 2 invalid input; 3 missing prerequisites or stale/unsupported profile; 4 operation failure; 5 cancelled; 6 internal error. `doctor` reports tool probes but does not install or repair tools. Probe stdout/stderr is bounded and not returned in full.
