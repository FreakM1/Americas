# Loop 7a notes: guards, copy statistics, descriptor slots

Nothing was run in the game; only `cargo check` and `cargo test -p victory-gpu --features diagnostics --lib`.
Known failures: indirect (2, old), timeline::report real_waits (flaky in parallel, passes alone).
Evidence is from logs/anterior.log (8.4 fps, 118.8 ms/frame). All gains are hypotheses.

## Cycle 1: guards lock (watch.rs)
Evidence: "guards 250 waits 61.68 ms" a frame, all threads; "424-599 blocks made read-only", "25.4 ms waiting for the guards, 5.9 ms changing protections", 412 guard faults.
- `Blocks::all` / `insert_all` word by word (watch.rs, `guard()` fast path and `protect_here`): replaces a per-bit count and a per-block map lookup under the lock. Always on; test `blocks_are_counted_and_inserted_as_one_by_one`. Gain small (tenths of ms), risk none.
- `forget_hot` (title_memory_changed): was a retain over up to 8192 entries per remap when GUARD_HOT is on; now by block when the range is shorter. Test against retain.
- `VICTORY_COVER_RUNS=1` (`cover`/`protect_aliases`/`protect_alias_run`/`open_in_runs`): one VirtualProtect for a run of blocks that `VirtualQuery` says is one uniform region, else per block. Test `views_covered_and_opened_in_runs_are_as_one_by_one` on real views, both modes; the whole watch suite also passes with the variable set.
- `VICTORY_GUARD_ONE_LOCK=1` (`guard()`): keeps the lock when there are no holes to ask about (was two takings). Watch suite passes with it set.
Discarded: VirtualProtect outside the lock in the fault path (a guard() between the bookkeeping and the call would note the block clean and then it is opened: lost writes; this is the old FAULT_UNLOCKED, high risk); sharding GUARDS by address (too large without a run); coalescing unguard in the fault handler (a fault opens one block).

## Cycle 2: copy statistics and descriptor slots
- copystat.rs: `RANGES`, `COMPARED`, `WHOLE` were one global Mutex+SipHash map noted at every refresh/compare from all refresh threads (diagnostics are on in the play build). Now 32 sets by thread bank with a cheap hasher, merged at the log line. Same totals (test with 8 threads). Gain: removes one contended lock per refresh (~1000s a frame); likely < 1 ms; risk none.
- descriptor/host.rs `HostHeap::dynamic`: slot-by-slot walk with the heap lock held (19357 tables, 9.9 ms searching a frame) replaced by `first_free_run` skipping runs. Same answer (3000 random cases vs the old walk).

## Cycle 3: looked at, not changed
- `shadow::exact` scan on every miss: its log line is absent in the log (asked = 0), not hot here.
- HEAP SYNC (descriptor.rs sync_heaps): already parallel; existing untested knobs `VICTORY_SYNC_IN_PLACE=1`, `VICTORY_SYNC_FINE=1`, `VICTORY_FRONT_PLAN=1` (host.rs) are the next things to measure.
- merge_under_writes (50-120K runs a frame): runs must stay exact (gap bytes may hold shader writes), so no joining; `VICTORY_UNDER_FUSED=1` exists.
- COPY_BESIDE / STORE_BESIDE are 0 in launcher-env.cmd (412 faults a frame); never measured here.

## Variables to test, in order
1. (always on, nothing to set) 2. `VICTORY_GUARD_ONE_LOCK=1` 3. `VICTORY_COVER_RUNS=1`. Read "guards N waits", "blocks made read-only", ms/frame.
