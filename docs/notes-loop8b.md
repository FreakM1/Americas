# Loop 8b: fewer calls made by the list translator

Nothing here was run on the card or in the game; `cargo check` and `cargo test -p victory-gpu --lib` only (415 pass; the 2 old `indirect` tests fail on WARP, unchanged). Gains are hypotheses.

## What was already there (read, not redone)

The translator (`list/thin.rs translate`) already has: `VICTORY_UAV_DEDUP`, `VICTORY_STATE_DEDUP` (topology, stencil ref, depth bounds, viewports, scissors, blend factor), `VICTORY_ROOT_DEDUP` (root tables, constants, views, pipeline, index and vertex buffers, by place). The draw path (`draw.rs State::bind/prepare_for`) already skips a repeated heap bind, root signature, pipeline (`host_roots`, `host_pipeline`, `host_heaps`), root arguments (`root_args`, `root_consts`), vertex/index buffers (`VICTORY_IA_DEDUP`) and render-target states (`VICTORY_TARGET_MEMO`). So the "identical re-bind on the host list" skips exist; the gaps found are below.

## Found and implemented (both off by default)

1. `VICTORY_CARRY_CACHES=1` (`loop8b::carry`, glue in `thin.rs`: `Carry`, `Recording::carry`). The title's list is handed over in streams of about 1000 words (`CHUNK`), and every stream started with an empty memory for ROOT_DEDUP and STATE_DEDUP, so the first call on each place of each stream was made even when it repeated the last one of the stream before. A recording's streams are run in order, one thread at a time, so the memory can follow the recording (taken out of the recording at the start of a stream, put back at the end). The translation is then the one of a single long stream: only skips that the two options already make inside a stream, no new rule. It does nothing unless ROOT_DEDUP or STATE_DEDUP (or HEAPS_DEDUP) is on. Counters: log line `streams translated per frame (VICTORY_CARRY_CACHES=n)`, with how many began warm.
2. `VICTORY_HEAPS_DEDUP=1` (`loop8b::HeapsMemo`): a title call that binds the same heaps as the call before it (no reset/close between) is not made. Only difference to making it: a view heap lent by a bind to a list without one stays lent rather than being dropped and lent again. Counters: log line `descriptor heap calls per frame` (seen, left out). Works without CARRY (memory per stream), or with it (per recording).

Tests: `loop8b::tests` (repeat rule, carried memory equals one long stream on a model), `list::thin::tests::carried_memory_leaves_out_what_one_stream_does` (real `RootCache` and `StateCache` on random streams cut every 37 calls: carried equals whole, not carried leaves out no more).

## Considered, not done

- INDIRECT_BATCH beyond `=2`: a batch is ended by a draw whose shaders store to buffers, because those may write arguments, and the shaders' target buffers are not known; keeping the batch past them is not provably safe. Raising the table size (`batch::TABLE`, `SOURCES`) changes the clamp shader and its scratch layout (not testable without the card; the two WARP batch tests already fail here). So only `VICTORY_INDIRECT_BATCH=2` (existing) stays the lever.
- Dead-store removal (a state call overwritten before any draw): state calls only write the in-memory `State` (a few ns each); the cost is in the draws' bind, so the gain would be small and it needs lookahead over the stream.
- Skipping identical viewport/scissor on the host list beyond STATE_DEDUP: they are applied straight to the host list, and STATE_DEDUP already covers them per title call.
- Targets repeat (`OMSetRenderTargets`): each draw still runs `ensure_state` for them, and `TARGET_MEMO` covers the state work.

## Honest expectations

CARRY helps only as far as the streams were cold: with ~1000 words a stream (~150-300 calls) and the draw state spread over many places, perhaps a few percent of the calls that ROOT/STATE_DEDUP would still make; and a skipped state call is cheap (the 6.5 us a call is mostly draws), so the CPU gain is likely small (tens of ms a frame at best, more likely single ms). HEAPS_DEDUP is probably smaller. Not measured; the log lines show the counts. Order to try: `VICTORY_ROOT_DEDUP=1 VICTORY_STATE_DEDUP=1`, then add `VICTORY_CARRY_CACHES=1`, then `VICTORY_HEAPS_DEDUP=1`, with `VICTORY_INDIRECT_BATCH=2` and `VICTORY_UAV_DEDUP=1`.
