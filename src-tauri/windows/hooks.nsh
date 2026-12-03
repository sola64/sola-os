; Désinstallation propre de Sola OS.
; Avant de supprimer les fichiers : on demande à Sola OS de se fermer correctement (« --quit »),
; ce qui rend la barre des tâches Windows et libère la place réservée en haut et en bas de l'écran.
; S'il ne tournait pas, « --quit » répare simplement la barre des tâches s'il l'avait laissée cachée.
; Enfin, on retire le lancement automatique avec Windows.

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
  Sleep 1000
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
!macroend
