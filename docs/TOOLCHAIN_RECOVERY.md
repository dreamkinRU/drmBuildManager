# Builder 0.1.5 Preview — Toolchain Recovery

Physical owner failure in v0.1.4: after `[step 0]` log-path event,
the separate PowerShell toolchain bootstrap emitted no new messages for 65 seconds;
owner stopped the build, after which the engine returned
`Подготовка инструментов остановлена`. This was a **user cancellation**,
not proof of a stuck compiler or failure in Vulkan. The exact blocking operation
on the owner's Windows 10 machine is unknown.

Changes in 0.1.5:
- Explicit phase events for local Rust toolchain checks, pinned Rust installation,
  Node version comparison/download, CMake/Ninja cache checks, LLVM install/extract,
  and Vulkan SDK resolution. Never infer a download from a delayed build.
- Emit a heartbeat every five seconds with elapsed time and active phase, including
  before the first compiler command; the same messages reach the GUI and persistent
  `logs/build-*.log`.
- Check existing PATH and local dependency cache before attempting downloads.
  Existing native targets/receipts and user project data are **not cleaned**.
- Pinned network operations use finite request timeouts; the entire preparation
  has a bounded timeout. User Stop terminates the child PowerShell and descendants
  via the same Windows Job Object as the compiler and distinguishes cancellation
  from timeout in the manifest.
- Windows regression tests run real PowerShell child processes, record phase
  events, verify cancellation, and verify timeout.

Release conditions: Fast and Production for **the same HEAD** must pass before
publishing v0.1.5 Preview. Then test real in-app 0.1.4 → 0.1.5 upgrade and
relaunch without changing Stable. On owner Windows 10, retry Studio build and
verify the phase reported when slow; test local Vulkan separately. No self-approval.

Scope boundaries: main unchanged, PR #26 Draft, native caches preserved, no
independent workers, no stable release.
