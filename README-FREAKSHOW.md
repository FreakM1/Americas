# Freakshow - portable package + start screen

A Windows launcher for the Rust game emulator in this folder. Double-click, pick your options on the
start screen, press Play. It contains emulator code only: **no game files are included**; you need your own
base game files (the folder with `game_scarlett_master.exe`).

## Requirements
- Windows 10/11 x64, PowerShell 5.1 (built in), no admin rights needed.
- A Direct3D 12 GPU (developed on an NVIDIA RTX card; other D3D12 GPUs are untested).
- Your own base game folder on an NTFS drive.
- Only for the optional PC keyboard icons: Python 3.8+ (PATH or `FREAK_PYTHON`), once, and the game on an NTFS drive (see below).

## Install
1. Copy the whole `freakshow` folder **inside** your game folder, so that
   `...\<game folder>\freakshow\Play-Freak.cmd` sits next to `...\<game folder>\game_scarlett_master.exe`.
2. Double-click `Play-Freak.cmd` (or the `GTA 6` shortcut: it re-points itself to the current folder at every start).
   Never move the folder out of the game folder; the game folder is always the parent of this one.

## The start screen
- On first start the settings window opens: pick a preset (Max FPS / Balanced / Quality) or tune individual options,
  then press **Play**. Closing the window without Play starts nothing.
- If you tick "do not show on start", the next starts show `Starting... press C within 3 seconds to open the settings`.
  Press **C** to reopen the screen; otherwise the game starts.
- To reopen it any time: `Freak-Settings.cmd`, or `Play-Freak.cmd config`.
- Your choices live in `config\launcher-state.ini` and `config\launcher-env.cmd` (generated; do not edit).
  Anything missing falls back to the defaults inside `Play-Freak.cmd`.
- Mouse aiming values are written to `%LOCALAPPDATA%\VIctory\input.ini` (defaults in `config\input.default.ini`).

## First start is slow
The game's shaders are translated on first use and cached in `%LOCALAPPDATA%\VIctory\cache-pareto`. Before the game
opens, a warm-up progress bar prepares them (any key skips it; it resumes next time). Changing some options
(marked in the start screen) rebuilds the shader cache again. Expect a long first start, then fast ones.

## PC keyboard/mouse button icons (optional)
Option "Button prompts = PC" makes the game show keyboard/mouse icons instead of Xbox buttons.
- Done with a mirror of the game folder at `pc-buttons\mirror\`: hardlinks and junctions to your files (no 150 GB copy,
  same drive) with only `data.rpf` (and `data\ttdb\ui\platform.ttpf`) replaced. Your original game files are not modified.
- The modified `data.rpf` (~460 MB) **is game data and is NOT distributed**. `tools\Build-PcButtons.cmd` generates it from
  *your own* `data.rpf` with the iconicpink-blue mod tools in `pc-buttons\mod\` (plain Python 3, hash-checked, minutes)
  and caches it in `pc-buttons\out\`. `Play-Freak.cmd` calls the builder automatically; it is safe to run again.
- It is built **only** when the option is set to PC buttons. With Xbox buttons (the default) the mirror is never built, touched or used:
  the game runs from the original folder.
- Needs: the game on a local **NTFS** (or ReFS) drive with `freakshow` inside it, about 3 GB free for the one-time build, and
  **Python 3.8+** only that first time. If Python is not on PATH, set the environment variable `FREAK_PYTHON` to the full path of
  `python.exe`. Nothing is downloaded or installed automatically. The mod scripts run with `python -I -B` after a SHA-256 check.
- The cache `pc-buttons\out\data.rpf.src` records which game `data.rpf` (size + SHA-256) the modified copy came from: if your game file
  is a different version, the copy is regenerated instead of being reused. If the build is interrupted nothing is half-used: the
  marker `mirror\.ready` is written last, and running again resumes.
- If anything fails (no Python, not NTFS, no space, no permission for links, incomplete mirror...) the game starts with the original
  folder and Xbox prompts, with a warning. With the hidden console you get a self-closing pop-up (it never blocks the game) and the
  details go to `logs\pc-buttons.log` (the warning is also the first line of `logs\ultimo.log`).
- Check without changing anything: `tools\Build-PcButtons.cmd -DryRun` (or `FREAK_DRYRUN=1`).- Before giving this folder to someone else **delete `pc-buttons\out\` and `pc-buttons\mirror\`**: on the author's PC `out\`
  holds a private copy of the modified data.rpf (hardlinked from `Documents\iconicpink-out`) and `mirror\` has
  absolute junctions that only work on that PC.

## Reporting a problem
Send `logs\ultimo.log` (last run) and, if relevant, `logs\anterior.log` and `logs\config.txt` (the settings used).
Also say your GPU/driver (printed at start) and what the start screen was set to.

## Making the folder smaller
The Rust source tree is not needed to play. `bin\freak-play.exe` (the only program: play build, optimised for AVX2 CPUs) is what runs. You can delete
all `target*\` folders (about 10 GB) after `bin\` has the binary. After a source change, run `tools\Build-Native.cmd`
(with the game closed) to rebuild it and refresh `bin\freak-play.exe`.

Cleanup candidates (nothing was deleted automatically): `victory-3d-rtx-pareto-residency.exe` and `.exe.bak`,
`Cargo.toml.bak`, `mouse_stick.py`, the `Teste-*.cmd` test launchers (kept as they are), the root copy of
`Simulador-Mouse-3D.html` (a copy is in `tools\`).

## Layout
`Play-Freak.cmd` entry point - `Freak-Settings.cmd` start screen - `launcher\` start screen code + option catalogue -
`config\` generated settings - `bin\` runtime exes - `tools\` helpers - `pc-buttons\` icon mod + builder - `logs\`.
Debug switches for `Play-Freak.cmd`: `FREAK_DRYRUN=1` (print runner/game folder and stop), `FREAK_LAUNCHER=<script.ps1>`.

## License
The emulator code is GPL-3.0-or-later (see `LICENSE`). Game files are not included and not licensed by this package.
The PC icon tools in `pc-buttons\mod\` are **third-party code** from the iconicpink-blue mod. No license file or license text came with them, so their terms are unknown: they are not covered by this package's GPL, and you should check with the mod author before redistributing this folder. This package never includes game data: `pc-buttons\out\` and `pc-buttons\mirror\` are generated from your own game files and must not be shared.


## Source repository notes
- This repository contains **source code, scripts and documentation only**. It does **not** contain the game
  (`game_scarlett_master.exe`, `*.rpf`, dump metadata) or anything derived from it. You must supply your own legally obtained copy.
- No compiled binaries are committed. Build `bin\freak-play.exe` yourself with `tools\Build-Native.cmd`
  (Rust toolchain pinned in `rust-toolchain.toml`).
- `pc-buttons\mod\` (the iconicpink-blue mod tools) is third-party code with unknown licence and is **not** included.
  Obtain it from its author and place it in `pc-buttons\mod\` if you want the optional PC button icons.
- The launcher artwork (`launcher\assets\`) is not included either; the launcher works without it.
- Licence: GPL-3.0-or-later (`LICENSE`).
