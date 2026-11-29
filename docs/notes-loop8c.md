# Loop 8c: guards, texture refresh, read-backs, rdpru

Nothing was run in the game or on the card; `cargo check`, unit tests (`cargo test -p victory-gpu --lib`: only the two known WARP `indirect` tests fail) and `launcher -Check` only. All gains are hypotheses. Every change is behind a variable and off by default; new logic is in `crates/victory-gpu/src/loop8c.rs`, counters go to the frame line (target `victory_gpu::loop2`). Options: `launcher/options-loop8c.json`.

## Options

1. `VICTORY_GUARD_BACKOFF=<ms>` (1 = 200). `watch.rs` `Guards::opened` used a fixed rest (`VICTORY_GUARD_HOT`). Now the rest of a block opened again soon after its rest doubles (10 ms base, or the HOT value) up to the cap (`loop8c::next_hot`, pure, tested; without the variable it is the old rule, tested equal). A resting block counts as written at each asking, so no write is lost; the cost is more bytes copied (PREP COPY may rise) for fewer faults and protection changes under the lock. Log: rests grown per frame.
2. `VICTORY_TEXREF_BUDGET_MS=<ms>`. `texture.rs` `refresh_timed`: after the frame's refreshes used the budget (thread time, summed over threads), the "turn"/"hot" hash checks of guarded textures with no write seen are put off to the next frame, at most 4 times in a row per texture (no starvation). Reads of written, partly mapped, `exact` or first-time textures are untouched. Log: checks put off per frame.
3. `VICTORY_PARTIAL_RECHECK=<frames>`. The hard-coded 30 frames between reads of a partly mapped texture. Smaller helps late-filling (black) mips, larger is cheaper. Combine with `VICTORY_PARTIAL_GROW=1`, `VICTORY_TEXTURE_LOOK_MS` (loop 7c).
4. `VICTORY_TEXBACK_MIN_MS=<ms>`. `texback::land` (water read-back into title memory; the BACK column) is skipped for an allocation that landed less than this long ago. The title reads a slightly older wave state. Log: landed / skipped per frame.
5. `VICTORY_RDPRU_INLINE=1` (`victory-loader/src/console_insn.rs`). First fault of `rdpru` with ecx 0/1 patches the 3 bytes to `rdtsc; nop` (same length, same registers and flags), reusing the existing 16-byte atomic `patch`; the emulation answers with TSC (as `crash.rs` already does) so a site's patched and unpatched reads share one timebase. Risks: a later ecx other than 0/1 at the same site, and the counter rate (TSC vs 10 MHz QPC). A real inline stub with a jump was not done: 3 bytes cannot hold a jump and relocating the following instructions needs a decoder.

## Not done, and why

- PREP COPY: `nothing_new`, light refresh, ask-once and front planning already skip unchanged ranges (loops 6-7); a per-list buffer cache would need shadow/journal invariants I could not test without the game. Only option 1 touches this cost, and in the wrong direction for copies (it trades them for faults).
- Reordering the due texture list: `VICTORY_DUE_ORDER=1` already exists in `draw.rs`.
- Re-upload of unchanged textures: `holds`/`unchanged` in `texture.rs` already skip it; option 2 bounds the checks instead.
- Texture streaming lost wakeups: options 3 plus existing `VICTORY_PARTIAL_GROW`, `VICTORY_TEXTURE_LOOK_MS`, `VICTORY_COMMIT_TRICKLE`; no new wakeup path (needs a run to see which one is lost).

## Order to try

`VICTORY_TEXTURE_LOOK_MS=1000`, `VICTORY_PARTIAL_GROW=1` (black textures); then `VICTORY_TEXREF_BUDGET_MS=20`; `VICTORY_GUARD_BACKOFF=1` with `VICTORY_GUARD_REST` (watch "guards lock" and PREP COPY together); `VICTORY_TEXBACK_MIN_MS=33` (look at the boats); `VICTORY_RDPRU_INLINE=1` last.
