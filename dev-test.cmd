@echo off
rem Double-click entry point to open the DayNote Dev & Test Lab menu (pnpm dev:test).
rem Data & settings stay under .daynote-dev\ without touching production data.
rem Keep this file ASCII-only: cmd.exe misreads UTF-8 before chcp takes effect.

setlocal
chcp 65001 >nul
cd /d "%~dp0"

where pnpm >nul 2>nul
if errorlevel 1 (
  echo [DayNote] pnpm was not found in PATH. Please install pnpm first.
  pause
  exit /b 1
)

where cargo >nul 2>nul
if errorlevel 1 (
  echo [DayNote] Rust / cargo was not found in PATH. Please install Rust first.
  pause
  exit /b 1
)

if not exist "node_modules\.bin\tauri.cmd" (
  echo [DayNote] node_modules not found, running pnpm install...
  call pnpm install --frozen-lockfile
  if errorlevel 1 (
    echo [DayNote] pnpm install failed.
    pause
    exit /b 1
  )
)

call pnpm dev:test
set "EXITCODE=%ERRORLEVEL%"

if not "%EXITCODE%"=="0" (
  echo.
  echo [DayNote] Exited with code: %EXITCODE%
  pause
)
exit /b %EXITCODE%