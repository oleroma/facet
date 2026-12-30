; Makes the installer: makensis -DVERSION=0.1.7 -DAPP=<Facet.exe> -DOUT=<installer> facet.nsi
; It installs for the person alone, asks nothing, and replaces an installed Facet, also one from before Rune:
; those came from electron-builder, whose names in the registry and on disk are kept.
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include FileFunc.nsh
!include LogicLib.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

!define ID "dev.facet.viewer"
; electron-builder makes this from the ID.
!define KEY "5ac81c16-9b8f-54d8-8800-9ce168539bbe"
!define PLACE "Software\${KEY}"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${KEY}"
!define ABOUT "Shows 3D models beside their git history"
!define CAPABILITIES "Software\Facet\Capabilities"
!define REMOVER "Uninstall Facet.exe"

Name "Facet"
OutFile "${OUT}"
Icon "icon.ico"
UninstallIcon "icon.ico"
InstallDir "$LOCALAPPDATA\Programs\facet"
InstallDirRegKey HKCU "${PLACE}" "InstallLocation"
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Facet"
VIAddVersionKey "FileDescription" "Facet Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Olex"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

; Every format, for a macro that takes its ending and its name. The list is also in FORMATS (crates/library).
!macro formats do
  !insertmacro ${do} stl "STL model"
  !insertmacro ${do} obj "OBJ model"
  !insertmacro ${do} glb "glTF binary model"
  !insertmacro ${do} gltf "glTF model"
  !insertmacro ${do} ply "PLY model"
  !insertmacro ${do} 3mf "3MF model"
  !insertmacro ${do} fbx "FBX model"
  !insertmacro ${do} dae "Collada model"
  !insertmacro ${do} off "OFF model"
  !insertmacro ${do} 3ds "3DS model"
  !insertmacro ${do} amf "AMF model"
  !insertmacro ${do} wrl "VRML model"
!macroend

!macro register ending name
  WriteRegStr HKCU "Software\Classes\Facet.${ending}" "" "${name}"
  WriteRegStr HKCU "Software\Classes\Facet.${ending}\DefaultIcon" "" "$INSTDIR\Facet.exe,0"
  WriteRegStr HKCU "Software\Classes\Facet.${ending}\shell\open\command" "" '"$INSTDIR\Facet.exe" "%1"'
  ; Counts until the person chooses a program for this format.
  WriteRegStr HKCU "Software\Classes\.${ending}" "" "Facet.${ending}"
  WriteRegStr HKCU "Software\Classes\.${ending}\OpenWithProgids" "Facet.${ending}" ""
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".${ending}" "Facet.${ending}"
!macroend
!macro unregister ending name
  DeleteRegKey HKCU "Software\Classes\Facet.${ending}"
  DeleteRegValue HKCU "Software\Classes\.${ending}\OpenWithProgids" "Facet.${ending}"
  ReadRegStr $0 HKCU "Software\Classes\.${ending}" ""
  ${If} $0 == "Facet.${ending}"
    DeleteRegValue HKCU "Software\Classes\.${ending}" ""
  ${EndIf}
!macroend

; A viewer has nothing unsaved, so an update just closes it.
!macro close
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM Facet.exe'
  Pop $0
  ${If} $0 == 0
    Sleep 800
  ${EndIf}
!macroend

; Makes a shortcut that Windows shows as one with the window, by the ID that Facet gives itself.
Function shortcut
  Exch $9
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IShellLink::SetPath} $0 '("$INSTDIR\Facet.exe")'
    ${IShellLink::SetWorkingDirectory} $0 '("$INSTDIR")'
    ${IShellLink::SetDescription} $0 '("${ABOUT}")'
    ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r1)'
    ${If} $1 P<> 0
      System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r2'
      System::Call '*(&w${NSIS_MAX_STRLEN} "${ID}")p.r4'
      System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,&i8 r4)p.r3'
      ${IPropertyStore::SetValue} $1 '($2,$3)'
      ${IPropertyStore::Commit} $1 ""
      System::Free $2
      System::Free $3
      System::Free $4
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Save} $1 '("$9",1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
  Pop $9
FunctionEnd
!macro shortcut path
  Push "${path}"
  Call shortcut
!macroend

Section
  !insertmacro close
  ReadRegStr $8 HKCU "${PLACE}" "InstallLocation"

  ; The Facet from before Rune came with hundreds of files. Its own uninstaller takes them away; its settings stay.
  ${If} ${FileExists} "$INSTDIR\resources\app.asar"
  ${AndIf} ${FileExists} "$INSTDIR\${REMOVER}"
    InitPluginsDir
    CopyFiles /SILENT "$INSTDIR\${REMOVER}" "$PLUGINSDIR\old.exe"
    ExecWait '"$PLUGINSDIR\old.exe" /S /KEEP_APP_DATA /currentuser --keep-shortcuts --updated _?=$INSTDIR'
  ${EndIf}

  SetOutPath "$INSTDIR"
  ClearErrors
  File "/oname=Facet.exe" "${APP}"
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "Facet.exe could not be replaced"
  ${EndIf}
  WriteUninstaller "$INSTDIR\${REMOVER}"

  WriteRegStr HKCU "${PLACE}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${PLACE}" "KeepShortcuts" "true"
  WriteRegStr HKCU "${PLACE}" "ShortcutName" "Facet"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Facet ${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Facet.exe,0"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Olex"
  WriteRegStr HKCU "${UNINSTALL}" "Comments" "${ABOUT}"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\${REMOVER}"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\${REMOVER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ; Lists Facet under Windows Settings > Default apps, so it can be chosen for every format at once.
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationName" "Facet"
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationDescription" "${ABOUT}"
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationIcon" "$INSTDIR\Facet.exe,0"
  WriteRegStr HKCU "Software\RegisteredApplications" "Facet" "${CAPABILITIES}"
  !insertmacro formats register

  ; An update leaves out a shortcut that the person has deleted.
  ${If} $8 == ""
    !insertmacro shortcut "$SMPROGRAMS\Facet.lnk"
    !insertmacro shortcut "$DESKTOP\Facet.lnk"
  ${EndIf}
  ; Tells Windows that the programs for files have changed.
  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
  ; Makes the shaders now, so the first start is as fast as the others. It opens no window.
  nsExec::Exec /TIMEOUT=60000 '"$INSTDIR\Facet.exe" --prepare'
  Pop $0
  ${IfNot} ${Silent}
    Exec '"$INSTDIR\Facet.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro close
  Delete "$INSTDIR\Facet.exe"
  Delete "$INSTDIR\${REMOVER}"
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Facet.lnk"
  Delete "$DESKTOP\Facet.lnk"
  !insertmacro formats unregister
  DeleteRegValue HKCU "Software\RegisteredApplications" "Facet"
  DeleteRegKey HKCU "Software\Facet"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${PLACE}"
  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
SectionEnd
