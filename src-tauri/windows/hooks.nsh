; Désinstallation propre de Sola OS.
; Avant de supprimer les fichiers : on demande à Sola OS de se fermer correctement (« --quit »),
; ce qui rend la barre des tâches Windows et libère la place réservée en haut et en bas de l'écran.
; S'il ne tournait pas, « --quit » répare simplement la barre des tâches s'il l'avait laissée cachée.
; Enfin, on retire le lancement automatique avec Windows.

; Mise à jour : la barre des tâches de Sola est un programme à part, il faut la fermer avant de la remplacer.
!macro NSIS_HOOK_PREINSTALL
  IfFileExists "$INSTDIR\sola-bar.exe" 0 +2
  ExecWait '"$INSTDIR\sola-bar.exe" --quit'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
  IfFileExists "$INSTDIR\sola-bar.exe" 0 +2
  ExecWait '"$INSTDIR\sola-bar.exe" --quit'
  Sleep 1000
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
!macroend
