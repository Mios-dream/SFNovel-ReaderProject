; 仅在卸载时清理应用自行写入的开机启动项；覆盖升级（$UpdateMode == 1）期间予以保留。
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SF Novel Flow"
  ${EndIf}
!macroend
