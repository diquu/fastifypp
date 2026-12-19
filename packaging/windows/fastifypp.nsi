; fastify++ Windows installer for NSIS 3.11
;
; Build from the repository root after `packaging\windows\build-release.ps1`
; (or `cargo build --release` with the remap flags documented there):
;   makensis /DVERSION=0.1.1 packaging\windows\fastifypp.nsi
;
; Produces dist\fastifypp-v<version>-x86_64-pc-windows-msvc-setup.exe.
; The install is per-user (no UAC): %LOCALAPPDATA%\Programs\fastify++\
; with unins000.exe, so the built-in updater recognizes the installation.

Unicode true
ManifestDPIAware true

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrStr

!ifndef VERSION
  !define VERSION "0.1.1"
!endif

!define APP_NAME "fastify++"
!define APP_EXE "fastifypp.exe"
!define APP_ICON "fastify++.ico"
!define APP_URL "https://github.com/diquu/fastifypp"
!define APP_RELEASES "https://github.com/diquu/fastifypp/releases"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\fastifypp"
!define APP_KEY "Software\fastifypp"
!define APP_PATHS_KEY "Software\Microsoft\Windows\CurrentVersion\App Paths\fastifypp.exe"

Name "${APP_NAME} ${VERSION}"
OutFile "..\..\dist\fastifypp-v${VERSION}-x86_64-pc-windows-msvc-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}.0"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=1033 "CompanyName" "${APP_NAME} contributors"
VIAddVersionKey /LANG=1033 "LegalCopyright" "MIT License"

; Remember the installer language for the uninstaller.
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${APP_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"

!define MUI_ABORTWARNING
!define MUI_ICON "spotifast.ico"
!define MUI_UNICON "spotifast.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(RUN_APP)"
!define MUI_FINISHPAGE_LINK "$(LINK_GITHUB)"
!define MUI_FINISHPAGE_LINK_LOCATION "${APP_URL}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "$(MUILicense)"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

LangString RUN_APP ${LANG_ENGLISH} "Run ${APP_NAME}"
LangString RUN_APP ${LANG_SPANISH} "Ejecutar ${APP_NAME}"
LangString LINK_GITHUB ${LANG_ENGLISH} "${APP_NAME} on GitHub"
LangString LINK_GITHUB ${LANG_SPANISH} "${APP_NAME} en GitHub"
LangString CLOSE_RUNNING ${LANG_ENGLISH} "${APP_NAME} is running. Setup will close it to finish. Continue?"
LangString CLOSE_RUNNING ${LANG_SPANISH} "${APP_NAME} esta en ejecucion. El instalador lo cerrara para terminar. Continuar?"
LicenseLangString MUILicense ${LANG_ENGLISH} "..\..\LICENSE"
LicenseLangString MUILicense ${LANG_SPANISH} "..\..\LICENSE"

!insertmacro MUI_RESERVEFILE_LANGDLL

Function .onInit
  ; fastframe-update starts a setup program with Inno Setup's silent flags
  ; (/VERYSILENT /DIR=...). Accept them so an update installs in place with
  ; no page or question, into the folder the running copy uses.
  ${GetParameters} $R0
  ${StrStr} $R1 $R0 "/VERYSILENT"
  StrCmp $R1 "" 0 silent_update
  ${StrStr} $R1 $R0 "/S"
  StrCmp $R1 "" 0 silent_update
  !insertmacro MUI_LANGDLL_DISPLAY
  goto parse_directory
silent_update:
  SetSilent silent
parse_directory:
  ${GetOptions} "$R0" "/DIR=" $R1
  StrCmp $R1 "" init_done
  StrCpy $INSTDIR $R1
init_done:
FunctionEnd

Function CloseRunningApp
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq fastifypp.exe" /NH | find /I "fastifypp.exe"'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 close_running_done
  IfSilent close_running_close
  MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(CLOSE_RUNNING)" /SD IDOK IDOK close_running_close IDCANCEL close_running_cancel
close_running_cancel:
  Abort
close_running_close:
  nsExec::Exec 'taskkill /IM fastifypp.exe /F'
  Pop $0
  Sleep 600
close_running_done:
FunctionEnd

Function .onInstSuccess
  !insertmacro MUI_LANGDLL_SAVELANGUAGE
FunctionEnd

Section "fastify++" SecMain
  SectionIn RO
  Call CloseRunningApp
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "..\..\target\release\fastifypp.exe"
  File /oname=${APP_ICON} "spotifast.ico"
  File /oname=LICENSE "..\..\LICENSE"
  File /oname=README.md "..\..\README.md"
  FileOpen $0 "$INSTDIR\fastifypp-installer.txt" w
  FileWrite $0 "fastifypp-installer-v1"
  FileClose $0
  WriteUninstaller "$INSTDIR\unins000.exe"

  CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_ICON}" 0 SW_SHOWNORMAL "" "${APP_NAME} - native Spotify client with liquid glass and karaoke lyrics"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_ICON}" 0 SW_SHOWNORMAL "" "${APP_NAME} - native Spotify client with liquid glass and karaoke lyrics"

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_PATHS_KEY}" "" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${APP_PATHS_KEY}" "Path" "$INSTDIR"

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_NAME} contributors"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\unins000.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\unins000.exe" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLUpdateInfo" "${APP_RELEASES}"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
  nsExec::Exec 'ie4uinit.exe -ClearIconCache'
  Pop $0
  nsExec::Exec 'ie4uinit.exe -show'
  Pop $0
SectionEnd

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Function un.CloseRunningApp
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq fastifypp.exe" /NH | find /I "fastifypp.exe"'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 un_close_running_done
  MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(CLOSE_RUNNING)" /SD IDOK IDOK un_close_running_close IDCANCEL un_close_running_cancel
un_close_running_cancel:
  Abort
un_close_running_close:
  nsExec::Exec 'taskkill /IM fastifypp.exe /F'
  Pop $0
  Sleep 600
un_close_running_done:
FunctionEnd

Section "Uninstall"
  Call un.CloseRunningApp
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${APP_ICON}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\fastifypp-installer.txt"
  Delete "$INSTDIR\unins000.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$DESKTOP\${APP_NAME}.lnk"

  DeleteRegKey HKCU "${APP_PATHS_KEY}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"

  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
  nsExec::Exec 'ie4uinit.exe -ClearIconCache'
  Pop $0
  nsExec::Exec 'ie4uinit.exe -show'
  Pop $0
SectionEnd
