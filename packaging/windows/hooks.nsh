; Ganchos del instalador NSIS de Tauri: instala TestLock como servicio de Windows.
; El agente se copia junto a la app como «testlock-agent.exe» (externalBin).

!macro NSIS_HOOK_PREINSTALL
  ; Parar el servicio para poder sustituir el ejecutable al actualizar.
  nsExec::Exec 'sc.exe stop TestLockAgent'
  Sleep 1500
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec 'sc.exe stop TestLockAgent'
  nsExec::Exec 'sc.exe delete TestLockAgent'
  Sleep 500
  nsExec::ExecToLog 'sc.exe create TestLockAgent binPath= "\"$INSTDIR\testlock-agent.exe\" service" start= auto DisplayName= "TestLock"'
  nsExec::ExecToLog 'sc.exe description TestLockAgent "Servicio de TestLock para exámenes"'
  nsExec::ExecToLog 'sc.exe failure TestLockAgent reset= 60 actions= restart/2000/restart/2000/restart/5000'
  nsExec::ExecToLog 'sc.exe start TestLockAgent'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'sc.exe stop TestLockAgent'
  Sleep 1500
  nsExec::Exec '"$INSTDIR\testlock-agent.exe" unlock'
  nsExec::Exec 'sc.exe delete TestLockAgent'
!macroend
