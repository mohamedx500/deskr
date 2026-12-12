!ifndef STAGE_DIR
  !error "STAGE_DIR must be defined (pass /DSTAGE_DIR=...)"
!endif
!ifndef OUT_EXE
  !error "OUT_EXE must be defined (pass /DOUT_EXE=...)"
!endif

Name "deskr"
OutFile "${OUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\deskr"
InstallDirRegKey HKCU "Software\deskr" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

Section "deskr (Per-User)"
  SetOutPath "$INSTDIR"
  File "${STAGE_DIR}\deskr.exe"
  File /nonfatal "${STAGE_DIR}\deskr-center.exe"
  File /nonfatal "${STAGE_DIR}\deskr_xaml_styler.dll"
  File "${STAGE_DIR}\LICENSE-MIT"
  File "${STAGE_DIR}\LICENSE-APACHE"
  File "${STAGE_DIR}\README.md"

  SetOutPath "$INSTDIR\locales"
  File "${STAGE_DIR}\locales\en.toml"
  File "${STAGE_DIR}\locales\ar.toml"

  SetOutPath "$INSTDIR\assets"
  File /r "${STAGE_DIR}\assets\*.*"
  SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\deskr"
  CreateShortcut "$SMPROGRAMS\deskr\deskr.lnk" "$INSTDIR\deskr.exe" "--host"
  CreateShortcut "$SMPROGRAMS\deskr\deskr Control Center.lnk" "$INSTDIR\deskr.exe" "--center"
  CreateShortcut "$SMPROGRAMS\deskr\deskr Restore Windows Defaults.lnk" "$INSTDIR\deskr.exe" "--restore-defaults"
  CreateShortcut "$SMPROGRAMS\deskr\Uninstall deskr.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\deskr" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "DisplayName" "deskr"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "DisplayVersion" "1.0.0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "Publisher" "deskr Contributors"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ExecWait '"$INSTDIR\deskr.exe" --restore-defaults'
  ExecWait '"$INSTDIR\deskr.exe" --shutdown'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Deskr"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "deskr"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Deskr"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "deskr"

  Delete "$SMPROGRAMS\deskr\deskr.lnk"
  Delete "$SMPROGRAMS\deskr\deskr Control Center.lnk"
  Delete "$SMPROGRAMS\deskr\deskr Restore Windows Defaults.lnk"
  Delete "$SMPROGRAMS\deskr\Uninstall deskr.lnk"
  RMDir "$SMPROGRAMS\deskr"

  Delete "$INSTDIR\locales\en.toml"
  Delete "$INSTDIR\locales\ar.toml"
  RMDir "$INSTDIR\locales"
  RMDir /r "$INSTDIR\assets"
  Delete "$INSTDIR\deskr.exe"
  Delete "$INSTDIR\deskr-center.exe"
  Delete "$INSTDIR\deskr_xaml_styler.dll"
  Delete "$INSTDIR\LICENSE-MIT"
  Delete "$INSTDIR\LICENSE-APACHE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr"
  DeleteRegKey HKCU "Software\deskr"
SectionEnd
