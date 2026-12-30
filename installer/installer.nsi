; Awesome Valorant's installer: for this user only, no administrator. makensis /DVERSION=1.2.3 /DEXE=... /DOUT=...
; Understands what electron-builder's installers do, so the app's updater can start it the same way:
;   /S  no questions    --updated  this is an update    --force-run  start the app afterwards
Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!ifdef SEXYVAL
  ; SexyVal 4 takes the place of the Electron app: the same folder and shortcuts, but data of its own beside the old.
  !define NAME "SexyVal"
  !define FILE "SexyVal.exe"
  !define DATA "SexyVal 4"
  !define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SexyVal4"
  ; What electron-builder calls appId com.sexyval.app.
  !define OLD "77099947-dcbe-5780-abd4-b1163651ee3a"
!else
  !define NAME "Awesome Valorant"
  !define FILE "awesome-valorant.exe"
  !define DATA "Awesome Valorant"
  !define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AwesomeValorant"
!endif
Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey FileDescription "${NAME} Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "Not affiliated with Riot Games."

!define MUI_ICON "..\crates\app\windows\app.ico"
!define MUI_UNICON "..\crates\app\windows\app.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${FILE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updated
Var ForceRun

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs 64-bit Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--updated" $1
  ${IfNot} ${Errors}
    StrCpy $Updated 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "--force-run" $1
  ${IfNot} ${Errors}
    StrCpy $ForceRun 1
  ${EndIf}
FunctionEnd

; The app has just been told to end, or the user still has it open. A file that is in use can't be replaced: up to
; twenty seconds, then it is said. Nothing is ended by force.
!macro WaitForApp UN
Function ${UN}WaitForApp
  StrCpy $R0 0
  again:
    IfFileExists "$INSTDIR\${FILE}" 0 free
    ClearErrors
    FileOpen $R1 "$INSTDIR\${FILE}" a
    IfErrors busy
    FileClose $R1
    Goto free
  busy:
    Sleep 500
    IntOp $R0 $R0 + 1
    IntCmp $R0 40 0 again
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is still running. Quit it from its icon beside the clock, then try again." /SD IDCANCEL IDRETRY once_more
    Abort
  once_more:
    StrCpy $R0 0
    Goto again
  free:
FunctionEnd
!macroend
!insertmacro WaitForApp ""
!insertmacro WaitForApp "un."

!ifdef SEXYVAL
; SexyVal 1 to 3. Its own uninstaller runs without "--updated", so it puts back what Stretch and Boost changed on this PC
; first. Silent, it keeps the user's data.
Function RemoveOld
  ReadRegStr $R5 HKCU "Software\${OLD}" "InstallLocation"
  StrCmp $R5 "" gone
  IfFileExists "$R5\Uninstall SexyVal.exe" 0 gone
  StrCpy $R0 0
  ; It was told to end a moment ago, and Electron takes its time.
  busy:
    ClearErrors
    FileOpen $R1 "$R5\SexyVal.exe" a
    IfErrors 0 free
    IfFileExists "$R5\SexyVal.exe" 0 clear
    Sleep 500
    IntOp $R0 $R0 + 1
    IntCmp $R0 60 0 busy
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "SexyVal is still running. Quit it from its icon beside the clock, then try again." /SD IDCANCEL IDRETRY busy_again
    Abort
  busy_again:
    StrCpy $R0 0
    Goto busy
  free:
    FileClose $R1
  clear:
  CopyFiles /SILENT "$R5\Uninstall SexyVal.exe" "$PLUGINSDIR\old.exe"
  ; With _? it stays the process we wait for, instead of starting a copy of itself.
  ExecWait '"$PLUGINSDIR\old.exe" /currentuser /S _?=$R5'
  Delete "$R5\Uninstall SexyVal.exe"
  RMDir "$R5"
  IfFileExists "$R5\resources\app.asar" 0 gone
    MessageBox MB_OK|MB_ICONSTOP "The old SexyVal couldn't be removed, so nothing was changed. Uninstall it in Windows' settings, then start this again. Your data stays." /SD IDOK
    Abort
  gone:
FunctionEnd
!endif

Section
  InitPluginsDir
!ifdef SEXYVAL
  ; The new one is whole on the disk before the old one goes.
  SetOutPath "$PLUGINSDIR"
  File "/oname=new.exe" "${EXE}"
  IfErrors 0 +2
    Abort "There wasn't enough room. Nothing was changed."
  Call RemoveOld
!endif
  Call WaitForApp
  SetOutPath "$INSTDIR"
  ; Beside the old one first: a full disk must not leave half a program.
  File "/oname=${FILE}.new" "${EXE}"
  IfErrors 0 +3
    Delete "$INSTDIR\${FILE}.new"
    Abort "There wasn't enough room, or the folder can't be written. Nothing was changed."
  Delete "$INSTDIR\${FILE}"
  Rename "$INSTDIR\${FILE}.new" "$INSTDIR\${FILE}"
  File "/oname=THIRD_PARTY.md" "..\THIRD_PARTY.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${FILE}"
!ifdef SEXYVAL
  ; An update from the old app took its desktop shortcut away; a later one leaves the desktop alone.
  ReadRegStr $R6 HKCU "${KEY}" "DisplayVersion"
  ${If} $R6 == ""
    StrCpy $Updated 0
  ${EndIf}
!endif
  ${If} $Updated != 1
    CreateShortCut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${FILE}"
  ${EndIf}
  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${FILE}"
  WriteRegStr HKCU "${KEY}" "Publisher" "yoshik08"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Function .onInstSuccess
  ${If} ${Silent}
  ${AndIf} $ForceRun == 1
    Exec '"$INSTDIR\${FILE}"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.WaitForApp
  ; Stretch, Boost and the start with Windows go back first; it needs the program for that.
  ExecWait '"$INSTDIR\${FILE}" --av-uninstall'
  Delete "$INSTDIR\${FILE}"
  Delete "$INSTDIR\THIRD_PARTY.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${KEY}"
  ; The default, and every silent uninstall, keeps the data.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your ${NAME} data?$\r$\n$\r$\nThis removes your settings, saved accounts, store history, purchases and the vault (backups).$\r$\n$\r$\nChoose No to keep them; installing again brings everything back." /SD IDNO IDNO keep
    RMDir /r "$APPDATA\${DATA}"
    RMDir /r "$LOCALAPPDATA\${DATA}"
  keep:
SectionEnd
