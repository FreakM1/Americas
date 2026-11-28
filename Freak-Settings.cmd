@echo off
rem Always opens the start screen (settings), then starts the game if you press Play.
rem FREAK_NOHIDE keeps this console visible even if 'Hide console window' is on.
setlocal
set "FREAK_NOHIDE=1"
call "%~dp0Play-Freak.cmd" config
exit /b %errorlevel%
