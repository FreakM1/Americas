@echo off
rem Builds the ONE emulator program: the lean play build tuned for Skylake/Coffee Lake (AVX2) -> bin\freak-play.exe.
rem Close the game first. (Needs the "play" feature; F3 panel and the F1 in-game menu included.)
setlocal
cd /d "%~dp0.."
tasklist /fi "imagename eq freak-play.exe" 2>nul | find /i "freak-play.exe" >nul && (echo The emulator is running. Close it first. & exit /b 1)
tasklist /fi "imagename eq freak.exe" 2>nul | find /i "freak.exe" >nul && (echo The emulator is running. Close it first. & exit /b 1)
set "RUSTFLAGS=-C target-cpu=skylake"
cargo build --locked --profile diag -p victory --features play --target-dir target-play-nativo || exit /b 1
copy /y "target-play-nativo\diag\freak.exe" "bin\freak-play.exe" >nul && echo bin\freak-play.exe updated
exit /b 0
