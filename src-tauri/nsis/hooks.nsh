; DayNote NSIS installer hooks
; Encoding: UTF-8 with BOM (NSIS Unicode / Tauri v2 installerHooks compatible)
; Tauri v2 invokes these hook macros only when they are defined in this file.
; Keep every hook empty so the default Tauri NSIS installer flow stays unchanged.

!macro NSIS_HOOK_PREINSTALL
  ; 安装前钩子：保留为空占位，避免影响 Tauri 默认安装流程
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; 安装后钩子：保留为空占位
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; 卸载前钩子：保留为空占位
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 卸载后钩子：保留为空占位
!macroend