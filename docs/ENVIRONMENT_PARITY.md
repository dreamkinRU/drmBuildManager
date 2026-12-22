# Environment parity — Studio native build

Evidence: owner local build log (Builder 0.1.7), subsequent 0.1.8 screenshot, and Production run [51158022269](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51158022269), job 157995608557. Both target Studio 690bdbb2c48558bf943064526e6171320ddb1fcd.

| Field | Local | CI |
|---|---|---|
| OS | Windows 10 | Windows Server 2025, windows-2025-vs2026 |
| VS installation | 18 Insiders | 18 Enterprise |
| MSVC tools | 14.52.37025 | 14.52.37025 |
| Windows SDK | exact version unknown | 10.0.26100.0 |
| CMake | 4.1.3 | effective version not established |
| Ninja | 1.13.1 | effective version not established |
| Rust | 1.100.1 | effective version not established |
| Native parallelism | 2 in failing CMake command | benchmark reports 1 |
| Vulkan | portable SDK | portable SDK |
| Result | step 5 Cargo 101, CMake 1 | GUI build and launch PASS |

The same MSVC version succeeds in CI; edition, OS, SDK, tool resolution, parallelism and native cache state remain distinct. The rustfmt warning is explicitly nonfatal. No primary compiler/shader error is established.

## Next regression gate
Capture actual executable paths and versions from the spawned native process environment (not merely provisioning), SDK version, glslc hash, CMakeCache compiler/generator paths and first failing Ninja diagnostic. Compare jobs 1 and 2 using the same source and toolchain. Preserve shared Cargo registry, tool downloads and existing target directories; use an isolated native target for a controlled cold comparison only if necessary. Do not treat hosted CI as physical Windows 10 acceptance. No automatic cache purge or toolchain downgrade.
