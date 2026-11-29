@echo off
rem Builds the release exe for sharing: release\freak-play.exe (generic x86-64, no CPU-specific code) and release\freak-play.exe.sha256.txt
rem No target-cpu flag: the exe itself is generic x86-64 (it starts on any 64-bit CPU and its SIMD code is chosen at run time). The GAME still needs AVX2:
rem Xbox Series code is built for it, and the emulator stops with a clear message on a CPU without it (see run.rs in apps/victory/src).
rem Personal paths (your user folder, this folder) are removed from the exe with --remap-path-prefix. The release folder is ignored by git:
rem upload release\freak-play.exe as a file of a GitHub Release, and put its hash in tools\release-hash.txt.
setlocal
cd /d "%~dp0.."
tasklist /fi "imagename eq freak-play.exe" 2>nul | find /i "freak-play.exe" >nul && (echo The emulator is running. Close it first. & exit /b 1)
set "RUSTFLAGS=--remap-path-prefix=%CD%=. --remap-path-prefix=%USERPROFILE%=~"
cargo build --locked --profile diag -p victory --features play --target-dir target-release || exit /b 1
if not exist release mkdir release
copy /y "target-release\diag\freak.exe" "release\freak-play.exe" >nul || exit /b 1
powershell -NoProfile -Command "(Get-FileHash -Algorithm SHA256 -LiteralPath release\freak-play.exe).Hash.ToLower() | Set-Content -Encoding ASCII release\freak-play.exe.sha256.txt"
echo release\freak-play.exe built. SHA-256 in release\freak-play.exe.sha256.txt
exit /b 0
