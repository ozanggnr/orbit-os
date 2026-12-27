; Orbit OS installer hooks (M11, ADR-0033; UI-8b, ADR-0039). Included by the Tauri NSIS template.
;
; Install: per user, no administrator rights. The finish page has one extra box, "Start Orbit OS when I sign in",
; CHECKED by default (UI-8b: Orbit is meant to be the desktop; the owner can untick it, and the first-run screen
; asks again before anything else changes). It replaces the template's "create desktop shortcut" box, which uses the same slot. A silent (/S) or
; passive (update) install never shows the finish page, so it can never turn autostart on. When the box is
; ticked the installer only leaves an empty marker file; the app turns the marker into its own `autostart`
; setting at the next start and writes the Run entry itself (release builds only).
;
; Uninstall: `orbit-os.exe --cleanup` removes the Run entry and the Google token in Credential Manager (no
; window, no network) and puts the Windows taskbar back to the state it had before Orbit hid it. It is skipped while an update replaces the old version ($UpdateMode = 1), so an update never
; signs the owner out or turns autostart off. The template's own "Delete the application data" box, unchecked by
; default, decides whether the database, logs and backups are removed.

Function OrbitOsWantsAutostart
  CreateDirectory "$APPDATA\${BUNDLEID}"
  FileOpen $0 "$APPDATA\${BUNDLEID}\installer-autostart" w
  FileClose $0
FunctionEnd

!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_SHOWREADME_TEXT
  !undef MUI_FINISHPAGE_SHOWREADME_FUNCTION
  !define MUI_FINISHPAGE_SHOWREADME_TEXT "Start Orbit OS when I sign in"
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION OrbitOsWantsAutostart
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ; Ignore the result: the uninstall must not fail because of it.
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --cleanup' $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$APPDATA\${BUNDLEID}\installer-autostart"
!macroend
