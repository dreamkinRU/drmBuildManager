# Windows toolchain discovery — DBM-004

Status: proposed; actual target-machine availability NOT RUN. Project-specific requirements belong to WORKER-02 issue #2; do not infer drmLLMstudio build commands.

## Runtime decision
| Runtime | Advantages | Costs |
|---|---|---|
| .NET (supported LTS) | Typed JSON/CLI, ProcessStartInfo.ArgumentList, async streams, Windows Job Object via narrow P/Invoke, self-contained win-x64 deployment | SDK needed to build; self-contained distribution larger; verify Windows 10 edition/build support |
| Rust | Native executable, explicit ownership, existing Rust familiarity, Windows APIs via windows crate | Cargo/MSVC setup and compile cost; more process/async/Win32 glue; architecture currently prefers .NET or PS7 |
| PowerShell 7 | Fast scripting, easy Windows diagnostics, good prototype | Requires pwsh installation, native argument/version differences, robust job/process lifecycle needs .NET interop, weaker distribution story |

Recommend .NET LTS self-contained win-x64 CLI, conditional on actual SDK and target Windows compatibility verified by MASTER. Do not pin an unverified SDK version. PS7 remains useful for reviewed acceptance scripts. Rust is a fallback only after architecture decision is amended. No engine implementation authorized here.

## Discovery order
For each required tool: explicit approved absolute path in profile/local configuration; trusted platform installation metadata; PATH search in order. Never search current project directory implicitly or execute arbitrary downloaded tools. Resolve canonical executable, record source of discovery, reject ambiguous/untrusted paths or require explicit selection. Probe with fixed argument array, bounded timeout, captured output and exit status; parse version against profile constraint. Missing, timeout, malformed output, incompatible version, or ambiguous resolution blocks dependent stages. Optional tool absence is NOT RUN for its dependent optional feature. No auto-install.

| Tool | Candidate probe (not executed) | Discovery notes |
|---|---|---|
| Git | git --version | approved path/PATH; record executable |
| .NET SDK | dotnet --list-sdks; dotnet --info | distinguish SDK from runtime; architecture and supported target OS |
| PowerShell 7 | pwsh -NoProfile -NonInteractive -Command '$PSVersionTable.PSVersion.ToString()' | fixed reviewed probe only, not interpolated project input |
| Rust | rustc --version --verbose; cargo --version | rustup toolchain if present; verify effective toolchain in project cwd |
| Node | node --version | verify architecture and profile version |
| Package manager | npm --version / pnpm --version / yarn --version | only profile-selected manager; Windows script shims require reviewed interpreter invocation, not arbitrary cmd strings |
| MSVC | vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -format json | locate VS installer metadata; verify actual compiler/linker and SDK in approved developer environment; do not assume PATH |
| CMake | cmake --version | only if profile requires |
| Ninja | ninja --version | only if profile requires |
| NSIS | makensis /VERSION | approved install path or PATH; verify actual packaging requirement |
| Vulkan SDK | profile-specific approved probe | optional unless verified build profile requires; SDK presence does not prove GPU inference |

MSVC environment initialization must use a reviewed fixed bootstrap and capture only required environment keys; no untrusted shell concatenation. If secure argument passing for a required shim is not implemented, BLOCKED rather than fallback to shell interpolation.

## Doctor output
Record Windows edition/build, architecture, CPU/RAM, free space on source/output volumes, GPU inventory when available, tool id/path/version/constraint/discovery source/probe exit code/duration/status/remediation. Never record credentials or full environment. Validate configured roots, writable run directory, available disk, Git repository identity, profile hash and version constraints. Do not claim disk requirement if profile does not provide it; block staging when required capacity is unknown.

## Acceptance (NOT RUN)
On Windows 10 and 11: missing tool; two PATH versions; explicit override; wrong architecture; incompatible version; timeout; spaces/Unicode in paths; missing MSVC workload/SDK; missing NSIS; non-admin account; untrusted executable in cwd; tool version changes after plan. Verify deterministic selection and actionable diagnostics. All probes above are specifications, not measured evidence. MASTER must combine with verified profile #2 and actual doctor results before runtime approval.
