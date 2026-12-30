; RecovMe up to 0.3.3 came with Google's adb for Android phones. An update installs
; over the old version, so the folder it no longer has is taken away here. That adb
; may still run in the background, and Windows doesn't delete a running program:
; it is asked to stop first. Only that copy is called, never another adb by name.
!macro NSIS_HOOK_POSTINSTALL
  ${If} ${FileExists} "$INSTDIR\resources\engines\adb\adb.exe"
    nsExec::Exec /TIMEOUT=5000 '"$INSTDIR\resources\engines\adb\adb.exe" kill-server'
    Pop $0
    Sleep 1000
  ${EndIf}
  RMDir /r "$INSTDIR\resources\engines\adb"
!macroend
