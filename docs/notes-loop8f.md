# Loop 8f: PREP COPY and BACK bookkeeping

Nothing was run in the game or on the card; `cargo test -p victory-gpu --lib loop8f` (3 tests) and `launcher -Check` only. All gains are hypotheses. Every change is behind a variable and off by default; new logic is in `crates/victory-gpu/src/loop8f.rs`, counters go to the frame line (target `victory_gpu::loop2`). Options: `launcher/options-loop8f.json`.

## Options

1. `VICTORY_COPY_MERGE=1`. `shadow::copy_all` (the CPU copies that make title writes visible) and `take_snapshots` (snapshots before a submission) receive lists of (from, to, bytes). `loop8f::merge` (pure, tested) joins a copy to the one before it when both addresses follow on, keeps the order, drops empty copies, and refuses a join whose source and destination would overlap. Same bytes to the same places. Log: copies in / out, total.
2. `VICTORY_COPY_WIDE_MB=<n>`. `copy_all` went wide (helper threads) only above 4 MiB; this sets the size. Only a timing knob.
3. `VICTORY_DONE_SORTED=1`. `Shadow::copy_back_done` (non-relay path) cleared the pending list with `retain(!ranges.contains)`, quadratic for the thousands of ranges a submission can declare, under the `pending` lock. With 8 or more ranges they are sorted once and binary-searched (`remove_done`, tested equal to the old rule). Log: times used.

## Not done, and why

- Skipping re-copies by byte compare, a per-list buffer cache, non-temporal stores, moving copies off the submit thread: 8c judged the cache too risky; the others change ordering against the title's writes or the shadow/journal invariants and could not be checked without the game. Hash-compare skipping is already done by `nothing_new` / light refresh (loops 6-7).
- Sorting copies to merge non-adjacent neighbours: only valid if no source overlaps another copy's destination; not worth the check before a count of neighbours exists (the merge log gives it).
- `texback.rs`: the minimum-interval skip is 8c's `VICTORY_TEXBACK_MIN_MS`; nothing further that is provably equal.

## Expectations

Honest: unmeasured, small. Merging only helps if the lists hold many neighbours; read "copies merged" first. `VICTORY_DONE_SORTED` helps only if the BACK lock time grows with the range count. Try `VICTORY_COPY_MERGE=1` and `VICTORY_DONE_SORTED=1` together, then `VICTORY_COPY_WIDE_MB=1` (watch it with `VICTORY_AUTO_THREADS`, 8d).
