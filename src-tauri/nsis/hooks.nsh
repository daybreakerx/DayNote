; DayNote NSIS installer hooks
; Registers per-user Markdown (.md / .markdown) file type association under HKCU.

!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\DayNote.Markdown" "" "Markdown Document"
  WriteRegStr HKCU "Software\Classes\DayNote.Markdown\DefaultIcon" "" '"$INSTDIR\icons\markdown-file.ico",0'
  WriteRegStr HKCU "Software\Classes\DayNote.Markdown\shell\open\command" "" '"$INSTDIR\daynote-desktop.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.md\OpenWithProgids" "DayNote.Markdown" ""
  WriteRegStr HKCU "Software\Classes\.markdown\OpenWithProgids" "DayNote.Markdown" ""
  WriteRegStr HKCU "Software\DayNote\Capabilities" "ApplicationName" "DayNote"
  WriteRegStr HKCU "Software\DayNote\Capabilities" "ApplicationDescription" "DayNote Markdown Editor & Sticky Notes"
  WriteRegStr HKCU "Software\DayNote\Capabilities\FileAssociations" ".md" "DayNote.Markdown"
  WriteRegStr HKCU "Software\DayNote\Capabilities\FileAssociations" ".markdown" "DayNote.Markdown"
  WriteRegStr HKCU "Software\RegisteredApplications" "DayNote" "Software\DayNote\Capabilities"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DayNote"
  DeleteRegKey HKCU "Software\Classes\DayNote.Markdown"
  DeleteRegValue HKCU "Software\Classes\.md\OpenWithProgids" "DayNote.Markdown"
  DeleteRegValue HKCU "Software\Classes\.markdown\OpenWithProgids" "DayNote.Markdown"
  DeleteRegKey HKCU "Software\DayNote\Capabilities"
  DeleteRegValue HKCU "Software\RegisteredApplications" "DayNote"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
