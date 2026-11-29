@echo off
rem Sets a bigger Windows page file (asks for administrator rights). Restart Windows afterwards.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\Set-PageFile.ps1" %*
