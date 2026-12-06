; Hooks del instalador NSIS de Mixer.
; Al desinstalar se borra el valor "Mixer" de "Iniciar con Windows"
; (HKCU\...\Run y su estado en StartupApproved), para no dejarlo huérfano.
; En una actualización ($UpdateMode = 1, la que lanza "Buscar
; actualizaciones…") no se toca: el usuario conserva su elección.

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Mixer"
  ${EndIf}
!macroend
