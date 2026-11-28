@echo off
rem Re-copies the single runtime binary (bin\freak-play.exe) from the last play build (target-play-nativo). Close the game first.
rem To rebuild it use tools\Build-Native.cmd.
setlocal
set "ROOT=%~dp0.."
if not exist "%ROOT%\bin" mkdir "%ROOT%\bin"
tasklist /fi "imagename eq freak-play.exe" 2>nul | find /i "freak-play.exe" >nul && (echo The emulator is running. Close it first. & exit /b 1)
if exist "%ROOT%\target-play-nativo\diag\freak.exe" copy /y "%ROOT%\target-play-nativo\diag\freak.exe" "%ROOT%\bin\freak-play.exe" >nul && echo bin\freak-play.exe updated
exit /b 0
