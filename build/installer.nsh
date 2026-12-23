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
!macroend

!macro customUnInstall
  DeleteRegValue HKCU "Software\RegisteredApplications" "Facet"
  DeleteRegKey HKCU "Software\Facet"
!macroend
