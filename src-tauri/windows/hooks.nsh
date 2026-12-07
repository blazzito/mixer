; Hooks del instalador NSIS de Mixer.
; Al desinstalar se borra el valor "Mixer" de "Iniciar con Windows"
; (HKCU\...\Run y su estado en StartupApproved), para no dejarlo huérfano.
; En una actualización ($UpdateMode = 1, la que lanza "Buscar
; actualizaciones…") no se toca: el usuario conserva su elección.
;
; Mejorar voz: si sigue puesto en algún micrófono, al desinstalar (no al
; actualizar) se quita con su ayudante, que pide permiso de administrador:
; deja los micrófonos como estaban y borra la DLL de Program Files y los
; ajustes. Si no se da el permiso, se avisa de que sigue instalado.
;
; El ayudante que se ejecuta como administrador es una copia que lleva el
; propio desinstalador (en su carpeta temporal), no el de la carpeta de
; Mixer: esa la puede cambiar cualquier programa del usuario. TAURIDIR
; (la carpeta de tauri.conf.json) lo define Tauri.

; $R0 = un micrófono con Mejorar voz puesto, o "" si no hay ninguno.
!macro MIXER_VOZ_PUESTO
  SetRegView 64
  ClearErrors
  EnumRegKey $R0 HKLM "SOFTWARE\Mixer\Voz\Respaldo" 0
  ${If} ${Errors}
    StrCpy $R0 ""
  ${EndIf}
  SetRegView lastused
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Mixer"

    !insertmacro MIXER_VOZ_PUESTO
    ${If} $R0 != ""
      InitPluginsDir
      File "/oname=$PLUGINSDIR\mixer-voz-setup.exe" "${TAURIDIR}\..\voz\target\release\mixer-voz-setup.exe"
      ExecShellWait "runas" "$PLUGINSDIR\mixer-voz-setup.exe" "quitar-todo" SW_HIDE
      Delete "$PLUGINSDIR\mixer-voz-setup.exe"
      !insertmacro MIXER_VOZ_PUESTO
      ${If} $R0 != ""
      ${AndIfNot} ${Silent}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Mejorar voz sigue puesto en tus micrófonos. Para quitarlo, vuelve a instalar Mixer y usa $\"Quitar de este micrófono$\" en sus ajustes."
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
