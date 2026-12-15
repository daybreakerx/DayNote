@echo off
rem Double-click entry point to start DayNote in isolated dev/test mode (pnpm tauri dev).
rem Data & settings are automatically stored under .daynote-dev\ without touching production data.
rem Pass --clean to wipe .daynote-dev\ before starting (e.g. start.cmd --clean).
rem Keep this file ASCII-only: cmd.exe misreads UTF-8 before chcp takes effect.

setlocal
chcp 65001 >nul
cd /d "%~dp0"

set "CLEAN_DEV=0"
if /i "%~1"=="--clean" set "CLEAN_DEV=1"
if /i "%~1"=="-c" set "CLEAN_DEV=1"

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

if "%CLEAN_DEV%"=="1" (
  if exist ".daynote-dev" (
    echo [DayNote] Cleaning isolated dev data directory ^(.daynote-dev^)...
    rmdir /s /q ".daynote-dev"
  )
)

echo [DayNote] Starting DayNote in isolated dev/test mode...
echo [DayNote] Dev profile dir: %CD%\.daynote-dev ^(production data untouched^)
call pnpm tauri dev
set EXITCODE=%ERRORLEVEL%

if not "%EXITCODE%"=="0" (
  echo.
  echo [DayNote] Exited with code: %EXITCODE%
  pause
)
exit /b %EXITCODE%
