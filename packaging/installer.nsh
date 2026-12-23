; Lists Facet under Windows Settings > Default apps, so it can be chosen for every model format at once.
!macro customInstall
  WriteRegStr HKCU "Software\Facet\Capabilities" "ApplicationName" "Facet"
  WriteRegStr HKCU "Software\Facet\Capabilities" "ApplicationDescription" "Fast 3D model viewer with visual git diff"
  WriteRegStr HKCU "Software\Facet\Capabilities" "ApplicationIcon" "$INSTDIR\Facet.exe,0"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".stl" "Facet.stl"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".obj" "Facet.obj"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".glb" "Facet.glb"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".gltf" "Facet.gltf"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".ply" "Facet.ply"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".3mf" "Facet.3mf"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".fbx" "Facet.fbx"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".dae" "Facet.dae"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".off" "Facet.off"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".3ds" "Facet.3ds"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".amf" "Facet.amf"
  WriteRegStr HKCU "Software\Facet\Capabilities\FileAssociations" ".wrl" "Facet.wrl"
  WriteRegStr HKCU "Software\RegisteredApplications" "Facet" "Software\Facet\Capabilities"
  ; Quote the program path, so user names with spaces work.
  WriteRegStr HKCU "Software\Classes\Facet.stl\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.obj\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.glb\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.gltf\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.ply\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.3mf\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.fbx\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.dae\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.off\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.3ds\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.amf\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Facet.wrl\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
!macroend

!macro customUnInstall
  DeleteRegValue HKCU "Software\RegisteredApplications" "Facet"
  DeleteRegKey HKCU "Software\Facet"
!macroend

; A viewer has nothing unsaved, so an update just closes it.
!macro customCheckAppRunning
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM "${APP_EXECUTABLE_FILENAME}"'
  Pop $R0
  ${If} $R0 == 0
    Sleep 800
  ${EndIf}
!macroend
