; Eski adla (3D Craftora) kurulu kopyayı kaldırır. /UPDATE: Gezgin ayarları korunur, yeni sürüm ilk açılışta üstlenir.
!macro NSIS_HOOK_PREINSTALL
  Push $R0
  ReadRegStr $R0 HKCU "Software\bytek3d\3D Craftora" ""
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\uninstall.exe"
    ExecWait '"$R0\uninstall.exe" /S /UPDATE _?=$R0'
    ; kaldırma başarısızsa (dosya kilitli) eski kopyanın kaydı ve kısayolu kalır
    ${IfNot} ${FileExists} "$R0\craft3d.exe"
      Delete "$R0\uninstall.exe"
      RMDir "$R0"
      Delete "$SMPROGRAMS\3D Craftora.lnk"
      Delete "$DESKTOP\3D Craftora.lnk"
      DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\3D Craftora"
      DeleteRegKey HKCU "Software\bytek3d\3D Craftora"
    ${EndIf}
  ${EndIf}
  Pop $R0
!macroend

; Kaldırırken Gezgin kayıtlarını temizler ve önizleme ajanını kapatır. Güncellemede ayarlar korunur.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
  ${EndIf}
!macroend
