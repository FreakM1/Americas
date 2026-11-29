# Loop 8e: cost of one translated call

Nothing was run in the game or on the card; `cargo check`, unit tests (`cargo test -p victory-gpu --lib`: only the two known WARP `indirect` tests fail) and `launcher -Check` only. All gains are hypotheses, unmeasured. New code: `crates/victory-gpu/src/loop8e.rs`; counters on target `victory_gpu::loop2` ("target-binding calls per frame"). Option file: `launcher/options-loop8e.json`.

## Read, and found already done (not redone)

`list::thin::translate` already counts into locals and adds up at stream end, keeps its dedup memories per thread, allocates nothing once warm. The draw path's hash maps (`fresh_tables`, `root_*_slots`, `refreshed`, `made`, ...) already use `host::AddressHash`. Interface clones (`SetDescriptorHeaps`) happen only when the heaps change. Span and profile macros are one `OnceLock` read when off. `shadow::find_any` has the quick path. No tracing macros sit in the per-call path (only `once!`/warn-once).

## Changed (same result as before, no switch)

1. `list.rs` `state::targets`: no `Vec<u64>` per call. Up to 8 range handles are made on the stack (`loop8e::ranged`, tested equal to the old `Vec`); the non-range case passes the title's slice instead of `to_vec()`. A `Vec` is made only for more than 8 (never from the thin path). Counter: calls without / with an allocation.
2. `host.rs`: the per-list `states` map (asked by `HostList::transition` for every render target and every texture a draw reads) and `twins` map use `AddressHash` instead of the randomised SipHash. Equivalent: a `RandomState` map has a different order from map to map, so nothing correct can depend on it.
3. `resource.rs`: `twin()` (asked for every texture a draw reads, most have none) reads through `hosted_with` under the lock instead of cloning both `Arc`s of the host copy and twin and dropping one: two atomic operations less per call. `hosted` is unchanged in result.

## Behind a switch (off)

`VICTORY_LEAN_COUNTS=1`: the frame-line counts of draws and dispatches (`list::take_counts`) are thread-local and handed over every 256 counts and at the end of each stream (`thin::translate`), instead of one shared atomic addition per draw. Only the log counts can lag by a few; nothing else reads them. Without the switch the old code runs.

## Not done

- One lock of the draw state per list instead of per call (`with_state` takes `State`'s mutex at every call, ~20 ns uncontended): the translating thread would have to hold the guard across `run_plain`, and the `list` host-list is retaken inside; a restructuring I could not test.
- `HostList::changed_something` takes its epoch from one global atomic counter (`next_epoch`), a shared line at every state change. Epochs must stay unique across lists; per-thread blocks would keep that but change their order across threads, which `epoch` comparisons may not tolerate. Left.
- `descriptor/host.rs` `by_slot`/`first`/`sizes` (SipHash): not on the per-call path as far as read; `sizes` has `[u32;14]` keys that `AddressHash` would hash byte by byte (slower).
- `Root::Constants(Vec)` in `set_constants` is reallocated when a slot flips between table and constants; reusing the vector needs a layout change of `Root`.

## Expectation

Honest: small. Items 1-3 and the switch remove roughly 2-4 atomic operations and one malloc per affected call; at ~55-66k calls/frame that is likely well under 5% of the 330-410 ms, probably 1-5 ms. The bulk of the 6.5 us per call is in the draw preparation (tables, shadows, state transitions), which loops 6-8a already went through. Measure with `VICTORY_THIN_PROFILE=1`, then `VICTORY_LEAN_COUNTS=1`.
