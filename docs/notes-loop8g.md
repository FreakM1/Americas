# Loop 8g: black ground, water and clothes (code review of the texture to SRV path)

Nothing was run in the game or on the card. `cargo check`, `cargo test -p victory-gpu --lib` (439 pass; only the two known WARP `indirect` tests fail) and `launcher -Check` only. All gains are hypotheses. New logic is in `crates/victory-gpu/src/loop8g.rs`; the hooks are a few lines in `descriptor/host.rs`, one in `draw.rs` and one in `loop2.rs`. Options in `launcher/options-loop8g.json`, all default off.

## What a black surface is, in this code

A slot is black when the host descriptor it samples is a null view (reads zeros: black, alpha 0) or a texture whose levels were never written (`texture::zeros`, or a level without tiles). The gray stand-in (`neutral()`, 0x80 everywhere) exists but is only used with `VICTORY_SHOW_AFTER`; every other placeholder path in `descriptor/host.rs` goes through `null_for` / `null_like` / `null_view`, which are black.

## Ranked causes (most likely first), with evidence

1. **Slot made null while its texture is not made yet** (`HostHeap::mirror`, `later` path, host.rs ~3750). A texture view whose object has no host copy is written as a null view and made when first used. Every draw that samples it before then reads black. `kin`/`keep_shown` keep the old view only when the slot already showed another texture, so a first view of any ground/water/clothing texture is black by construction. Counter: "views waiting for a host copy".
2. **Memory streamed out: `texture_slot_gone` -> `unmake` -> `null_for`** (host.rs ~2510, 2870). After `VICTORY_TEXTURE_AWAY_MS` (3 s) with no mapped bytes the slot is made null. If the title unmaps a texture and maps it again later (streaming, ped clothes swapped), the slot is black until the queue looks again. The look is on a back-off of 1, 2, 4 ... frames up to `most` = 256 frames (`draw.rs` ~3122; at 5-9 fps 30-50 s) unless `VICTORY_TEXTURE_LOOK_MS`/`LOOK_ADAPT` is set. A remap notice (`texture_slots_remapped`) should wake it, but the ranges list is cleared when it overflows (`MOST`, host.rs ~946: "STALE[2]" - ranges dropped with no pass), and only one heap takes the ranges: a lost wakeup path that matches "better/worse with streaming". Counters: "slots streamed out", "waiting slots woken".
3. **Host refused the view -> null** (`make_twinned`, `fits`, host.rs ~4490-4557): a typeless texture with a view format 0 (`view == 0 && typeless` returns false), a view of another format family ("view format of another family"), depth-flag mismatches. The caller (`make_at`, `mirror`) then writes `null_for`: black, and only a `once!` log line says why. Counter: "views refused by the host".
4. **Placed texture views with no host texture** (`make_twinned`, `View::Placed`, ~4930): `placed_texture` finds no texture at the address (`resource::texture_at`) and the code returns None; the warn is only emitted when `at != 0 || unordered`, so a descriptor with **address 0** gives a silent null SRV. Counters: "placed views at address 0" / "not mirrored".
5. **Partly mapped / streamed mips** (`texture.rs` `refresh_timed`, `draw.rs` ~3306-3330): a partly mapped texture is looked at again only when more is mapped than at the last upload, otherwise `Told::Later` (the back-off of 2). Large mips can stay zero (black) or low. Already addressed by `VICTORY_PARTIAL_GROW`, `VICTORY_PARTIAL_RECHECK`, `TEXTURE_LOOK_MS` (loops 7c, 8c).
6. **Commit pressure** (`residency.rs`, `admit_texture_pass`): under the reserve the pass uploads nothing, slots stay null/old. Existing switches `VICTORY_COMMIT_*`.
7. **Dark, not black: sRGB views read linear** (`fits`, host.rs ~4551: a typed texture's view takes the texture's own format; the code comment says "reads without its conversion"). If the host copy is UNORM while the title views it as sRGB, the picture is too dark. Not changed here (needs a run to confirm which textures); noted because "black" reports may include very dark ground.
8. Not found as causes: the first-level clamp (`first_shown`/`tiles::show_from`) is correct in the code read; `from_base` and `MipLevels: u32::MAX` do not select an unloaded mip by themselves.

## Options

- `VICTORY_PLACEHOLDER_LOG=1` (counters only). One line per frame-rate line on target `victory_gpu::loop2`, label `PLACEHOLDER TEXTURES per frame`, listing the non-zero counters: null 2D views made, of them gray, null views of other dimensions, neutral stand-ins, draw table entries null, views waiting for a host copy, slots streamed out, views refused by the host, no host copy, placed views at address 0, placed views not mirrored, waiting slots woken. These count descriptors made, not draws. Reading: a high "draw table entries null" or "waiting for a host copy" with black ground points to causes 1/4; "streamed out" with few "woken" to 2; "refused" to 3.
- `VICTORY_GRAY_NULL=1`: `null_for` makes a null view of a 2D texture/2D array as the gray 1x1 texture instead (new `loop8g_null`, no recursion). Hides cause 1-4 visually (gray instead of black). Risk: decals/particles that relied on alpha 0 get alpha 0.5; unordered views, buffers and other dimensions unchanged. Slots with no view at all (`null_view`) are unchanged.
- `VICTORY_WAKE_WAITING=<ms>` (1 = 2000): `TextureQueue::wake_waiting` (test `long_waiting_slots_are_woken_within_a_cap`): every `ms` up to 2048 queue entries with 3 or more looks in a row and nothing ever uploaded are due at the next frame, with a short back-off again; the write is kept so the pass's answer still counts. Cost: one memory query per woken slot per pass (not measured).

## Not done

- "Last good texture" instead of gray when memory is streamed out: the host copy is released with the memory (`unmake`), keeping it means pinning card memory; not safe without a run. `VICTORY_TEXTURE_AWAY_MS` (existing) can be raised to delay it.
- A forced refresh of a partly mapped slot: left to `VICTORY_PARTIAL_GROW` and `VICTORY_PARTIAL_RECHECK`.
- sRGB view conversion (cause 7).

## Order to try

`VICTORY_PLACEHOLDER_LOG=1` first (alone, see which counter is large); then `VICTORY_WAKE_WAITING=1` with `VICTORY_TEXTURE_LOOK_MS=1000` and `VICTORY_PARTIAL_GROW=1`; then `VICTORY_GRAY_NULL=1` to see whether black turns gray (which would confirm a null view as the cause).
