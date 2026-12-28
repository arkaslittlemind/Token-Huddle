; Token Huddle's additions to Tauri's NSIS installer. build/installer.nsh is
; the Electron original.

; Disconnect on uninstall: start the app once with --uninstall-cleanup so it
; removes its own Claude Code status line and its "Start with Windows" entry.
; Tauri runs this hook before it closes a running Token Huddle, so the hook
; closes it first: whoever cancels that prompt keeps the connection.
; Skipped when the uninstall is part of an upgrade, or every update would
; disconnect Claude Code. There are two ways to see that:
; - $UpdateMode is 1: the in-app updater (/UPDATE).
; - the uninstaller runs from $INSTDIR: a newer setup's "Uninstall before
;   installing" page starts it in place, without /UPDATE. Any other uninstall
;   runs from a copy in the temporary folder.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $EXEDIR != $INSTDIR
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
  ${EndIf}
!macroend

; The handover from 0.1.x, the Electron build. It has its own folder and
; uninstall entry, so the new app is installed completely before the old one is
; removed: whatever fails on the way, there is always an app that works.
; An update of the new app does it too when 0.1.x is still there, because its
; uninstaller failed the first time.
; A file that cannot be written stops the setup. By default a silent one skips it
; and goes on, here to the removal of the old app.
AllowSkipFiles off

; These names come from electron-builder; test/packaging.test.js checks them.
!define ELECTRON_GUID "03d69dd4-444d-501f-93fc-56f85b5301e8"
!define ELECTRON_EXE "Token Huddle.exe"
!define ELECTRON_UNINSTALLER "Uninstall Token Huddle.exe"
!define ELECTRON_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ELECTRON_GUID}"
!define LOGIN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

; The folder of the 0.1.x install, empty when there is nothing to hand over.
Var ElectronDir
; 1 when the desktop shortcut starts 0.1.x.
Var ElectronDesktopLink
; 1 while 0.1.x is open.
Var ElectronOpen

; Checks up to `times` times, twice a second. Windows refuses to open the file of
; a running program for writing.
!macro WaitForElectronToClose times
  StrCpy $ElectronOpen 1
  ${For} $1 1 ${times}
    ClearErrors
    FileOpen $2 "$ElectronDir\${ELECTRON_EXE}" a
    ${IfNot} ${Errors}
      FileClose $2
      StrCpy $ElectronOpen 0
      ${ExitFor}
    ${EndIf}
    Sleep 500
  ${Next}
!macroend

!macro ReplaceShortcut file
  CreateShortcut "${file}" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "${file}"
!macroend

; The setup has stopped. The updater of 0.1.x closed the app for it and shows no
; message, so without this the widget would just be gone. Uses only what NSIS
; itself has at this point: Tauri's names are defined after this file.
Function .onInstFailed
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--force-run" $1
  ${IfNot} ${Errors}
    ReadRegStr $0 HKCU "Software\${ELECTRON_GUID}" "InstallLocation"
    ${If} $0 != ""
    ${AndIf} ${FileExists} "$0\${ELECTRON_EXE}"
      SetOutPath $0
      Exec '"$0\${ELECTRON_EXE}"'
    ${EndIf}
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  StrCpy $ElectronDir ""
  ReadRegStr $0 HKCU "${ELECTRON_UNINSTKEY}" "UninstallString"
  ReadRegStr $1 HKCU "Software\${ELECTRON_GUID}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} $1 != ""
  ${AndIf} ${FileExists} "$1\${ELECTRON_EXE}"
  ${AndIf} ${FileExists} "$1\${ELECTRON_UNINSTALLER}"
    StrCpy $ElectronDir $1
  ${EndIf}

  ${If} $ElectronDir != ""
    ; The old uninstaller removes its whole folder, and the new app with it.
    StrLen $0 "$ElectronDir\"
    StrCpy $1 "$INSTDIR\" $0
    ${If} $1 == "$ElectronDir\"
      MessageBox MB_OK|MB_ICONSTOP "The older version of ${PRODUCTNAME} is in this folder, and this setup removes it. Run the setup again and choose another folder." /SD IDOK
      Abort
    ${EndIf}

    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$ElectronDir\${ELECTRON_EXE}"
    Pop $ElectronDesktopLink

    ; The updater of 0.1.x starts this setup with --updated /S --force-run.
    ${GetOptions} $InstallerArgs "--updated" $0
    ${IfNot} ${Errors}
      ; A silent setup creates a desktop shortcut, also for a user who removed it.
      ${If} $ElectronDesktopLink <> 1
        StrCpy $NoShortcutMode 1
      ${EndIf}
      ; The app closes itself after it has started the setup.
      !insertmacro WaitForElectronToClose 10
    ${Else}
      !insertmacro WaitForElectronToClose 1
    ${EndIf}
    ${If} $ElectronOpen = 1
      ${IfNot} ${Silent}
      ${AndIf} $PassiveMode <> 1
        MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "${PRODUCTNAME} is open. Select OK to close it and install the new version." IDOK +2
        Abort
      ${EndIf}
      ; Finds the processes by the path of the file, not by their name. Not
      ; Tauri's CheckIfAppIsRunning: with it the setup sometimes stopped in the
      ; handover check although all processes had ended. Whatever is still open
      ; after this is left to the old uninstaller.
      !insertmacro RestartManager_StartSession $RestartManagerSession
      ${If} $RestartManagerSession != ""
        !insertmacro RestartManager_RegisterFile $RestartManagerSession "$ElectronDir\${ELECTRON_EXE}"
        !insertmacro RestartManager_Shutdown $RestartManagerSession
        !insertmacro RestartManager_EndSession $RestartManagerSession
      ${EndIf}
      !insertmacro WaitForElectronToClose 10
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; An antivirus program can remove the new app right after the copy.
  ${If} $ElectronDir != ""
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ; Both builds use the same shortcut files. New ones, because the old ones
    ; name 0.1.x as the program that Windows starts for a click on an alert.
    ; Not with Tauri's functions, which do nothing in an update.
    ${If} $UpdateMode <> 1
    ${OrIf} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      !insertmacro ReplaceShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} $ElectronDesktopLink = 1
      !insertmacro ReplaceShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}

    ; "Start with Windows": the app counts as on only with exactly this text.
    ReadRegStr $0 HKCU "${LOGIN_KEY}" "${BUNDLEID}"
    ${If} $0 != ""
      WriteRegStr HKCU "${LOGIN_KEY}" "${BUNDLEID}" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
    ${EndIf}

    ; As electron-builder's own setup does it: from a copy, because the folder
    ; goes away, and with _?=, which makes ExecWait wait until it has finished.
    ; --updated keeps Claude Code connected. --keep-shortcuts keeps the
    ; shortcuts, which are the new ones by now. The last thing it removes is its
    ; uninstall entry; when a file is in use, it puts everything back.
    InitPluginsDir
    CopyFiles /SILENT "$ElectronDir\${ELECTRON_UNINSTALLER}" "$PLUGINSDIR\old-uninstaller.exe"
    ${For} $1 1 3
      ExecWait '"$PLUGINSDIR\old-uninstaller.exe" /S /currentuser --updated --keep-shortcuts _?=$ElectronDir'
      ReadRegStr $0 HKCU "${ELECTRON_UNINSTKEY}" "UninstallString"
      ${If} $0 == ""
        ${ExitFor}
      ${EndIf}
      Sleep 1000
    ${Next}
    ; An update says nothing: it would wait for the answer, and the next one
    ; tries again.
    ${If} $0 != ""
    ${AndIf} $UpdateMode <> 1
      MessageBox MB_OK|MB_ICONINFORMATION "${PRODUCTNAME} is installed, but the older version could not be removed. Restart Windows and run this setup again to remove it." /SD IDOK
    ${EndIf}

    ; Electron registers itself as that program and never removes the entry.
    StrCpy $0 0
    ${Do}
      EnumRegKey $1 HKCU "Software\Classes\CLSID" $0
      ${If} $1 == ""
        ${ExitDo}
      ${EndIf}
      ReadRegStr $2 HKCU "Software\Classes\CLSID\$1\LocalServer32" ""
      ${If} $2 == "$ElectronDir\${ELECTRON_EXE}"
        ClearErrors
        DeleteRegKey HKCU "Software\Classes\CLSID\$1"
        ${IfNot} ${Errors}
          ${Continue}
        ${EndIf}
      ${EndIf}
      IntOp $0 $0 + 1
    ${Loop}
  ${EndIf}

  ; The updater of 0.1.x asks for a restart of the app this way; Tauri's is /R.
  ${GetOptions} $InstallerArgs "--force-run" $0
  ${IfNot} ${Errors}
    Call RunMainBinary
  ${EndIf}
!macroend
