!include "MUI2.nsh"
!ifndef ROOT_DIR
    !error "Pass /DROOT_DIR=<absolute repository checkout path> to makensis"
!endif
Unicode True
Name "drmBuildManager"
OutFile "${ROOT_DIR}\dist\drmBuildManager-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\drmBuildManager"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show

Section "drmBuildManager"
    SetOutPath "$INSTDIR"
    File "${ROOT_DIR}\dist\DrmBuildManager.exe"
    File "${ROOT_DIR}\dist\DrmBuildManager.Gui.exe"
    File "${ROOT_DIR}\dist\BUILD.md"
    SetOutPath "$INSTDIR\profiles\drmllmstudio"
    File "${ROOT_DIR}\dist\profiles\drmllmstudio\profile.json"
    File "${ROOT_DIR}\dist\profiles\drmllmstudio\profile.schema.json"
    SetOutPath "$INSTDIR"
    CreateShortCut "$SMPROGRAMS\drmBuildManager.lnk" "$INSTDIR\DrmBuildManager.Gui.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
    Delete "$INSTDIR\DrmBuildManager.exe"
    Delete "$INSTDIR\DrmBuildManager.Gui.exe"
    Delete "$SMPROGRAMS\drmBuildManager.lnk"
    Delete "$INSTDIR\BUILD.md"
    Delete "$INSTDIR\profiles\drmllmstudio\profile.json"
    Delete "$INSTDIR\profiles\drmllmstudio\profile.schema.json"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR\profiles\drmllmstudio"
    RMDir "$INSTDIR\profiles"
    RMDir "$INSTDIR"
SectionEnd
