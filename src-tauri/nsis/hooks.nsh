; Removes the per-user registry entries written by src/explorer.rs.
!macro PINPANE_REMOVE_MENU EXT
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}"
!macroend

; The rest undoes src/thumbnails.rs. Another program may have taken the file type since.
!macro PINPANE_REMOVE_PROVIDER EXT CLASS
  ReadRegStr $0 HKCU "Software\Classes\.${EXT}\ShellEx\{E357FCCD-A995-4576-B01F-234630154E96}" ""
  StrCmp $0 "${CLASS}" 0 +3
  DeleteRegKey HKCU "Software\Classes\.${EXT}\ShellEx\{E357FCCD-A995-4576-B01F-234630154E96}"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${EXT}\ShellEx"
!macroend

!macro PINPANE_REMOVE_CLASS CLASS
  DeleteRegKey HKCU "Software\Classes\CLSID\${CLASS}"
!macroend

; Explorer may still have the library open. It cannot be deleted then, but it can be moved.
!macro PINPANE_REMOVE_LIBRARY
  Push $0
  Push $1
  FindFirst $0 $1 "$LOCALAPPDATA\${BUNDLEID}\thumbnails\*.dll"
  StrCmp $1 "" +6
  Delete "$LOCALAPPDATA\${BUNDLEID}\thumbnails\$1"
  Delete "$TEMP\pinpane-$1"
  Rename "$LOCALAPPDATA\${BUNDLEID}\thumbnails\$1" "$TEMP\pinpane-$1"
  FindNext $0 $1
  Goto -5
  FindClose $0
  Pop $1
  Pop $0
  RMDir /r "$LOCALAPPDATA\${BUNDLEID}\thumbnails"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PINPANE_REMOVE_MENU "pdf"
  !insertmacro PINPANE_REMOVE_MENU "docx"
  !insertmacro PINPANE_REMOVE_MENU "pptx"
  !insertmacro PINPANE_REMOVE_MENU "doc"
  !insertmacro PINPANE_REMOVE_MENU "ppt"
  !insertmacro PINPANE_REMOVE_MENU "xlsx"
  !insertmacro PINPANE_REMOVE_MENU "xlsm"
  !insertmacro PINPANE_REMOVE_MENU "xlsb"
  !insertmacro PINPANE_REMOVE_MENU "xls"
  !insertmacro PINPANE_REMOVE_MENU "ods"
  !insertmacro PINPANE_REMOVE_MENU "csv"
  !insertmacro PINPANE_REMOVE_MENU "tsv"
  !insertmacro PINPANE_REMOVE_MENU "png"
  !insertmacro PINPANE_REMOVE_MENU "jpg"
  !insertmacro PINPANE_REMOVE_MENU "jpeg"
  !insertmacro PINPANE_REMOVE_MENU "jpe"
  !insertmacro PINPANE_REMOVE_MENU "jfif"
  !insertmacro PINPANE_REMOVE_MENU "webp"
  !insertmacro PINPANE_REMOVE_MENU "gif"
  !insertmacro PINPANE_REMOVE_MENU "bmp"
  !insertmacro PINPANE_REMOVE_MENU "tif"
  !insertmacro PINPANE_REMOVE_MENU "tiff"
  !insertmacro PINPANE_REMOVE_MENU "ico"
  !insertmacro PINPANE_REMOVE_MENU "tga"
  !insertmacro PINPANE_REMOVE_MENU "qoi"
  !insertmacro PINPANE_REMOVE_MENU "pbm"
  !insertmacro PINPANE_REMOVE_MENU "pgm"
  !insertmacro PINPANE_REMOVE_MENU "ppm"
  !insertmacro PINPANE_REMOVE_MENU "pnm"
  !insertmacro PINPANE_REMOVE_MENU "dds"
  !insertmacro PINPANE_REMOVE_MENU "hdr"
  !insertmacro PINPANE_REMOVE_MENU "exr"
  !insertmacro PINPANE_REMOVE_MENU "ff"
  !insertmacro PINPANE_REMOVE_MENU "svg"
  !insertmacro PINPANE_REMOVE_MENU "heic"
  !insertmacro PINPANE_REMOVE_MENU "heif"
  !insertmacro PINPANE_REMOVE_MENU "avif"
  !insertmacro PINPANE_REMOVE_MENU "jxr"
  !insertmacro PINPANE_REMOVE_MENU "wdp"
  !insertmacro PINPANE_REMOVE_MENU "dng"
  !insertmacro PINPANE_REMOVE_MENU "cr2"
  !insertmacro PINPANE_REMOVE_MENU "cr3"
  !insertmacro PINPANE_REMOVE_MENU "nef"
  !insertmacro PINPANE_REMOVE_MENU "arw"
  !insertmacro PINPANE_REMOVE_MENU "orf"
  !insertmacro PINPANE_REMOVE_MENU "rw2"
  !insertmacro PINPANE_REMOVE_MENU "raf"
  !insertmacro PINPANE_REMOVE_MENU "mp3"
  !insertmacro PINPANE_REMOVE_MENU "wav"
  !insertmacro PINPANE_REMOVE_MENU "m4a"
  !insertmacro PINPANE_REMOVE_MENU "aac"
  !insertmacro PINPANE_REMOVE_MENU "flac"
  !insertmacro PINPANE_REMOVE_MENU "wma"
  !insertmacro PINPANE_REMOVE_MENU "amr"
  !insertmacro PINPANE_REMOVE_MENU "mp4"
  !insertmacro PINPANE_REMOVE_MENU "m4v"
  !insertmacro PINPANE_REMOVE_MENU "mov"
  !insertmacro PINPANE_REMOVE_MENU "mkv"
  !insertmacro PINPANE_REMOVE_MENU "webm"
  !insertmacro PINPANE_REMOVE_MENU "avi"
  !insertmacro PINPANE_REMOVE_MENU "wmv"
  !insertmacro PINPANE_REMOVE_MENU "3gp"
  !insertmacro PINPANE_REMOVE_MENU "mts"
  !insertmacro PINPANE_REMOVE_MENU "m2ts"
  !insertmacro PINPANE_REMOVE_MENU "json"
  !insertmacro PINPANE_REMOVE_MENU "yaml"
  !insertmacro PINPANE_REMOVE_MENU "yml"
  !insertmacro PINPANE_REMOVE_MENU "toml"
  !insertmacro PINPANE_REMOVE_MENU "md"
  !insertmacro PINPANE_REMOVE_MENU "markdown"
  !insertmacro PINPANE_REMOVE_MENU "txt"
  !insertmacro PINPANE_REMOVE_MENU "log"
  !insertmacro PINPANE_REMOVE_MENU "ini"
  !insertmacro PINPANE_REMOVE_MENU "conf"
  Push $0
  !insertmacro PINPANE_REMOVE_PROVIDER "md" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F60}"
  !insertmacro PINPANE_REMOVE_PROVIDER "markdown" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F60}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F60}"
  !insertmacro PINPANE_REMOVE_PROVIDER "txt" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F61}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F61}"
  !insertmacro PINPANE_REMOVE_PROVIDER "log" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F62}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F62}"
  !insertmacro PINPANE_REMOVE_PROVIDER "ini" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F63}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F63}"
  !insertmacro PINPANE_REMOVE_PROVIDER "conf" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F64}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F64}"
  !insertmacro PINPANE_REMOVE_PROVIDER "json" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F65}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F65}"
  !insertmacro PINPANE_REMOVE_PROVIDER "yaml" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F66}"
  !insertmacro PINPANE_REMOVE_PROVIDER "yml" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F66}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F66}"
  !insertmacro PINPANE_REMOVE_PROVIDER "toml" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F67}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F67}"
  !insertmacro PINPANE_REMOVE_PROVIDER "csv" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F68}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F68}"
  !insertmacro PINPANE_REMOVE_PROVIDER "tsv" "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F69}"
  !insertmacro PINPANE_REMOVE_CLASS "{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F69}"
  Pop $0
  !insertmacro PINPANE_REMOVE_LIBRARY
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${BUNDLEID}"
!macroend
