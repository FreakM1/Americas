# Loop 9c: other contention between the translating threads

Nothing was run in the game. Checked with `cargo test -p victory-gpu --lib` (456 pass; the 2 old WARP `indirect` tests fail as before), `cargo check -p victory --features play --profile diag` and `launcher -Check` (OK). All gains below are hypotheses. New code: `crates/victory-gpu/src/loop9c.rs`; options: `launcher/options-loop9c.json`; counters on target `victory_gpu::loop2`.

## Plain-language summary

After loop 9a (the descriptor slot ring) I read the other places where the 4 translating threads touch the same memory. Most of the obvious ones were already fixed by loops 6-8 (counters in banks of their own, per-thread caches of shadow lookups, per-slot locks in the host heap, per-thread dedup memories). What is left are a few lookups that every thread does at every table entry through ONE shared lock, and, more important, nobody has measured whether the threads wait on locks at all. So this loop does two things:

1. `VICTORY_LOCK_LOG=1` measures it: per frame, for eleven named locks, how often they were taken, how often found taken, ms waited, ns per ask (sampled); and for the translators the wall time running vs the processor cycles in it (a thread that is "running" but not on a core shows fewer cycles per microsecond), the time waiting for work, and the delay between a list being handed over and a thread picking it up. This separates "waiting for each other" from "waiting for a core" from "waiting for the title".
2. Three thread-local caches (each off by default, each gives the answer the lock would) and a thread plan for 6 cores.

I found no lock that one thread holds long while the others wait, other than the slot ring (9a). I found shared locks and lines that are taken 10^5 times a frame. Whether that is the 1.4-5 s is for the log to say.

## What I read and found

Already fine (not touched): per-call counters (`copystat` banks, 64-byte aligned; `loop8e` and `LEAN_DRAW` thread-local counts exist but are OFF by default, see test order), `shadow::find_any` (thread-local `FOUND` cache validated by `BUFFERS_CHANGED`), the host heap's per-slot `kept` locks, `tabled_in` (atomic stamp, lock only when the slot is queued), per-list `deferred`/`scratch` locks (own list, uncontended), the `Recording` handoff (per chunk of 1024 words, about 150 calls, 3 short locks per chunk, about 300 chunks a frame: not a hot spot), `next_epoch` (global atomic but only 8 call sites, per texture state change; `epoch()+1` arithmetic in `host.rs:6638/6664` means per-thread blocks could break it: left alone).

Shared state taken per table entry or per call, found:

| Where | What | Why it can matter | Change |
|---|---|---|---|
| `descriptor::VIEWS` (RwLock) read, `view_at` | every table entry of every draw (26-29k tables a frame, several entries each) and every descriptor the title writes (`words_for`) | a read lock is two atomic writes on one line from all ~9 threads; a pending writer (a new view from the title) also stalls every reader; the answer is a 130-byte `View` clone | `VICTORY_VIEW_CACHE` |
| `resource::PLACED_TEXTURES` (Mutex of a BTreeMap with 60-byte keys) in `texture_at` | each placed texture view read by a draw (`placed_texture` then `readable`) | a global MUTEX around a tree walk; the table is insert-only ("kept for the run") | `VICTORY_PLACED_CACHE` |
| `draw::host_signature` MADE (Mutex) | each `execute_indirect` (4,000-11,500 a frame), clones a COM pointer under the lock | one global lock per indirect call | `VICTORY_SIG_CACHE` |
| per-list `State` mutex in `with_state_on` | every call | own list; uncontended in theory | counted only |
| `READY`, `WORDS`, `Recording.inner` | per chunk | low rate | counted only |
| `resource::hosted_with` `made` lock | per texture a draw reads (several times per SRV) | one lock per texture; the same texture in many lists serialises; first use creates the D3D12 texture UNDER the lock (a COM call in a lock, once per texture) | counted only |
| `TARGETS_AT` in `alias_find` | placed SRVs whose texture "fills" | global mutex | counted only |
| host heap `textures` queue lock | slot writes by the title, `tabled_in` when queued | shared with the texture pass, which computes due/census over up to 9,999 slots under it | counted only |

Not provable from the code: the translators' time may be neither locks nor compute but D3D12 calls (`make_at` creates descriptors through the device, about 4 driver calls per CBV per loop 6). The lock log shows that as "no lock waits, cycles per microsecond normal".

## Scheduling (thread plan for 6 logical cores)

Existing: `VICTORY_THIN_THREADS` (4 launcher, 8 code), `VICTORY_AUTO_THREADS` (4 translators, 2 wide, 1 land on 6), `VICTORY_THIN_ADAPT` (3-4 by system CPU, reads the whole system's load), `VICTORY_THREAD_PLAN` (submit +2, relay +1, late -1), `VICTORY_WAIT_BACKOFF` (the title's idle waits, in the loader). Threads in the busy window: the title's ~5 recorders, 4 translators, submit, relay, late-wait, heap-sync, 2 wide helpers, land and the pipeline workers: 14+ on 6 cores.

The translators are the bottleneck in the open world (the title runs 2-3 frames ahead, loop 9a), yet they run at normal priority, and the title's own threads set their own priorities (passed through to Windows by `victory-hle kernel.rs`, outside this crate and not read here; "high" per loop 7d's table). If so, when the title's threads are runnable they win cores from the translators: the thing the frame waits for waits for a core.

`VICTORY_PLAN9C=1`: the `THREAD_PLAN` priorities plus translators at +1 (above normal). `VICTORY_PLAN9C=2`: also `logical/2` translators (3 on six). Each explicit variable still wins. Suggested default plan for the 6-core machine once the log says who waits: `VICTORY_SLOT_SCAN=1 VICTORY_SLOT_ARENA=1`, `VICTORY_LEAN_DRAW=1 VICTORY_LEAN_COUNTS=1` (existing, off), `VICTORY_PLAN9C=1`, `VICTORY_WAIT_BACKOFF=2`, `VICTORY_VIEW_CACHE=1 VICTORY_PLACED_CACHE=1`. `THIN_ADAPT` only if the CPU stays at 95+ percent, because it takes a translator away from the bottleneck.

## Options (all default off; `launcher/options-loop9c.json`)

- `VICTORY_LOCK_LOG=1`: lines `LOCK WAITS per frame`, `TRANSLATORS per frame`, `CACHES per frame`.
- `VICTORY_VIEW_CACHE=<ways>` (1 = 2048 per thread, up to 16384): direct-mapped; each slot is stamped with the epoch of the shared table (`loop9c::VIEWS_EPOCH`, on a line of its own, bumped under the write lock when an entry is freed (`forget`, `free_ownerless`) or reused (`entry_made`); entries appended change no earlier answer). The epoch is read before the table, so a stale stamp only costs a refetch. Test `the_view_cache_gives_what_the_table_gives` (frees and reuse), and tests of epoch and collision behaviour of `Direct`.
- `VICTORY_PLACED_CACHE=1`: per-thread `HashMap` of what `texture_at` found; off while the filler count (`filler_stats`) is on.
- `VICTORY_SIG_CACHE=1`: per-thread copy of the made command signatures.
- `VICTORY_PLAN9C=1|2`: see above (hooks in `loop2::priority_of` and `loop8d::thin_threads`).

## How to test (same spot in the open world, one change per round; keep the 9a lines on)

1. `VICTORY_LOCK_LOG=1 VICTORY_SLOT_LOG=1` alone. Read:
   - `LOCK WAITS`: a lock found taken above a few percent, or hundreds of ms waited a frame, is the contention. "ns an ask" above about 60-100 with 0 percent found taken is the cost of the shared line itself.
   - `TRANSLATORS`: running ms wall vs cycles/us. Near the fastest figure: the threads compute (memory, driver) and locks are not the story. Well under (say 50 percent): they are off the core (oversubscription): go to step 4. "waiting for work" large with CPU idle: the title is the limit (handoff). Pick-up delay of hundreds of us or more: wake latency (then try longer chunks; `CHUNK` is a constant in `list/thin.rs`, not made a switch).
2. `VICTORY_VIEW_CACHE=1` (watch the hit rate in `CACHES`; if low try 8192) and `VICTORY_PLACED_CACHE=1`, with `VICTORY_LOCK_LOG=1` to see the lock rows fall.
3. `VICTORY_SIG_CACHE=1`, `VICTORY_LEAN_DRAW=1 VICTORY_LEAN_COUNTS=1` (existing).
4. `VICTORY_PLAN9C=1`, then `=2`; combine with `VICTORY_WAIT_BACKOFF=2`.
Compare `lists finished translating ... after`, translation ms a frame and the frame time, not one number.

## Honest expectations

If the log shows the translators are mostly off a core, the caches do little and the plan (priorities, fewer threads, backoff) is the lever. If it shows heavy "found taken" on views or placed textures, the caches should cut those rows to about zero, for a modest gain (tens of ms a frame summed over threads at best: 10^5 lookups x 100-300 ns). They cannot explain 1.4-5 s on their own. The largest unknown left is the cost of the D3D12 descriptor creation calls themselves (`make_at`, CBV copies), which no lock change reduces. Not done: holding the per-list draw-state lock across calls, `next_epoch` blocks, padding of `STATS`/`CHUNKS` in `thin.rs` (once per chunk), shared `Arc` refcounts of hot shadows and pipelines (one atomic on one line per use; needs a restructure), capping the title's own thread priorities (loader).
