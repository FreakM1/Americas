# Loop 7d: threads, locks and scheduling (6 cores, 6 threads)

Nothing was run in the game and no exe was built. Checked with `cargo check` and `cargo test -p victory-gpu --features diagnostics --lib` (469 pass; the 2 known failures `indirect::tests::host_list_budget_starts_empty_at_each_submission` and `warp_batch_charges_every_execution` remain). Every gain below is a guess until measured.
Marks: [LOG] number from the logs and the loop 2/6 notes; [CODE] read in the code; [GUESS].

## 1. Thread map

| Thread (name) | How many | Priority | Where it is placed | Works when |
|---|---|---|---|---|
| the title's threads (recording lists, guest) | ~5 busy | the title's (high) | process default | all frame; ~55 of ~125 ms recording lists [LOG] |
| `victory-list-N` (`list::thin`) | `VICTORY_THIN_THREADS` (code default 8, launcher 4) | normal (`THIN_PRIORITY`) | `keep_many_on_fast_cores` (nothing on equal cores) | while the title records; ~360 ms CPU/frame [LOG] |
| `victory-submit` | 1 | above normal (`SUBMIT_PRIORITY`, default 1) | `keep_on_fast_cores`, `VICTORY_LANE_CORE` | prepares and sends submissions; critical path (SUB 70-126 ms at F3) [LOG]; waits on a condvar, 1 ms timeout polls while entries are blocked [CODE `queue/behind.rs serve`] |
| `victory-relay` | 1 | normal | fast-core ask | lands flights, waits for the card |
| `victory-late-wait` | 1 | normal | fast-core ask | resets lists (43 ms/frame) and settles flights |
| `victory-heap-sync` | 1 | above normal (helper) | none | heap records every 4 ms (`VICTORY_HEAP_SYNC_EARLY`) |
| `victory-wide-N` (`shadow::wide`), `land` pools, under/view threads | `UNDER/VIEW_THREADS` 3 | above normal (`HELPER_PRIORITY` on) | fast-core ask | spread the submission's own work; the submitting thread waits for them |
| `PIPELINE_WORKERS` | 3 | per `pipeline/make.rs` | none | shader/pipeline compiles |
| DStorage workers | 6 (core count) | normal (`DSTORAGE_PRIORITY`) | none | streaming |
| `victory-texback`, `victory-picked` (below normal), timeline, sample, card-clock, ask-early | 1 each | | | light |

Critical path per frame [LOG loop 2]: title records lists -> translators write them to host lists -> submitting thread plans steps and sends (46 ms user + 5 kernel inside, 11 ms planning before the lock) -> card runs; the card idles ~30 ms a frame waiting for the CPU. In the 55-125 ms window the title (~5) + translators (4) + submit (1) + relay/under/view (1-3) are 11-13 runnable threads on 6 cores [LOG, loop 6].

## 2. Contention found

- **`VICTORY_LANE_CORE` does nothing on this CPU** [CODE]: `cores::ask` returns before it registers a thread when no core is "fast" (one efficiency class, one cache size), and `settle` (the only user of the lane core) runs only from `ask`. The log has no "kept on the fast cores" line either [LOG, anterior.log]. So the Belobug's "worse on 6c/6t" cannot be re-evaluated with it here: a different mechanism was needed (below).
- Per CBV, `scratch_held` takes the list's `scratch` mutex, calls `host()` (a `OnceLock` read) and `GetGPUVirtualAddress` (a driver call), and `defer_constants` takes the `deferred` mutex: 2 uncontended locks (~20 ns each) per CBV, ~17,700 CBVs/frame, so ~0.7 ms of locks [GUESS] out of ~360 ms. Not a lock problem; the big costs there are the 4 driver calls in `constant_at` (loop 6, 3.2).
- Guards lock: 36-62 ms/135-250 waits per frame [LOG] is the title thread blocked on a tracker lock whose owner is likely preempted on a saturated CPU [GUESS, loop 2]: fewer runnable threads is the lever, not that lock.
- Spin/waits: our own code has no busy spin on the hot path. `WAIT_BACKOFF`/`MWAITX_SLEEP` live in `victory-loader` `console_insn.rs` (the title's `mwaitx` loops; not in this scope): if the title's idle waits spin, they are a candidate for the 98-100 percent [CODE, GUESS]. `frame.rs` sleeps only for the frame limiter.

## 3. Implemented (all off by default; `launcher/options-loop7d.json`)

1. **`VICTORY_SUBMIT_CORE=1|2`** (`cores.rs place`, `split_cores`; hooked at the top of `cores::ask`, so nothing changed in `queue/`): on a CPU of equal cores (>= 4), the submitting thread gets the highest-numbered core (core 0 tends to take the interrupts). 1: `SetThreadIdealProcessorEx` only (a hint). 2: also `SetThreadSelectedCpuSets` for it and `SetProcessDefaultCpuSets` to the other cores for every thread without its own selection (the title's too). With two kinds of cores nothing is asked (use `VICTORY_LANE_CORE` there). Tests: `loop7d_tests::*` in `cores.rs` (6x1 and 6x2 layouts, too few cores, two classes).
2. **`VICTORY_SPREAD_THREADS=1`**: the other threads that ask for a place (translators, relay, late-wait, helpers) get ideal processors in turn on the other cores. Needs `SUBMIT_CORE`.
3. **`VICTORY_THREAD_PLAN=1`** (`loop7d::plan_default`, used by `loop2::priority_of`): submit highest (2), relay above normal (1), late-wait below normal (-1). Each `VICTORY_*_PRIORITY` still wins. Test: `the_plan_names_the_three_threads_only`.
4. **`VICTORY_THIN_ADAPT=1`** (`loop6::Gate::following_load`, `loop7d::next_cap/tick`): the number of translating threads allowed at once moves between `VICTORY_THIN_ADAPT_MIN` (3) and `VICTORY_THIN_THREADS` by the system CPU use over 0.5 s windows (>= 95 percent: one less; < 85 percent with work turned away: one more; else unchanged), read with `GetSystemTimes`. No change in `thin.rs`: the gate already existed (loop 6). `VICTORY_THIN_ACTIVE` set wins. Tests: bounds, hysteresis, `busy_percent`, `GetSystemTimes` readable, the existing gate tests. Hypothesis: with the CPU saturated, 3 translators leave the title and the submitting thread more time; the risk is more lag in "lists finished translating after the title closed them".
5. **`VICTORY_SCRATCH_FAST=1`** (`host.rs scratch_held/scratch_fit/room`): while the chunk in use has room, no `host()` look, no `GetGPUVirtualAddress` (the chunk keeps its address, `Chunk::gpu`), one lock. The placement loop is now the function `room`, shared with the old path; test `room_is_what_the_old_loop_found` compares it with the old loop on a grid of cases. The two locks per CBV stay two: fusing `scratch_held` and `defer_constants` needs a new call at `draw.rs:4634`, which belongs to another scope (suggested: one `scratch_constants(len, src, slot)` taking both in one place; ~0.3 ms [GUESS]).

## 4. Variables to test, in this order (one per round, same pier spot; read ms/frame, SUB, CPU percent, "lists finished translating ... after")
1. Baseline, then `VICTORY_THIN_ACTIVE=3` (loop 6) as the reference for the adaptive one.
2. `VICTORY_THIN_ADAPT=1` (log lines "translating threads allowed at once follow the load").
3. `VICTORY_THREAD_PLAN=1`.
4. `VICTORY_SUBMIT_CORE=1` (+ `VICTORY_SPREAD_THREADS=1`), then `VICTORY_SUBMIT_CORE=2`.
5. `VICTORY_SCRATCH_FAST=1` (small).
6. Combinations only of those that helped. `VICTORY_LANE_CORE=1` is useless here.

## 5. Risks
- `SUBMIT_CORE=2`: the core idles whenever the thread waits for the card (about 30 percent of the time at 6-9 fps) while everything else has 5 cores; the Belobug found the lane worse on 6c/6t (from the task; not re-measured). `SetProcessDefaultCpuSets` is process-wide (DStorage workers and driver threads without a selection too).
- `THIN_ADAPT` reads whole-system CPU (another program at 100 percent also lowers the number of translators).
- `THREAD_PLAN`: late-wait below normal can delay list resets (lists back to the title's pool).

## 6. Left out
- Pinning translators to cores one by one (the scheduler does better with a hint); spin before park (loop 2); changing the title's own priorities/affinities; evaluating `WAIT_BACKOFF`/`MWAITX_SLEEP` (`victory-loader`, not in scope; worth a round at the pier); fusing the two CBV locks (needs a `draw.rs` edit); `apps/victory/src` has no thread or priority code; `lib.rs` only got the module line; `launcher/Freak-Launcher.ps1` does not list `options-loop7d.json` (not edited).
