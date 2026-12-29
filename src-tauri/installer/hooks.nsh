; RecovMe up to 0.3.3 came with Google's adb for Android phones. An update installs
; over the old version, so the folder it no longer has is taken away here.
!macro NSIS_HOOK_POSTINSTALL
  RMDir /r "$INSTDIR\resources\engines\adb"
!macroend
