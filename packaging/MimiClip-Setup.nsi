Unicode True
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\MimiClip"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
Name "MimiClip"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\MimiClip"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
SetDatablockOptimize on
ManifestDPIAware true
BrandingText "MimiClip   /   Windows x64   /   v${VERSION}"
VIProductVersion "${NUMBERS}.0"
VIAddVersionKey "ProductName" "MimiClip"
VIAddVersionKey "CompanyName" "Mimiasfff"
VIAddVersionKey "FileDescription" "MimiClip Setup for Windows x64"
VIAddVersionKey "FileVersion" "${NUMBERS}.0"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MimiClip contributors, GPL-3.0-or-later"
!define MUI_ICON "mimiclip.ico"
!define MUI_UNICON "mimiclip.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Set up MimiClip"
!define MUI_WELCOMEPAGE_TEXT "Install the Windows x64 build for your account. Setup adds MimiClip to the Start menu.$\r$\n$\r$\nSave any replay you want to keep and quit earlier copies of MimiClip before continuing.$\r$\n$\r$\nOn first launch, replay automatically captures your primary display, app audio and default microphone. You can change these settings in the app."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "MimiClip is installed"
!define MUI_FINISHPAGE_TEXT "Open MimiClip from the Start menu. Press Alt+F10 to save a replay or Alt+Shift+F10 to toggle recording.$\r$\n$\r$\nThe first launch starts screen and audio capture with the default settings."
!define MUI_FINISHPAGE_RUN "$INSTDIR\MimiClip.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch MimiClip"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create a desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopLink
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Remove MimiClip from this account? Your saved clips, exports and settings will stay on this PC. Save any pending replay and quit MimiClip before continuing."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "This build needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  StrCmp $0 "" +2
    StrCpy $INSTDIR $0
FunctionEnd

Function un.onInit
  SetRegView 64
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  StrCmp $0 $INSTDIR +3
    MessageBox MB_OK|MB_ICONSTOP "Use Installed apps in Windows to remove this copy of MimiClip." /SD IDOK
    Abort
FunctionEnd

Function DesktopLink
  SetOutPath "$INSTDIR"
  IfFileExists "$DESKTOP\MimiClip.lnk" done
  ClearErrors
  CreateShortCut "$DESKTOP\MimiClip.lnk" "$INSTDIR\MimiClip.exe"
  IfFileExists "$DESKTOP\MimiClip.lnk" 0 done
  WriteRegDWORD HKCU "${ARP}" "DesktopShortcut" 1
  done:
FunctionEnd

!macro CheckClosed FileName
  ${If} ${FileExists} "$INSTDIR\${FileName}"
    ${Do}
      System::Call 'kernel32::CreateFileW(w "$INSTDIR\${FileName}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r1'
      ${If} $1 != -1
        System::Call 'kernel32::CloseHandle(p r1)'
        ${ExitDo}
      ${EndIf}
      ${If} $2 > 0
        IntOp $2 $2 - 1
        Sleep 250
        ${Continue}
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Setup cannot update ${FileName}. Save your replay and choose Quit in MimiClip, then retry. If its window is closed, right-click its icon by the clock to find Quit." /SD IDCANCEL IDRETRY +3
      SetErrorLevel 5
      Abort
    ${Loop}
  ${EndIf}
!macroend
!macro CheckApps
  StrCpy $2 12
  ${If} ${Silent}
    StrCpy $2 240
  ${EndIf}
  !insertmacro CheckClosed "MimiClip.exe"
  !insertmacro CheckClosed "ffmpeg.exe"
  !insertmacro CheckClosed "ffmpeg-nvenc.exe"
  !insertmacro CheckClosed "ffprobe.exe"
!macroend

Section "MimiClip"
  SetShellVarContext current
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  ${If} $0 == ""
  ${AndIf} ${FileExists} "$INSTDIR\*.*"
    MessageBox MB_OK|MB_ICONSTOP "The installation folder is already in use. Move the existing folder before installing MimiClip.$\r$\n$INSTDIR" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro CheckApps
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\MimiClip.exe"
  File "${PAYLOAD}\ffmpeg.exe"
  File "${PAYLOAD}\ffprobe.exe"
  File "${PAYLOAD}\ffmpeg-nvenc.exe"
  File "${PAYLOAD}\WINDOWS.md"
  File "${PAYLOAD}\MimiClip-Quick-Start.txt"
  SetOutPath "$INSTDIR\Licenses"
  File "${PAYLOAD}\Licenses\*.*"
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\Licenses\MimiClip-Source-6cdecd6.zip"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfFileExists "$SMPROGRAMS\MimiClip.lnk" skipLink
  ClearErrors
  CreateShortcut "$SMPROGRAMS\MimiClip.lnk" "$INSTDIR\MimiClip.exe"
  IfFileExists "$SMPROGRAMS\MimiClip.lnk" 0 skipLink
  WriteRegDWORD HKCU "${ARP}" "StartShortcut" 1
  skipLink:
  WriteRegStr HKCU "${ARP}" "DisplayName" "MimiClip (Windows x64)"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "Publisher" "Mimiasfff"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\MimiClip.exe,0"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  WriteRegDWORD HKCU "${ARP}" "EstimatedSize" ${SIZE_KB}
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  !insertmacro CheckApps
  ReadRegStr $0 HKCU "${RUNKEY}" "MimiClip"
  ${If} $0 == '"$INSTDIR\MimiClip.exe"'
  ${OrIf} $0 == '"$INSTDIR\MimiClip.exe" --background'
    DeleteRegValue HKCU "${RUNKEY}" "MimiClip"
  ${EndIf}
  ReadRegDWORD $0 HKCU "${ARP}" "DesktopShortcut"
  ${If} $0 == 1
    Delete "$DESKTOP\MimiClip.lnk"
  ${EndIf}
  ReadRegDWORD $0 HKCU "${ARP}" "StartShortcut"
  ${If} $0 == 1
    Delete "$SMPROGRAMS\MimiClip.lnk"
  ${EndIf}
  Delete "$INSTDIR\MimiClip.exe"
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\ffprobe.exe"
  Delete "$INSTDIR\ffmpeg-nvenc.exe"
  Delete "$INSTDIR\WINDOWS.md"
  Delete "$INSTDIR\MimiClip-Quick-Start.txt"
  Delete "$INSTDIR\Licenses\FFmpeg-LICENSE"
  Delete "$INSTDIR\Licenses\FFmpeg-README.txt"
  Delete "$INSTDIR\Licenses\FFmpeg-NVENC-LICENSE"
  Delete "$INSTDIR\Licenses\FFmpeg-NVENC-README.txt"
  Delete "$INSTDIR\Licenses\Inter-OFL.txt"
  Delete "$INSTDIR\Licenses\JetBrainsMono-OFL.txt"
  Delete "$INSTDIR\Licenses\LICENSE"
  Delete "$INSTDIR\Licenses\MimiClip-Source.zip"
  RMDir "$INSTDIR\Licenses"
  Delete "$INSTDIR\Uninstall.exe"
  DeleteRegKey HKCU "${ARP}"
  RMDir "$INSTDIR"
SectionEnd
