# P0 isolated DEV acceptance for Studio A1 / Windows path guard
Builder source: b98e614dc5672a5704df2902a890eecd2e181507; Studio trusted runtime: 70243e02de65b76022b0d9fe22969cbb625f793a.
Test candidate only. No release, no overwrite of installed Builder, no stable/main/cache writes.
Extract this ZIP into a **new folder**, not your previous acceptance kit. Open PowerShell in that folder.
Run:
```powershell
powershell -NoProfile -File .\Prepare-Studio-A1.ps1
powershell -NoProfile -File .\Start-DBM-DEV.ps1
```
In the isolated Builder, select the existing drmLLMstudio project (do not update its main worktree);
in DEV panel choose the *new* studio-a1-trusted folder printed by Prepare, branch develop, then DEV.
Report both actual runtime result and first "DEV path verification failed" diagnostic if any.
The new Studio runtime distinguishes true reparse points from PowerShell errors, but this
candidate has not been physically accepted: Windows CI checks alone cannot prove your machine.
No production build, no Studio Core/Shader compilation. Do not copy EXE onto installed Builder.
