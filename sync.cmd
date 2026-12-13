@echo off
rem Double-click entry point for cloud sync. All logic lives in scripts\sync.mjs.
rem Keep this file ASCII-only: cmd.exe misreads UTF-8 before chcp takes effect.

chcp 65001 >nul
cd /d "%~dp0"

node scripts\sync.mjs
set EXITCODE=%ERRORLEVEL%

echo.
if not "%EXITCODE%"=="0" echo Exit code: %EXITCODE%
pause
