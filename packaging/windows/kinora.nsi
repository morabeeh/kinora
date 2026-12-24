; Kinora — Windows installer (NSIS 3, Unicode). Built in CI:
;   makensis /DVERSION=0.1.0 /DSTAGE=<folder with kinora.exe and its DLLs> /DOUT=<setup.exe> kinora.nsi
; Per-machine install into Program Files (asks for admin). Registers Kinora for its file
; types under HKLM *without* taking over any default (the user picks it in Settings →
; Default apps, which the app's "Set Kinora as default viewer…" button opens), adds a
; Start-menu entry and an uninstaller. Silent: setup.exe /S ; uninstall: uninstall.exe /S
Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel admin
!include "MUI2.nsh"
!include "x64.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!define APP "Kinora"
!define PROGID "Kinora.Media"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP} ${VERSION}"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\${APP}"
InstallDirRegKey HKLM "Software\${APP}" "InstallDir"
BrandingText "${APP} ${VERSION}"

!define MUI_ICON "kinora.ico"
!define MUI_UNICON "kinora.ico"
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; One extension: "Open with" list + Capabilities entry (never the default).
!macro Assoc EXT
  WriteRegStr HKLM "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
  WriteRegStr HKLM "Software\${APP}\Capabilities\FileAssociations" ".${EXT}" "${PROGID}"
!macroend
!macro Unassoc EXT
  DeleteRegValue HKLM "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
!macroend
!include "extensions.nsh"

Section "Install"
  SetRegView 64
  ; Per-machine install: the Start-menu entry goes to All Users, not the installer's user.
  SetShellVarContext all
  SetOutPath "$INSTDIR"
  File /r "${STAGE}\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\kinora.exe"

  WriteRegStr HKLM "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\Classes\${PROGID}" "" "Kinora photo or video"
  WriteRegStr HKLM "Software\Classes\${PROGID}\DefaultIcon" "" '"$INSTDIR\kinora.exe",0'
  WriteRegStr HKLM "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\kinora.exe" "%1"'
  WriteRegStr HKLM "Software\Classes\Applications\kinora.exe\shell\open\command" "" '"$INSTDIR\kinora.exe" "%1"'
  WriteRegStr HKLM "Software\${APP}\Capabilities" "ApplicationName" "${APP}"
  WriteRegStr HKLM "Software\${APP}\Capabilities" "ApplicationDescription" "A fast, private photo and video viewer"
  WriteRegStr HKLM "Software\RegisteredApplications" "${APP}" "Software\${APP}\Capabilities"
  !insertmacro AssocAll

  WriteRegStr HKLM "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINST_KEY}" "Publisher" "The Kinora contributors"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayIcon" '"$INSTDIR\kinora.exe",0'
  WriteRegStr HKLM "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKLM "${UNINST_KEY}" "URLInfoAbout" "https://github.com/morabeeh/kinora"
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoRepair" 1
  ; Tell Explorer that associations changed (SHChangeNotify SHCNE_ASSOCCHANGED).
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext all
  !insertmacro UnassocAll
  DeleteRegKey HKLM "Software\Classes\${PROGID}"
  DeleteRegKey HKLM "Software\Classes\Applications\kinora.exe"
  DeleteRegValue HKLM "Software\RegisteredApplications" "${APP}"
  DeleteRegKey HKLM "Software\${APP}"
  DeleteRegKey HKLM "${UNINST_KEY}"
  Delete "$SMPROGRAMS\${APP}.lnk"
  RMDir /r "$INSTDIR"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
