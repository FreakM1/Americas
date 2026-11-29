# Loop 9i: why the texture queue never drains, and what DROP means

Nothing was run in the game. Evidence is `logs9/run-latest.log` (open world, 15:20-15:33; same size as `run-loop7f-exe.log`, both cut at 9 MB), the code was read, `cargo check` and `cargo test -p victory-gpu --lib` (485 pass; only the 2 old WARP `indirect` tests fail) were run. All gains are hypotheses. New logic is in `crates/victory-gpu/src/loop9i.rs`; options in `launcher/options-loop9i.json`, all off by default.

## Plain-language summary

1. The queue is not stuck on hopeless entries and the "9999" is only the panel's display cap (the log shows 18,000-32,000 slots, 13,000-23,000 due, oldest written 780-870 frames ago). Only 130-1,900 entries are "waiting for memory" (UNMAPPED). The rest are fresh, due, and never served.
2. They are not served because the card "has no room". By the log, 9,702 title textures (7.2 GB of title memory) have no host copy; the card shows 5.76 GB in use of a 6.95 GB budget; "passes that made none for lack of room" climbs from 39 to 1,762 (nearly every pass); and "uploaded so far" goes from 28,103 (15:22, loading) to 31,963 (15:33): about 3,900 textures in 10 minutes. A pass without room refuses every slot that has no host copy yet and holds it back (`draw.rs` `heap_textures`, `!room` branch), so a slot with no host copy is a null view that reads black, for ever. That is where the ~900-1,000 "views waiting for a host copy", ~2,500 "no host copy" and ~1,200 null draw-table entries a frame come from: they are the same slots, counted when descriptors are made.
3. Why the card has no room with 1.2 GB left under the 6.95 GB budget: `resource::room` stops at 90 percent of budget (6.26 GB) counting 1,888 MB "kept for render targets not made yet" (3,072 MB less the 1,184 MB the 708 host targets hold) plus kept buffer room. That reservation was sized for the world's first frame (runs 193-198); in steady state it just blocks about 1.9 GB of textures. This is the cheapest fix: `VICTORY_QUEUE_ROOM_SHRINK` (or the existing `VICTORY_CARD_ROOM_FOR_TARGETS_MB`, `VICTORY_TEXTURE_ROOM_PERCENT`, `VICTORY_LEVELS_ON_DEMAND`).
4. Even so the title's textures (7.2 GB missing + 2.2 GB made) are more than a 6.95 GB card holds: the queue cannot fully drain on this card at full resolution. Only mip-limited copies (`VICTORY_LEVELS_ON_DEMAND=1`, already there) or eviction of host copies not sampled any more can close that. The title's slot-level "sampled recently" information does not exist for textures picked by index (no draw reads them through a table), so a true "sampled by recent draws" priority is not possible; the closest signal is the slot a draw's table copy asked for while it had no host copy, which `VICTORY_QUEUE_WANTED` uses.
5. Commit pressure also caps the pass: the PC had 2.0-4.0 GB of commit left (`pressured` since 15:22:47: 64 MB a frame at most, 16 MB when under 1.5 GB). At 0.8 frame/s that is about 50 MB/s at best, so even with room the drain of 7 GB would take minutes (see 7c/8c switches).
6. DROP: see below. The big constant part (about 930 a frame) is the ray-tracing resolve passes the code leaves out on purpose (no BVH), mislabelled "being made" in the diagnostics list; they do not explain missing geometry (compute lighting). The ones that do cost the picture are 3-6 compute shaders that do not translate (1 dispatch each a frame), among them the water's tiled light.

## Evidence

Queue (from the "textures picked by index, the queue" lines, 5 s apart):

| time | slots | due | waiting for memory (looks>0) | oldest due written (frames ago) | uploaded so far |
|---|---|---|---|---|---|
| 15:22:37 | 1,973 | 36 | 1,955 | 578 | 28,103 |
| 15:24:09 | 19,790 | 13,441 | 1,796 | 53 | 30,134 |
| 15:27:58 | 25,194 | 15,406 | 763 | 354 | 31,096 |
| 15:30:11 | 32,565 | 21,487 | 423 | 615 | 31,724 |
| 15:33:31 | 18,923 | 14,553 | 135 | 867 | 31,969 |

Card: `the card: 2022 MB in use of a budget of 7124 MB` (before the world) to `5760 MB ... 6951 MB`; `passes that made none for lack of room: 0 -> 1762`; `9702 title textures have no host copy yet (7187 MB of title memory); host copies the host renders to or writes: 708 alive 1184 MB; host copies the title fills: 22079 alive 2228 MB`. First `textures picked by index: the card has no room for more; they wait` at 15:22:44, right after the world began (and `host memory pressure: limiting texture prefetch` at 15:22:47, commit 4.0 GB left; at the end 2.0 GB).

Counts the F3 numbers come from: `TEX QUEUE`/`DUE`/`UNMAPPED` are `HEAP_TEXTURES_QUEUE[0..2]` clamped by `min(9999)` in `host/panel.rs` (the clamp is display only).

### How the queue works (code)

`TextureQueue` (`descriptor/host.rs`): a map slot -> `Waiting {due, written, write, looks, mapped, checked}`. Slots are inserted when the title writes a texture view (`written`), or when memory under them is mapped/unmapped/written (`changed`, resets looks and due = next frame). `HostHeap::texture_slots_due_known` takes the due ones, at most 4,096 a pass, in the order `Due::order`: the ones looked at before (`again`), then the others newest-write and oldest-write in turns. The pass (`draw.rs` `heap_textures`) serves them within a byte cap (commit rules), a time (250 ms, x3 on a backlog) and, with no room, a count (1,024 refused, then it stops). The pass runs on the thread that records a list (a few times a frame; `passes that made none for lack of room` rose about 3 a second), under no extra lock of its own except the queue's.

Per slot a pass does: view read, `mapped_bytes` query; not mapped -> `Told::Later` (back-off 1, 2, 4 ... up to `most` frames = 16-256; `VICTORY_TEXTURE_LOOK_MS` makes it clock time); partly mapped and no more than before -> `Later`; otherwise, with no room and no host copy -> `Told::Held(frame+most)` (not served until the card has room, `texture_slots_room`, or `most` frames, at 0.8 fps up to minutes); with room: make host copy, stage, upload.

Re-queue without progress: yes, but it is cheap and bounded. A slot with no memory costs a view read and a mapped-bytes query once per back-off step (so 1,800 hopeless slots at a 256-frame cap are about 7 looks a frame); a held slot costs the same once per `most`. `changed` (a range mapped or written under the view; 14,754 slots by it in 10 minutes) resets both, which is right: the memory did change. A cap with exponential back-off already exists; what does not exist is a bound on the order. A hopeless entry (looks > 0) is in `again` and is served before every fresh slot when it falls due. With 130-1,800 of them due rarely this is a minor effect, which is why `VICTORY_QUEUE_HOPELESS` is only an order switch and not a drop.

Who services it: the thread recording a list, not a dedicated one. TEX REF 5-49 ms is the refresh of the textures read through tables (separate from this queue).

## DROP

`DROP` = draws and dispatches counted by `tally(T_DROPPED)` in `draw.rs`: any draw whose `prepare` fails (no host pipeline, descriptor table found no free slots, a root view not set, no vertex or index buffer) and every dispatch/indirect left out. F3 labels (with `VICTORY_DROP_WHY=1`, `count_drop`, `pipeline::drop_kind`): RT = a stage of the ray-tracing structure builder while it is off; OUT = pipeline left out on purpose (`left_out`: `CS_RaytracingResolve` without BVH, ray activation, `VICTORY_LEAVE_OUT`, `VICTORY_WATER_SKIP`); MK = still being made (made cell empty); NO = made and refused (shader does not translate); OT = it has a host pipeline and the draw was dropped for another reason in `prepare`/`bind`.

From the log (`dropped N.0/frame without a host pipeline: <why>`):

- 923-940 a frame, constant for 8 minutes, "being made" with `PIPES 0` (nothing queued): these are the `CS_RaytracingResolve` pipelines the code leaves out on purpose (`left_out`, "~1,000 CS_RaytracingResolve" in `make.rs`; the sun-fallback trace line lists `CS_RaytracingResolve:indirect issued=540689`, and "924 indirect" is the frame-line count). The diagnostics `make::missing` printed "being made" for them because it did not look at `left_out`; fixed (diagnostics text only: "left out on purpose: ..."). They are compute passes: they do not remove geometry.
- ~200 a frame: a stage of the ray-tracing structure builder, off (`VICTORY_BVH_BUILDER`).
- 1 a frame each of the compute shaders `02384a60fda6f2d0` (decal defrag), `5dc3b25986622949` and `6f225b641c5b0708` (the water's tiled light), `a10179ab7eda0dc3`, `926c46bab3b86bd6`, `6b82bc7d22016cb5`: "shader does not translate ... no wave32 lowering for this wave64 program" (NO). These are likely related to dark water and decals, not to missing meshes.
- Graphics draws dropped for another reason (OT, e.g. "a draw whose descriptor table found no free slots", index buffer missing) appear in the log only as `once!` warnings; the one dispatch warning seen was a single "dispatch without a host pipeline". The log has no sign of a mass of dropped graphics draws.

Does it explain missing geometry? By this log no: the constant 800-930 are left-out compute passes. Missing ground/water/clothes are the null texture views above (geometry is drawn, the texture reads black).

## What changed (all off by default)

- `VICTORY_QUEUE_LOG=1`: counters, line `TEXTURE QUEUE ...` on `victory_gpu::loop2`: true length, due, never looked at, waiting for memory, in part, hopeless, held for room, oldest age; per frame passes, passes on a card without room, slots taken, looked at, cut by budget, put back (not mapped / no more mapped), refused (no room); and the null views made by cause (the loop 8g causes, counted here too, without needing `VICTORY_PLACEHOLDER_LOG`). Hooks: `draw.rs` (7 one-line counts), `loop8g::count`, `loop2.rs`.
- `VICTORY_QUEUE_ROOM_SHRINK=<s>` (1 = 60): `resource::targets_room_kept` goes through `loop9i::shrink`: when the host's target bytes stood still (within 64 MiB) for `s` seconds, the kept room is a quarter. Pure `shrunk` tested.
- `VICTORY_QUEUE_WANTED=1`: `HostHeap::mirror` (later path) notes the slot; `Due::order_ranked` puts slots noted in the last 8 frames first within their kind.
- `VICTORY_QUEUE_HOPELESS=<n>` (1 = 6): `Due` has a third kind, served after the others, for entries with `looks >= n` and nothing uploaded. Tests: `hopeless_entries_are_served_last_and_wanted_ones_first`, `hopeless_entries_do_not_take_the_place_of_a_capped_pass`, `the_extra_census_counts_hopeless_held_and_new`, plus `loop9i` unit tests.
- Diagnostics only (no switch): `make::missing` says "left out on purpose" instead of "being made".

## Not done

- Dropping hopeless entries: a dropped slot would have to be re-queued by every wake path (`changed`, `written`); the existing back-off already makes them cheap, and the data says they are not the blocker.
- Evicting host copies that no draw samples any more to make room (needs sampled-by-draw tracking for bindless slots; `VICTORY_LEVELS_ON_DEMAND` is the existing lever for the card being smaller than the title's textures).
- Lifting the commit-pressure cap (64 MB a frame): `VICTORY_PREFETCH_PRESSURE_MB`, `VICTORY_COMMIT_ADAPT`, `VICTORY_COMMIT_RESERVE_MB` already exist (loop 7c).

## Test order (same spot in the open world, one change at a time)

1. `VICTORY_QUEUE_LOG=1` alone. Read `passes ... of them on a card without room` against `passes`, `refused, no room`, and the `held back for room` count. If most passes have no room, the cause is the card line, as read here. If not, look at `put back, memory not mapped` and `hopeless`.
2. `VICTORY_QUEUE_ROOM_SHRINK=1` (watch the card line `the card: .. MB in use of a budget`, `passes that made none for lack of room` and `uploaded so far`; watch frame time and the "host memory pressure" lines). Compare with the existing `VICTORY_CARD_ROOM_FOR_TARGETS_MB=1024` and `VICTORY_TEXTURE_ROOM_PERCENT=94`.
3. `VICTORY_LEVELS_ON_DEMAND=1` (existing) if the card still fills: the queue only drains if copies take less than the title's full chains.
4. `VICTORY_QUEUE_WANTED=1`, `VICTORY_QUEUE_HOPELESS=1`, `VICTORY_COMMIT_ADAPT=1`, `VICTORY_TEXTURE_LOOK_MS=1000`.

## Honest expectations

If the card line is what the log says, step 2 should let about 1.4-1.9 GB more host copies be made (a few thousand textures), the queue's due count should fall and the "views waiting for a host copy" with it: some of the black ground and clothes should come back. It will not empty a 9.7k-texture backlog of 7.2 GB on a 6.95 GB card, and the commit cap (64 MB a frame under pressure) paces it. The order switches only matter once the pass can serve part of the queue. The 3 compute shaders that do not translate (water light, decal defrag) are a separate problem this loop does not touch.
