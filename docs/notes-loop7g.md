# Loop 7g: GPU waits (barriers and the indirect clamp)

Scope: `victory-gpu` (`list.rs` barrier call, `indirect.rs` single clamp, new `loop7g.rs`). Nothing here was run on the card or in the game; `cargo check` and unit tests only. Gains are hypotheses.

## What the code does today (read, not measured)

- Title barrier groups (`list::barrier_groups`, `thin` op `BARRIER_GROUPS`) and pipeline syncs (`list::sync`) each become ONE D3D12 `ResourceBarrier` with a null-resource UAV barrier (a wait for every earlier shader write). The group's contents are ignored (in `thin` mode only the count is kept), so no narrower wait is possible without new data. CPU cost per call is small (0.3 us in the loop 6 table: about 0.26 ms a frame for 857); the cost is the GPU drain, which cannot be seen from the CPU.
- `VICTORY_UAV_DEDUP` (loop 2, `list/thin.rs`) already leaves out a wait that directly repeats the one before it with only state calls between. `thin.rs` is out of this loop's scope, so its list of "state only" calls (`ONLY_STATE`) was not extended.
- The title's legacy `barrier()` call (`list::barrier`) turns each barrier into a host entry, and adds one null UAV entry if any barrier names a buffer. So one call can carry several UAV entries (per resource, plus the null one).
- Indirect clamp: the title's executions are clamped in batches (`indirect::batch`, `VICTORY_INDIRECT_BATCH`, default 1). A batch pass is: one call [UAV wait, scratch to UAV], dispatch, one call [scratch to INDIRECT_ARGUMENT] (no second wait; its comment says so). The 180 clamps a frame seen in the log are those passes. A clamp of one execution (`record_clamp_as`, used for records with a count buffer or with `VICTORY_INDIRECT_BATCH=0`) has a second [UAV wait, scratch to INDIRECT_ARGUMENT] call.

## Implemented (all off by default)

1. `VICTORY_BARRIER_FUSE=1|2` (`list::fuse_waits`): in one `ResourceBarrier` call, UAV entries covered by another entry of the call are dropped.
   - 1: a null (all resources) entry covers per-resource entries; equal entries become one. Waits for exactly the same set; transitions untouched.
   - 2: two or more UAV entries become one null entry (waits for a superset, could stall longer).
   - Model test `list::fuse_tests`: 4000 random calls (transitions with required before-states, waits on one resource or on all) against a model of resources with unwaited writes. Checks: transition states and legality equal, writes left unwaited are a subset of the original's, equal for level 1, at most one wait for level 2, calls with fewer than 2 waits unchanged.
   - Counters: log line `title barrier calls per frame (VICTORY_BARRIER_FUSE=n)` with entries made and entries given to the host.
2. `VICTORY_CLAMP_LEAN=1` (`indirect::record_clamp_as`): the single clamp skips its second UAV wait, as the batched pass already does. Reasoning: the transition of the scratch buffer UAV -> INDIRECT_ARGUMENT orders the pass's writes to it; the other written buffer, the budget, is read only by the next clamp (which starts with a UAV wait) and by `card_budget_out` (which first transitions it UAV -> COPY_SOURCE). Log line counts such clamps. Not covered by a GPU test; the existing WARP tests exercise only the default path.

## Not done, with reasons

- Extending dedup across more call kinds (copies, targets, clears) needs `list/thin.rs` (`ONLY_STATE`, `uav_repeats`): out of scope. Suggest to its owner: let a clamp read `Recording::uav_open` (last call was a wait and only state calls since) to skip the clamp's own first UAV wait, which would be redundant right behind a title wait. Needs care: it is only valid if the host wait really was recorded (not itself deduped away to an earlier one; that is still fine since a deduped wait means an earlier one is open).
- Grouping the batch passes further (fewer than 180) is decided in `draw.rs` (`VICTORY_INDIRECT_BATCH=2` ends a batch only at a wait or draw). Not touched. That option exists and is untested here; it is probably the biggest lever on the 180 clamps.
- Enhanced barriers (`ID3D12GraphicsCommandList7::Barrier`): the host resources are created with legacy states and the host tracks states per resource; switching needs `CreateCommittedResource3`, layouts for textures and a device-wide change across `host.rs`, `draw.rs`, `texture*`. Out of scope and untestable without the card. A buffer-only global barrier would equal the null UAV wait anyway.
- Narrowing the title's waits by the contents of the barrier groups (`VICTORY_BARRIER_LOG` data) is not possible yet: no shape data was in the logs available here, and `thin` drops the group pointer.
- No exact-duplicate transition removal: `HostList::transition` already returns nothing when a resource is in the wanted state.

## Tests

`cargo test -p victory-gpu --lib` new tests pass (`list::fuse_tests`, `loop7g::tests`). Known failures, unchanged and unrelated to this change: `indirect::tests::host_list_budget_starts_empty_at_each_submission` and `indirect::tests::warp_batch_charges_every_execution` (both read the clamp's budget back on the WARP software adapter and find 0 where a charge is expected; the clamped records themselves compare right, so this looks like WARP/driver behaviour with the budget atomics, not the clamp's barriers; not investigated further).

## Order to try

1. `VICTORY_BARRIER_FUSE=1` (look at the log line: if entries made equal entries given, it has no effect and nothing more to gain here).
2. `VICTORY_CLAMP_LEAN=1` (the log line shows how many single clamps there are; if 0, no effect).
3. `VICTORY_BARRIER_FUSE=2` last: only if 1 showed several waits per call.
Together with `VICTORY_UAV_DEDUP=1` and `VICTORY_INDIRECT_BATCH=2` (existing).
