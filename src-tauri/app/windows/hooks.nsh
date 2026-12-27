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
