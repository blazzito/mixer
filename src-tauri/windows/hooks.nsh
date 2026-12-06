; Hooks del instalador NSIS de Mixer.
; Al desinstalar se borra la clave de "Iniciar con Windows" que crea el
; plugin autostart (valor "Mixer" en HKCU\...\Run), para no dejarla huérfana.

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Mixer"
!macroend
