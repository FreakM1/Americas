# Loop 7b notes: cost of the list translator (list::thin draw path)

Nothing was run in the game; checks are `cargo check` and `cargo test -p victory-gpu --features diagnostics --lib`
(458 pass; known failures: indirect::tests::host_list_budget_starts_empty_at_each_submission, warp_batch_charges_every_execution;
timeline::report::tests::real_waits_are_recorded_with_who_ended_them is timing-flaky under load, passes alone). All gains are hypotheses.

## Cycle 1: reading, evidence
- Log (anterior.log, 29/11 01:44): 62-67k calls/frame, 323-410 ms CPU, 216-244 lists; 7602 draws/frame of which ~2286 dropped
  (ray-tracing builder stages, off) and ~906 pipelines still being made; 17.5-18.6k CBVs copied "not in place" per frame
  (PORT_CBV is on but not engaged: it needs VICTORY_PORT_CONSTANTS=1, port.rs:78).
- So ~5k draws really run: about 60 us of thread time each (inflated by 11-13 threads on 6 cores). The fixed per-call part is small.
- Already cheap (read, no change): bind's heap/root signature/pipeline compares, constants_same/arg_same, IA dedup, target memo, entry memo,
  fresh table memo, list views (descriptor copies once per list), AddressHash everywhere.
- Instrument distortion found: VICTORY_THIN_PROFILE added 2 shared atomics per phase per draw (8 phases) and VICTORY_THIN_OPS 2 per call, all
  4 threads on the same cache lines. The launcher env had both on. The measured thin time with them on was larger than real.
- Candidates not in my files (hand-off): descriptor/host.rs make_listed does two hash lookups per entry, one CopyDescriptorsSimple per entry
  plus twin, `keep` (mutex + AddRef + retire) per entry: batching with CopyDescriptors is the likely biggest cut of `tables`
  (a fresh table copies all n entries for every draw with a CBV). shadow.rs `found()` does Weak::upgrade + SeqCst fence + drop on a shared
  strong count per find, ~4-8 finds per draw: a per-list memo needs `BUFFERS_CHANGED` exposed (pub(crate) accessor). host.rs scratch_held/defer_constants
  take two locks per CBV.

## Cycle 2: measurement made lean (always on, same behaviour)
- loop6 phase/CBV counters and loop2 per-kind times are thread-local, added up at stream end (loop6::flush_local, loop2::ops_done).
- New with VICTORY_THIN_PROFILE=1: "draws and dispatches bound per frame ... N with nothing set since the one bound before and nothing changed
  in the list (X %)" (the share a skip of the bind could act on) and "tables per frame ...: made afresh, entries, named by a shader, copied from
  list views, constant buffers, repeats, left without a look".
- Test: nothing_set_means_what_the_bind_goes_by_is_what_it_was (400 random streams, 300 set calls each: stable implies the same pipeline,
  roots, vertex and index buffers as at the last bind).

## Cycle 3: VICTORY_LEAN_DRAW=1 (default off)
1. Draw/dispatch/drop counters per thread (draw.rs tally; flushed every 64 and at stream end). Gain ~1 ms (contended atomics). Test: tally tests.
2. root_srv_table / root_uav: slot made earlier in the list is refreshed through the stored reference (no Arc clone+drop per draw). Same call
   sequence by construction; no D3D12-free test possible.
3. depth_bounds and dispatch_mesh: QueryInterface once per list per thread (the cache holds the interface, so the list address cannot be reused).
- Estimate 1-3% of thin CPU; not measured.

## Candidates left out
- Skip the bind of a draw identical to the previous: not implemented. Unsound without more: descriptor words in title memory, host slots remade
  by the view threads (entry_hit guards with quick_made), shadow map changes (BUFFERS_CHANGED), gpu_writes/declare-once of stores. Even a sound
  version still has to validate each entry, saving maybe a third of bind. Decide with the new "identical" percentage.
- State-level topology cache: STATE_DEDUP (loop 3) already filters those calls at the stream level (off in the launcher; test it).
- Trim fresh table entries not named by a shader: unsafe (descriptor arrays, stale descriptors). Counted first (see cycle 2 line).
- Merge retire_resource per thread: lives in host.rs/descriptor (other owner).

## Test order
1. VICTORY_THIN_PROFILE=1 + VICTORY_THIN_OPS=1 (less distorted now): read the draw path phases, identical %, tables line.
2. VICTORY_STATE_DEDUP=1, VICTORY_ROOT_DEDUP=1.
3. VICTORY_LEAN_DRAW=1.
4. VICTORY_PORT_CONSTANTS=1 with PORT_CBV (other owner; biggest CBV lever, needs its own test).
