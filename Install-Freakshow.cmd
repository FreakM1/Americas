@echo off
rem Double-click this file. Installs the "GTA 6" desktop shortcut and builds Play-Freak.exe (nothing of the game is copied or changed).
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\Install-Freakshow.ps1" %*
echo.
pause
