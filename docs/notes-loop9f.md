# Loop 9f: cross-list descriptor table sharing, counters and analysis

Nothing was run in the game. New code: `crates/victory-gpu/src/loop9f.rs` (counters and a probe only), small hooks in `draw.rs State::tables`, `queue.rs` (a frame tick), `loop2.rs` (log call). Options: `launcher/options-loop9f.json` (`table_split`, `table_probe`), loaded by `Freak-Launcher.ps1`.

## Plain-language summary

I did NOT implement the sharing itself. Reading the code, a shared table cannot be made safe by key and reference count the way 9e's root slots were, because what a list does for a table is more than making slots: for every entry it also runs `readable` (barriers, staging uploads, state of the texture or buffer for THIS list's epoch), keeps the depth-test flag, tracks the title's own slots as "tabled", and defers constant copies to its own submission. A shared table would save only the slot ask and the entry descriptor copies (the `TableAsk` and `TableEntries` parts) and the per-list `readable` pass would have to stay, for every entry, in every list. And the key cannot be the title's record words alone: the host view a record resolves to depends on the host resource version now (twin remaking). So I implemented what the brief allows for the risky case: counters on target `victory_gpu::loop2` and a probe that measures the upper bound of the cross-list hit rate, so the next loop can decide with a number instead of a guess.

## Switches (default off)

- `VICTORY_TABLE_SPLIT=1`: line `TABLE SHARE per frame`: tables asked for (not in the list's `fresh_tables` yet), repeats inside the list (private hits), made, refused (no slots), not shareable by the plan and why (constant buffer entry, UAV entry, entries picked by index), and entries of those.
- `VICTORY_TABLE_PROBE=1` (implies the split): for tables shareable by the plan, a 64-bit hash of (entry count, title heap, record words of all entries in order; not the table address) in a 16-shard map with (frame, first maker list). The line then says how many were: again in the same list at another address; made by another list in the same frame (the cross-list hit a share could get); seen only in an earlier frame (not a hit: slots go back when the list has run); new. And a hit rate of shareable and of all made. Upper bound: the record words name a view and a generation, not the host resource now behind it; the hash is 64 bit; a shard past 65,536 entries is emptied (undercounts). The probe costs a read of the entries and one short shard lock per shareable table, so it moves the frame time itself; use it for rates, not for timing.
- Tests (`loop9f::tests`): reasons in priority order, the probe's four answers, 4 threads racing on 5,000 contents in one frame (exactly one first maker per content, 15,000 hits), counters off without the switch.

## Why the sharing was not built (from the code)

1. Per-list work stays. In `State::tables` a fresh table makes, per entry: `make_listed` (copy of a per-recording view slot) or `view` + `make_at`, then `readable(list, kind, &view)` (residency, barriers and uploads for this list's epoch), `texture_slot_tabled`/`mirror_after` on the title's own slots, and the `TESTED_DEPTH` flag the draw's depth test reads. All of it is per list and per draw state. A shared table must still run the `readable` pass over its entries in each list (a cheaper `known_entry` path exists inside a list, with `entry_memo`), so a hit saves the ask (arena-cut, already cheap after 9a) and the descriptor copies (9d batches them), not the whole 3.5 s.
2. Key. The record words (tag, view, generation) say which title view, not which host object. `descriptor::view` resolves them to `View::Shader(resource, ...)` or a placed texture each time; `resource.rs` versions and twin remaking can change the host resource or its format/range under the same words. A safe key needs (host resource pointer, version, format, range) per entry, which means resolving every entry first: the cost the share wants to avoid. The probe's hash is therefore an optimistic bound.
3. Lifetime. A slot of the table belongs to the list's arena block (9a) and is released in `tables_done`; the ring wraps. A shared table needs its own slots (like 9e's direct `host.dynamic(n)`, not the arena), a count of lists that hold it, release at the last `tables_done`/`Drop`, and every host resource it names kept alive (`keep` per slot) until then. In 9e that was one slot with one buffer; here it is n entries, some replacing resources (retire rules).
4. What cannot be shared at all: any table with a constant buffer entry (bytes copied per submission into scratch, `defer_constants`), UAV entries (writes tracked per list), entries picked by index (span depends on root constants). The plan flags give these cheaply (`has_cbv`, `has_uav`, `indexed`); entries of an unused index that hold a constant are not seen by the flags (so some "shareable" tables would turn out not to be).
5. Races. Publish-after-write plus a reference count is as in `loop9e::Share` and is testable; the hard part is that a loser of a race must give back n slots and the winner's table must be fully written (all copies flushed, `flush_listed_copies` is per call end) before it is published, i.e. publish only after the batch flush, while the maker still uses it.

## Potential hit rate (what the code allows, not measured)

The open world makes 17-20k fresh tables a frame, 6.5 entries each, 4 translator threads each recording many lists. Constant buffer tables are the common case for per-draw tables in this title (each draw binds its own constants), and `needs_snapshot` also marks a group when the title's table was rewritten. So the share of shareable tables may be small. The mesh-heavy world also repeats texture/geometry tables across lists (same material, same streams), which is where a hit could come from. I cannot say the number without running: the log line `cross-list hit rate of shareable tables` and the `not shareable` rows give it directly.

Rule of thumb for the next loop: only if `made by another list this frame` is above about 40 percent of made tables AND the not-shareable rows are small is the sharing worth its risk; even then the gain is bounded by the ask plus the entry copies (the `TableAsk` and `TableEntries` parts of `loop9b`), not the readable pass.

## Test order

1. `VICTORY_TABLE_SPLIT=1` with the 9a baseline: read made/refused and the not-shareable reasons.
2. `VICTORY_TABLE_PROBE=1`: read the cross-list hit rate. Compare with `loop9b` TableAsk/TableEntries us to bound the possible saving.
3. If both numbers are good, design the sharing as in point 3 and 5 above.

## Honest expectations

No speed change from this loop (counters; the probe slows itself). Its value is the number that decides whether cross-list sharing is worth building. My expectation without data: a modest shareable fraction (constant buffer tables excluded) and a modest cross-list hit rate; a real implementation would save at most the ask and copy part of the 3.5 s, not the readable work.

## Checks

`cargo test -p victory-gpu --lib` (the 2 old WARP `indirect` tests fail as before), `cargo check -p victory --features play --profile diag`, `launcher -Check` OK.
