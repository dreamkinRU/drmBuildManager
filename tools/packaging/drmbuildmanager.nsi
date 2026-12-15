!include "MUI2.nsh"
Unicode True
Name "drmBuildManager"
OutFile "dist\drmBuildManager-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\drmBuildManager"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show

Section "drmBuildManager"
    SetOutPath "$INSTDIR"
    File "dist\DrmBuildManager.exe"
    File "dist\BUILD.md"
    SetOutPath "$INSTDIR\profiles\drmllmstudio"
    File "dist\profiles\drmllmstudio\profile.json"
    File "dist\profiles\drmllmstudio\profile.schema.json"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
    Delete "$INSTDIR\DrmBuildManager.exe"
    Delete "$INSTDIR\BUILD.md"
    Delete "$INSTDIR\profiles\drmllmstudio\profile.json"
    Delete "$INSTDIR\profiles\drmllmstudio\profile.schema.json"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR\profiles\drmllmstudio"
    RMDir "$INSTDIR\profiles"
    RMDir "$INSTDIR"
SectionEnd
