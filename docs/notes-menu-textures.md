# F1 menu: TEXTURES (100% / 75% / 50% / 25%)

## Plain summary

You asked for an option to turn textures down in steps of 25%. It is now in the F1 menu as a row called **TEXTURES** with four values: **100% (ALL)** (the default, nothing changes), **75%**, **50%** and **25%**.

What the levels mean here: the game wants more texture memory than your card has (about 9,700 textures, 7.2 GB, on a 6.95 GB budget, see `docs/notes-loop9i.md`). The emulator already stops making textures when the card's texture room is full. The new row lowers that room line: at 75% the emulator may fill three quarters of it with the game's textures, at 50% half, at 25% a quarter. Textures that do not fit are simply not made. That saves card memory, upload work and descriptor work. A texture that is not made shows a plain mid-gray instead of black.

- Changing the row in the game works at once for textures made from then on. Textures that already exist are not thrown away by the menu; the emulator lets them go on its own as they go unused, so the full effect comes after some time or at the next start.
- The choice is saved (file `%LOCALAPPDATA%\VIctory\menu-settings.txt`, key `VICTORY_TEXTURE_SHARE`) and used at every start. It is also in the launcher (F1 MENU tab and the option "Textures (share of the card room)").
- Honest expectation: below 100% you will see gray surfaces where a texture was left out; the game may look flat or odd. You may gain a little smoothness if the card was the bottleneck (it was full), but this was not run in the game and not measured. 100% is exactly the old behaviour. If the card still has spare room, 75% may change little.

## How it is wired

- Row: `TEXTURES` in `crates/victory-gpu/src/host/menu.rs` (LIVE), variable `VICTORY_TEXTURE_SHARE`: unset = 100%, `75`, `50`, `25`. Added to `menu_settings::KEYS` (now 21 keys, was 20; the launcher's `options-menu.json` `menu.keys` lists the same 21 and `-Check` compares them).
- Lever: `resource::room` (`crates/victory-gpu/src/resource.rs`), the test every host texture copy goes through (the queue in `draw.rs` `heap_textures`, the levels-on-demand tiles, `room_lately`). `texture_share()` is a live atomic (`set_texture_share` from the menu; the start reads the variable). Below 100, `room` answers "no room" once the bytes of host copies of title textures (`KINDS[1]` plus the tiles) reach `budget / 100 * room_percent * level / 100` (without a budget reading: 4 GiB scaled the same). This check comes before the floor and before `VICTORY_TEXTURE_BUDGET_MB`, so it really limits. It is separate from `VICTORY_TEXTURE_ROOM_PERCENT` (50..97, the whole-card line, unchanged and still applied).
- Gray: `loop8g::gray_null()` is now true when `VICTORY_GRAY_NULL=1` OR the level is below 100, checked each call, so a texture left out shows the 1x1 mid-gray (`descriptor/host.rs` `loop8g_null`) instead of black. Only 2D textures and 2D arrays are covered, as before; the old risk of that switch applies (a decal that read alpha 0 reads alpha 0.5).
- Launcher: option `texture_share` (group `memory`, default empty = 100%, presets low/medium/high all empty so very low and very high inherit 100%) and row TEXTURES in `launcher/options-menu.json`; var_option and keys extended. Option ids are unique across `launcher/options*.json`.
- Not changed: existing host copies are not evicted by the menu (the idle sweep does that); the sweep's own budget logic is untouched.

## Checked

- `cargo test -p victory-gpu --lib`: 490 pass; the 2 old WARP `indirect` tests fail as before. New tests: level parsing and cap arithmetic (`resource.rs`), the key list and save/apply (`menu_settings.rs`), the row's four values, live level, save and reload (`menu.rs`).
- `cargo check -p victory --features play --profile diag` compiles; `Freak-Launcher.ps1 -Check` prints OK (and parses `options-menu.json`).
- Not run in the game.
