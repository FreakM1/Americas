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
- On first start the settings window opens: pick a preset (VERY LOW / LOW / MEDIUM / HIGH / VERY HIGH, or CUSTOM for your own mix) or tune individual options,
  then press **Play**. Closing the window without Play starts nothing.
- If you tick "do not show on start", the next starts show `Starting... press C within 3 seconds to open the settings`.
  Press **C** to reopen the screen; otherwise the game starts.
- To reopen it any time: `Freak-Settings.cmd`, or `Play-Freak.cmd config`.
- Your choices live in `config\launcher-state.ini` and `config\launcher-env.cmd` (generated; do not edit).
  Anything missing falls back to the defaults inside `Play-Freak.cmd`.
- **Hidden console (default):** the black console window is hidden from the very first moment (`Play-Freak.cmd` relaunches itself
  window-less before the start screen opens). Everything you need is in the start screen; errors show message boxes (including the
  last game log lines if the game fails to start). Untick *Hide console window* if you want to see the console. `Freak-Settings.cmd`
  always shows it. The `GTA 6.lnk` shortcut runs minimized so the console does not flash.
- **One instance at a time:** a second start while Freakshow is starting shows "Freakshow is already starting (preparing shaders). Please wait."
  and exits (lock file `logs\play.lock`, ignored when its process no longer exists).
- Mouse aiming values are written to `%LOCALAPPDATA%\VIctory\input.ini` (defaults in `config\input.default.ini`).

## The in-game F1 menu (and how it relates to the start screen)
Press **F1** in the game (window in front) for the **SETTINGS** menu: Up/Down pick a row, Left/Right (or Enter) change it, F1 or Esc closes.
While it is open the game sees no keyboard and no mouse from the PC (a pad still works) and the cursor is free; closed, it costs nothing
per frame. Rows that need an emulator feature this project does not have yet (DLSS, FRAME GENERATION, FRAME GEN TYPE, MFG UNLOCKER,
DLSS MODEL) are listed in grey with **NOT IMPLEMENTED** and never change or save anything. A row marked LIVE (FPS AT THE TOP, STATS PANEL (F3),
MOUSE AND KEYBOARD) applies at once; every other change shows `*` and applies at the next start.
- **The F1 menu and the start screen are two views of the same 20 settings (round 8).** Each F1 choice is saved at once in
  `%LOCALAPPDATA%\VIctory\menu-settings.txt` (`KEY=value`, an empty value removes the variable) and the emulator applies that file OVER
  `launcher-env.cmd` at every start, so the game's values = `launcher-env.cmd` + the file. The start screen keeps the two equal:
  - **Opening the window** reads the file and shows the values the game will use (rows taken from the F1 menu carry the mark *from in-game menu*
    and a tooltip; the preset that lights up is recomputed, CUSTOM when the values match none). While the window stays open
    (`Freak-Settings.cmd`) it re-reads the file when it changes or when the window gets focus.
  - **PLAY** writes all 20 keys into `menu-settings.txt` (comments and the order of the lines already there are kept; the previous file is copied to
    `menu-settings.<seconds>.bak` when something changes), so the F1 menu shows exactly what the window showed. Choosing a preset changes these
    values too (they are written at PLAY).
  - **Use window values** (PLAY tab, shown when rows came from the F1 menu) puts those rows back to what the window had saved; the F1 tab's
    **RESET IN-GAME OVERRIDES (N SAVED)** moves the file aside (`.bak`, nothing deleted) and does the same.
  - The window's **F1 MENU** tab lists the 22 lines of the F1 menu with the same labels, values and order (grey: NOT IMPLEMENTED), **KEY BINDINGS (MOUSE AND KEYBOARD)** and **RESET IN-GAME OVERRIDES**.
- **KEY BINDINGS (MOUSE AND KEYBOARD)** edits `%LOCALAPPDATA%\VIctory\input.ini` (the stand-in pad's keys; used at once). The start screen's mouse
  dialog also writes the `Mouse...` lines of that file when you press PLAY, so a sensitivity set in the game is replaced by the start screen's.
- Menu ported from the VIctory-NVIDIA repository's F1 menu (trustno1-coder/VIctory-NVIDIA, GPL-3.0-or-later): `menu.rs` and `font.rs` of
  `crates/victory-gpu/src/host/`, with this project's rows and file. Details: `docs-rodada7.md`.

## First start is slow
The game's shaders are translated on first use and cached in `%LOCALAPPDATA%\VIctory\cache-pareto`. Before the game
opens, the warm-up prepares them. After **Play** the start screen stays open and shows a **Preparing shaders** progress bar
(percentage, "X of N pipelines", elapsed and estimated time). **Cancel** stops the warm-up and does not start the game;
**Skip warm-up** asks "Are you sure?" (default No) and, on Yes, stops the warm-up and starts the game anyway (it may stutter
until the shaders are prepared). When it ends, "Starting the game..." shows and the window closes. If the cache ends incomplete
or the warm-up fails, the same window says so and offers **Start anyway** / **Close**. The warm-up resumes where it stopped next time;
with a cache that is already complete the bar fills at once. Turn it off for good with the option **Warm up shaders before playing**
(`AQUECER`, on by default). Progress is also written to `logs\aquecimento.log`. Changing some options
(marked in the start screen) rebuilds the shader cache again. Expect a long first start, then fast ones.

## PC keyboard/mouse button icons (optional)
Option "Button prompts = PC" makes the game show keyboard/mouse icons instead of Xbox buttons.
- Done with a mirror of the game folder at `pc-buttons\mirror\`: hardlinks and junctions to your files (no 150 GB copy,
  same drive) with only `data.rpf` (and `data\ttdb\ui\platform.ttpf`) replaced. Your original game files are not modified.
- The modified `data.rpf` (~460 MB) **is game data and is NOT distributed**. `tools\Build-PcButtons.cmd` generates it from
  *your own* `data.rpf` with the iconicpink-blue mod tools (preferred source: the full mod folder `iconicpink-blue\` next to
  `Play-Freak.cmd`; fallback: `pc-buttons\mod\`; plain Python 3, hash-checked, minutes)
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
- Check without changing anything: `tools\Build-PcButtons.cmd -DryRun` (or `FREAK_DRYRUN=1`).
- If you move the game folder (with `freakshow` inside), the mirror's junctions would point to the old place. The builder detects
  this and re-points only those links on the next run (hardlinks stay valid on the same drive; game files and `pc-buttons\out\`
  are never touched). Moving to another drive needs a new mirror (hardlinks cannot cross drives).
- Before giving this folder to someone else **delete `iconicpink-blue\`, `pc-buttons\out\` and `pc-buttons\mirror\`**: on the
  author's PC `out\` holds a private copy of the modified data.rpf (hardlinked from `Documents\iconicpink-out`) and `mirror\`
  has absolute junctions that only work on that PC.

## Reporting a problem
Send `logs\ultimo.log` (last run) and, if relevant, `logs\anterior.log` and `logs\config.txt` (the settings used).
Also say your GPU/driver (printed at start) and what the start screen was set to.

## Making the folder smaller
The Rust source tree is not needed to play. `bin\freak-play.exe` (the only program: play build; generic x86-64, but the game needs a CPU with AVX2) is what runs. You can delete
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
The PC icon tools in `iconicpink-blue\` (or `pc-buttons\mod\`) are **third-party code** from the iconicpink-blue mod. The full mod folder (README, DESIGN.md, docs, tools, windows) contains no LICENSE file and no license, copyright or terms-of-use text anywhere, so its terms are unknown (no permission to redistribute or modify is granted): it is not covered by this package's GPL, it is git-ignored, and you should check with the mod author before redistributing this folder. Its README only states that no game files are in it and that you need your own copy of the game. This package never includes game data: `pc-buttons\out\` and `pc-buttons\mirror\` are generated from your own game files and must not be shared.


## Source repository notes
- This repository contains **source code, scripts and documentation only**. It does **not** contain the game
  (`game_scarlett_master.exe`, `*.rpf`, dump metadata) or anything derived from it. You must supply your own legally obtained copy.
- The only committed binary is `bin\freak-play.exe` (our own emulator build, see `docs/asset-policy.md`). To rebuild it: `tools\Build-Release.cmd` (generic) or `tools\Build-Native.cmd` (tuned for your CPU); Rust toolchain pinned in `rust-toolchain.toml`.
- `iconicpink-blue\` and `pc-buttons\mod\` (the iconicpink-blue mod) are third-party code with unknown licence and are **not** included.
  Obtain it from its author and place the mod folder at `iconicpink-blue\` (or its `tools\` and `docs\` in `pc-buttons\mod\`)
  if you want the optional PC button icons.
- The launcher artwork (`launcher\assets\`) is not included either; the launcher works without it.
- Licence: GPL-3.0-or-later (`LICENSE`).

## Install (desktop shortcut)

1. Download this repository (green **Code** button, then **Download ZIP**, or `git clone`) and unzip it.
2. Put the whole `freakshow` folder INSIDE your own complete game folder, next to `game_scarlett_master.exe`.
   Freakshow contains no game file; you need your own copy of the game.
3. Double-click `Install-Freakshow.cmd`. It checks your game folder, builds `Play-Freak.exe` from `tools\Play-Freak.cs`
   (with the C# compiler that ships with Windows), copies it next to the game files and creates the "GTA 6" shortcut on your desktop.
   `bin\freak-play.exe` (the emulator, built from this source) is already included; its SHA-256 is in `tools\release-hash.txt`.
4. Open "GTA 6" from the desktop. The start screen appears first; the shaders are prepared with a progress bar before the game starts.

`Install-Freakshow.cmd -Uninstall` removes the shortcut and the built exe (the game is never touched).