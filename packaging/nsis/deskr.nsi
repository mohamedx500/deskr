Unicode True

!ifndef STAGE_DIR
  !error "STAGE_DIR must be defined (pass /DSTAGE_DIR=...)"
!endif
!ifndef OUT_EXE
  !error "OUT_EXE must be defined (pass /DOUT_EXE=...)"
!endif
!ifndef APP_VERSION
  !define APP_VERSION "1.0.4"
!endif

!include "MUI2.nsh"
!include "Sections.nsh"
!include "FileFunc.nsh"

!define APP_NAME "Deskr"
!define APP_PUBLISHER "Deskr Contributors"
!define APP_URL "https://github.com/mohamedx500/deskr"
!define UNINST_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Deskr"
!define RUN_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

Name "${APP_NAME} ${APP_VERSION}"
Caption "${APP_NAME} Setup"
OutFile "${OUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\Deskr"
InstallDirRegKey HKCU "Software\Deskr" "InstallDir"
RequestExecutionLevel user
BrandingText "${APP_NAME} ${APP_VERSION}"
SetCompressor zlib

; Version metadata embedded in setup.exe
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "MIT OR Apache-2.0"

; Modern UI 2 branding & page configuration
!define MUI_ABORTWARNING
!ifdef ICON_PATH
  !define MUI_ICON "${ICON_PATH}"
  !define MUI_UNICON "${ICON_PATH}"
!endif

!define MUI_WELCOMEPAGE_TITLE "Welcome to ${APP_NAME} Setup"
!define MUI_WELCOMEPAGE_TEXT "Setup will guide you through installing ${APP_NAME} ${APP_VERSION} — Desktop Organization and Windows 11 Styling.$\r$\n$\r$\n${APP_NAME} installs cleanly for your Windows user account with no administrator privileges required.$\r$\n$\r$\nClick Next to continue."

!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_TITLE "Completing ${APP_NAME} Setup"
!define MUI_FINISHPAGE_TEXT "${APP_NAME} has been installed on your computer.$\r$\n$\r$\nClick Finish to close Setup."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME} now"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchDeskrAfterInstall

; Required interactive wizard pages (in order)
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller wizard pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Var SkipShortcuts
Var RegSubkey
Var IsUpgrade

Function .onInit
  ReadEnvStr $SkipShortcuts "DESKR_SKIP_SHORTCUTS"
  ReadEnvStr $RegSubkey "DESKR_REG_SUBKEY"
  ReadEnvStr $IsUpgrade "DESKR_UPGRADE"
  StrCmp $RegSubkey "" 0 +2
    StrCpy $RegSubkey "${UNINST_REG_KEY}"
FunctionEnd

Function LaunchDeskrAfterInstall
  SetOutPath "$INSTDIR"
  IfFileExists "$INSTDIR\deskr-center.exe" 0 launch_fallback
    Exec '"$INSTDIR\deskr-center.exe"'
    Return
  launch_fallback:
    Exec '"$INSTDIR\deskr.exe" --center'
FunctionEnd

!macro SafeInstallFile SRC_FILE DST_NAME
  !define _SAFE_ID "${__LINE__}"
  ; Best-effort cleanup of stale rename-aside files from earlier upgrades
  Delete "$INSTDIR\${DST_NAME}.old"
  Delete "$INSTDIR\${DST_NAME}.old.2"
  Delete "$INSTDIR\${DST_NAME}.old.3"

  ; Probe/remove existing target first so mapped DLLs (explorer.exe/dllhost.exe) rename aside cleanly
  ; without silent-mode sharing violations or interactive retry popups.
  IfFileExists "$INSTDIR\${DST_NAME}" 0 safe_extract_${_SAFE_ID}
    Delete "$INSTDIR\${DST_NAME}"
    IfFileExists "$INSTDIR\${DST_NAME}" 0 safe_extract_${_SAFE_ID}
      ClearErrors
      Rename "$INSTDIR\${DST_NAME}" "$INSTDIR\${DST_NAME}.old"
      IfFileExists "$INSTDIR\${DST_NAME}" 0 safe_renamed_1_${_SAFE_ID}
        ClearErrors
        Rename "$INSTDIR\${DST_NAME}" "$INSTDIR\${DST_NAME}.old.2"
        IfFileExists "$INSTDIR\${DST_NAME}" 0 safe_renamed_2_${_SAFE_ID}
          ClearErrors
          Rename "$INSTDIR\${DST_NAME}" "$INSTDIR\${DST_NAME}.old.3"
          IfFileExists "$INSTDIR\${DST_NAME}" safe_fail_${_SAFE_ID} safe_renamed_3_${_SAFE_ID}
      safe_renamed_1_${_SAFE_ID}:
        Delete /REBOOTOK "$INSTDIR\${DST_NAME}.old"
        Goto safe_extract_${_SAFE_ID}
      safe_renamed_2_${_SAFE_ID}:
        Delete /REBOOTOK "$INSTDIR\${DST_NAME}.old.2"
        Goto safe_extract_${_SAFE_ID}
      safe_renamed_3_${_SAFE_ID}:
        Delete /REBOOTOK "$INSTDIR\${DST_NAME}.old.3"
  safe_extract_${_SAFE_ID}:
    ClearErrors
    File "/oname=${DST_NAME}" "${SRC_FILE}"
    IfErrors safe_fail_${_SAFE_ID} safe_ok_${_SAFE_ID}
  safe_fail_${_SAFE_ID}:
    SetErrors
    Abort "Failed to install ${DST_NAME} (file locked or access denied)"
  safe_ok_${_SAFE_ID}:
  !undef _SAFE_ID
!macroend

Section "Deskr Application (Required)" SecApp
  SectionIn RO

  ; Gracefully stop any running Deskr instance installed in this target folder
  ; (skipped during automated smoke tests and in-app silent upgrades where the handoff helper already stopped Deskr).
  StrCmp $SkipShortcuts "1" skip_stop
  StrCmp $IsUpgrade "1" skip_stop
  IfFileExists "$INSTDIR\deskr.exe" 0 skip_stop
    nsExec::ExecToStack '"$INSTDIR\deskr.exe" --shutdown'
    Pop $0
    Pop $1
    Sleep 400
  skip_stop:

  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\*.old"
  Delete "$INSTDIR\*.old.*"
  !insertmacro SafeInstallFile "${STAGE_DIR}\deskr.exe" "deskr.exe"
  !insertmacro SafeInstallFile "${STAGE_DIR}\deskr-center.exe" "deskr-center.exe"
  !insertmacro SafeInstallFile "${STAGE_DIR}\deskr_xaml_styler.dll" "deskr_xaml_styler.dll"
  !insertmacro SafeInstallFile "${STAGE_DIR}\deskr_shell_menu.dll" "deskr_shell_menu.dll"
  File "${STAGE_DIR}\LICENSE-MIT"
  File "${STAGE_DIR}\LICENSE-APACHE"
  File "${STAGE_DIR}\README.md"

  SetOutPath "$INSTDIR\locales"
  File "${STAGE_DIR}\locales\en.toml"
  File "${STAGE_DIR}\locales\ar.toml"

  SetOutPath "$INSTDIR\assets"
  File /r "${STAGE_DIR}\assets\*.*"
  SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu shortcuts (skipped only when automated smoke test sets DESKR_SKIP_SHORTCUTS=1)
  StrCmp $SkipShortcuts "1" skip_start_menu
    CreateDirectory "$SMPROGRAMS\Deskr"
    IfFileExists "$INSTDIR\deskr-center.exe" 0 sm_fallback
      CreateShortcut "$SMPROGRAMS\Deskr\Deskr.lnk" "$INSTDIR\deskr-center.exe" "" "$INSTDIR\deskr.exe" 0
      Goto sm_rest
    sm_fallback:
      CreateShortcut "$SMPROGRAMS\Deskr\Deskr.lnk" "$INSTDIR\deskr.exe" "--center" "$INSTDIR\deskr.exe" 0
    sm_rest:
    CreateShortcut "$SMPROGRAMS\Deskr\Deskr Restore Windows Defaults.lnk" "$INSTDIR\deskr.exe" "--restore-defaults" "$INSTDIR\deskr.exe" 0
    CreateShortcut "$SMPROGRAMS\Deskr\Uninstall Deskr.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0
  skip_start_menu:

  ; Compute installed size in KB for Add/Remove Programs
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0

  ; Clean up legacy lowercase Uninstall\deskr key if upgrading from an older build
  StrCmp $RegSubkey "${UNINST_REG_KEY}" 0 skip_legacy_reg
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr"
    WriteRegStr HKCU "Software\Deskr" "InstallDir" "$INSTDIR"
  skip_legacy_reg:

  WriteRegStr HKCU "$RegSubkey" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "$RegSubkey" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "$RegSubkey" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "$RegSubkey" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "$RegSubkey" "DisplayIcon" "$INSTDIR\deskr.exe,0"
  WriteRegStr HKCU "$RegSubkey" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "$RegSubkey" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "$RegSubkey" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "$RegSubkey" "EstimatedSize" "$0"
  WriteRegDWORD HKCU "$RegSubkey" "NoModify" 1
  WriteRegDWORD HKCU "$RegSubkey" "NoRepair" 1
SectionEnd

Section "Create Desktop shortcut" SecDesktop
  StrCmp $SkipShortcuts "1" skip_desktop_lnk
  StrCmp $IsUpgrade "1" skip_desktop_lnk
    SetOutPath "$INSTDIR"
    IfFileExists "$INSTDIR\deskr-center.exe" 0 desk_fallback
      CreateShortcut "$DESKTOP\Deskr.lnk" "$INSTDIR\deskr-center.exe" "" "$INSTDIR\deskr.exe" 0
      Goto skip_desktop_lnk
    desk_fallback:
      CreateShortcut "$DESKTOP\Deskr.lnk" "$INSTDIR\deskr.exe" "--center" "$INSTDIR\deskr.exe" 0
  skip_desktop_lnk:
SectionEnd

Section "Start Deskr automatically when Windows starts" SecAutostart
  StrCmp $SkipShortcuts "1" skip_autostart
  StrCmp $IsUpgrade "1" 0 write_autostart
    ; During silent in-app upgrades, preserve the user's existing autostart preference.
    ReadRegStr $0 HKCU "${RUN_REG_KEY}" "Deskr"
    StrCmp $0 "" skip_autostart
    WriteRegStr HKCU "${RUN_REG_KEY}" "Deskr" '"$INSTDIR\deskr.exe" --host'
    Goto skip_autostart
  write_autostart:
    ; Match WindowsAutostartManager exactly so SettingsView and Task Manager stay 100% in sync
    DeleteRegValue HKCU "${RUN_REG_KEY}" "deskr"
    DeleteRegValue HKCU "${RUN_REG_KEY}" "Deskr"
    WriteRegStr HKCU "${RUN_REG_KEY}" "Deskr" '"$INSTDIR\deskr.exe" --host'
    DeleteRegValue HKCU "${APPROVED_REG_KEY}" "deskr"
    DeleteRegValue HKCU "${APPROVED_REG_KEY}" "Deskr"
    WriteRegBin HKCU "${APPROVED_REG_KEY}" "Deskr" 020000000000000000000000
  skip_autostart:
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "Core Deskr background engine, Control Center, themes, assets, Start Menu shortcuts, and uninstaller (required)."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Place a Deskr shortcut on your Windows Desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "Automatically launch the lightweight Deskr background engine when you sign in to Windows (synced with Task Manager and Deskr Settings)."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Var UnSkipShortcuts
Var UnRegSubkey

Function un.onInit
  ReadEnvStr $UnSkipShortcuts "DESKR_SKIP_SHORTCUTS"
  ReadEnvStr $UnRegSubkey "DESKR_REG_SUBKEY"
  StrCmp $UnRegSubkey "" 0 +2
    StrCpy $UnRegSubkey "${UNINST_REG_KEY}"
FunctionEnd

Section "Uninstall"
  ; Restore OS desktop defaults and stop background engine cleanly before removing files
  StrCmp $UnSkipShortcuts "1" un_skip_stop
  IfFileExists "$INSTDIR\deskr.exe" 0 un_skip_stop
    nsExec::ExecToStack '"$INSTDIR\deskr.exe" --restore-defaults'
    Pop $0
    Pop $1
    nsExec::ExecToStack '"$INSTDIR\deskr.exe" --shutdown'
    Pop $0
    Pop $1
    Sleep 500
  un_skip_stop:

  StrCmp $UnSkipShortcuts "1" un_skip_os_entries
    DeleteRegValue HKCU "${RUN_REG_KEY}" "Deskr"
    DeleteRegValue HKCU "${RUN_REG_KEY}" "deskr"
    DeleteRegValue HKCU "${APPROVED_REG_KEY}" "Deskr"
    DeleteRegValue HKCU "${APPROVED_REG_KEY}" "deskr"
    DeleteRegKey HKCU "Software\Classes\DesktopBackground\Shell\Deskr"
    DeleteRegKey HKCU "Software\deskr\ShellMenu"

    Delete "$DESKTOP\Deskr.lnk"
    Delete "$DESKTOP\deskr.lnk"

    Delete "$SMPROGRAMS\Deskr\Deskr.lnk"
    Delete "$SMPROGRAMS\Deskr\Deskr Restore Windows Defaults.lnk"
    Delete "$SMPROGRAMS\Deskr\Uninstall Deskr.lnk"
    RMDir "$SMPROGRAMS\Deskr"

    Delete "$SMPROGRAMS\deskr\deskr.lnk"
    Delete "$SMPROGRAMS\deskr\deskr Control Center.lnk"
    Delete "$SMPROGRAMS\deskr\deskr Restore Windows Defaults.lnk"
    Delete "$SMPROGRAMS\deskr\Uninstall deskr.lnk"
    RMDir "$SMPROGRAMS\deskr"
  un_skip_os_entries:

  Delete "$INSTDIR\locales\en.toml"
  Delete "$INSTDIR\locales\ar.toml"
  RMDir "$INSTDIR\locales"
  RMDir /r "$INSTDIR\assets"
  Delete "$INSTDIR\deskr.exe"
  Delete "$INSTDIR\deskr-center.exe"
  Delete "$INSTDIR\deskr_xaml_styler.dll"
  Delete "$INSTDIR\deskr_shell_menu.dll"
  Delete /REBOOTOK "$INSTDIR\*.old"
  Delete /REBOOTOK "$INSTDIR\*.old.*"
  Delete "$INSTDIR\LICENSE-MIT"
  Delete "$INSTDIR\LICENSE-APACHE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "$UnRegSubkey"
  StrCmp $UnRegSubkey "${UNINST_REG_KEY}" 0 un_done
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr"
    DeleteRegKey HKCU "Software\Deskr"
    DeleteRegKey HKCU "Software\deskr"
  un_done:
SectionEnd
