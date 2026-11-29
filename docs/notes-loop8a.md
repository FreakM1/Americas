# Loop 8a: CPU in descriptor handling

Scope: `victory-gpu` (`descriptor.rs` `sync_heaps` and its thread, `descriptor/host.rs` `constant_raw_at`, new `loop8a.rs`). Nothing here was run on the card or in the game; `cargo check` and unit tests only. Gains are hypotheses. The two old `indirect` tests fail on WARP as before.

## What the code does today (read, not measured)

- `sync_heaps` (HEAP SYNC) runs per submission on the `victory-heap-sync` thread, plus "early" rounds every 4 ms while nobody asks. Per heap it hands up to three steps (waiting records, changed pages, slots to make) to a 6-thread pool (`land::each_view`); the pool wakes helpers and waits for them for any `count >= 2`, however little work there is.
- Every descriptor a heap makes is made in a per-thread staging slot and copied with `CopyDescriptorsSimple(1, ...)` (`copy_to`, `copy_from`): single copies by design (the card must not see half-written descriptors, see `staged`), so runs of slots cannot be merged into one copy call without giving that up. Not attempted.
- `constant_raw_at` (port 5, title constant buffers in place) creates a CBV and a raw SRV and clones the buffer reference for every table entry of every draw.

## Implemented (all off by default; new code in `loop8a.rs`)

1. `VICTORY_SYNC_INLINE=<n>`: a sync step with `n` items (pages or slots) or fewer runs on the calling thread, in order, instead of going to the pool. Same work and result. Counters: log line `heap sync steps per frame` (done here / handed over).
2. `VICTORY_SYNC_EARLY_BACKOFF=1`: early rounds wait 2x, 4x, 8x (max 32 ms) after rounds that found nothing; any round that finds something or is asked by a submission resets to 4 ms. Counters: `early heap sync rounds per frame` (made / empty).
3. `VICTORY_CBV_MEMO=count|1`: `constant_raw_at` remembers per slot (buffer address, GPU address, size). With `1`, a repeat on a slot that nothing else wrote since (every `copy_to`/`copy_from` forgets the slot, and a twin write forgets its slot) and that still holds the same resource is skipped (the stride word is rewritten as before). `count` only counts. Counter: `constant buffer views of title memory in place` (asked / same as the slot's). The memo allocates 24 bytes per slot of the heap only when the switch is on.

Tests (`cargo test -p victory-gpu --lib`, `loop8a::tests`): inline decision, jobs run once, backoff arithmetic, mode parsing, memo hit/miss/forget. No GPU test for the skip path.

## Hypotheses

- SYNC_INLINE: a round "finds a dozen pages or so" (comment at `sync_jobs`), so many steps are tiny; the hand-over may cost more CPU than the work. Expected: some ms of CPU per frame off HEAP SYNC (21-40 ms), at the price of a longer step on the one thread when n is large. Try 64, then 256.
- EARLY_BACKOFF: saves wake-ups only in quiet stretches; probably no change in busy frames.
- CBV_MEMO: unknown hit rate; dynamic slots may be assigned afresh for each draw, in which case the share is near 0. Read `count` first.

## How to test

1. Run once with `VICTORY_CBV_MEMO=count` (needs `VICTORY_PORT_CBV=1`) and read the "same as the slot's own" share.
2. A/B `VICTORY_SYNC_INLINE=64`, `=256` against off: HEAP SYNC ms, THR WORK, and the step counters.
3. `VICTORY_SYNC_EARLY_BACKOFF=1`: check the empty-round share and that the "ms waited for" of the heap sync line does not rise.

## Not done

- Merging staged copies into runs (see above), and copying a descriptor from another slot that shows the same view instead of creating it again (needs a per-heap table of made descriptors keyed by view, with twin and stride handling in `mirror`; the biggest likely lever, too invasive without the card).
- `constant_at` (copied scratch constants) always has a new address, so no memo there.
- PREP COPY (not descriptor work) and `list::thin` itself: other loops.
