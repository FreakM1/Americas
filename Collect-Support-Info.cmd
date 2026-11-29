@echo off
rem Double-click this file when the game does not start. It writes ONE text file on your desktop (Freakshow-support-info.txt) with your Windows version,
rem graphics card and driver, CPU, memory and the start and end of the log. Your user name and folders are replaced by <user>. Nothing is sent anywhere.
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\Collect-Support-Info.ps1" %*
echo.
pause
