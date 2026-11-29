# Loop 9b: what the per-call cost of the translated draw path is made of

Nothing was run in the game. Evidence: `logs9/run-latest.log` (15:33, open world, `VICTORY_THIN_PROFILE` on) and the code. `cargo test -p victory-gpu --lib`: 450 pass, the 2 old WARP `indirect` tests fail as before. `cargo check -p victory --features play --profile diag` compiles. `launcher -Check` is OK.

## Plain-language summary

The 80 us of `bind` that seemed to be "neither tables nor root views" do not exist. They came from dividing nested timings by different call counts (a draw binds 1.65 stages, so `tables` is counted 18,737 times for 11,328 binds). Added up per frame, in the log: bind 4,674 ms = tables 3,539 + root views 1,079 + early textures 22 + 33 ms of everything else (3 us a draw). So the cost of a draw is its descriptor tables (about 300 us a draw) and its root views (about 95 us a draw), and both are mostly the slot asks to the shared heap (the cause of loop 9a), not anything else in the bind.

The things the task suspected are cheap in the log: the 22,000-24,000 constant buffer copies (10-11 MB) a frame cost 33-36 ms in all (1.5 us each: a scratch cut, a deferred copy step, two descriptor writes; the bytes move once, when the list is submitted). Early textures: 2 us. So there is no big "copy constants" or "root signature setup" cost to remove, and I did not invent one. What loop 9a's slot arena removes is what is left to remove; this loop adds the means to see what remains after it, and two small, optional switches.

## What a draw's bind is made of (code, with the log's numbers)

Per stage, `State::bind` (`draw.rs`) does: early textures (2 us); `tables` (per group of the shader's plan); user data constants; root views; root UAVs.

- `tables`: per group it checks whether the table needs a fresh copy (`needs_snapshot`, a few index comparisons); builds the key (reads the n records of the table and hashes them); if the list made that table before (`fresh_tables`: 12,000-15,000 a frame of 30,000-35,000) nothing is made again; otherwise (17,700-19,900 a frame, 115,000-130,000 entries, 6.5 per table) it asks the heap for n slots and makes each entry: 87,000-99,000 are a descriptor copy of a view the list made before (`make_listed`: a hash look in a thread table, `CopyDescriptorsSimple`, the stride word, a per-slot mutex in `keep_ref`), 22,000-24,000 are constant buffers, the rest are views made from scratch. Every replaced slot also retires the resource it showed into one queue under one lock (`retire_resource`; 20,000+ a frame; the code comment records 12 ms a frame for that lock in an older run).
- Root views: for each root SRV (the default, `bounded_root_srvs`) a one-slot table per distinct (heap, address) in a list (`root_srv_slots`), so one slot ask per first use, a refresh step for its buffer per draw (a per-list mutex and set insert: cheap), and a table set call that `VICTORY_ROOT_BIND_CACHE` can skip.
- Constant buffers: `scratch_held` (fast with `VICTORY_SCRATCH_FAST`), `defer_constants` (a step, joined with the one before when contiguous), `constant_at` (two descriptor creations). Measured 1.5 us, 33 ms a frame (counters `constant buffers` in the draw path line).
- Per indirect call besides bind: two shadow finds, the signature (a global mutex and a linear search), the clamp pass (`indirect::bound`: a compute dispatch with two barriers, already tuned by `VICTORY_CLAMP_LEAN`, `windows`, `batches`), and a reset of `host_pipeline`/`host_roots[1]` that makes the next bind set the pipeline and root signature again. These are GPU-recording costs that loop 7g worked on; none is shown to be the bulk.

Ruled out by arithmetic: 24,000 CBV copies of 11 MB a frame (33 ms), early textures (22 ms), the remainder of bind (33 ms). What is left, 3.5 s + 1.1 s a frame (all threads), was said by loop 9a to be dominated by the slot ask: `copystat` counts 4.5 s "searching" for 26,000 asks. The tables phase and that ask are the same size, so after the arena (loop 9a) the table phase should fall to the making of the entries: about 115,000-130,000 entries at roughly 1 us each plus driver calls, i.e. some 0.1-0.4 s a frame in all threads, if the ask was the whole difference. That is a hypothesis; `BIND SPLIT` (below) measures it.

## Changes (all off by default; new code in `crates/victory-gpu/src/loop9b.rs`)

- `VICTORY_BIND_SPLIT=1`: counters only. Line `BIND SPLIT per frame` on `victory_gpu::loop2`: table keys, tables made before in the list, asks for table slots, entries of fresh tables, root view slot asks: calls, ms, us per call. Hooks: a clock read around each part in `State::tables` and the two slot asks of the root view tables (`draw.rs`). Read it together with `slot_arena` on: if "asks" are small and "entries" are big, the entries (descriptor copies, `readable`, texture marking) are the next target; if "tables made before" is big, the repeat path (per-draw re-check of what the table's entries need) is.
- `VICTORY_SIG_CACHE=1`: `execute_indirect` takes the command signature from a thread-local list (`host_signature`), no shared mutex per indirect call (4,000-11,000 calls a frame). Same object, made once. Line shows hits/misses. Small (a lock and a search of a short list): do not expect a visible FPS change from it.
- `retired_shards` (an existing switch, `VICTORY_RETIRED_SHARDS=1`, registered in the launcher for the first time): each thread queues retired descriptor resources in its own of 16 lists instead of one lock. The code was there ("experimental"); every table slot remade lets go of a resource, 20,000+ times a frame, from 4 threads.
- Options file `launcher/options-loop9b.json` (`bind_split`, `sig_cache`, `retired_shards`), listed in `Freak-Launcher.ps1`.
- Tests: `loop9b::tests` (the cache keeps the first value per key; counters off without the switch).

Not done, and why: building each table once per list and skipping unchanged constant buffer copies are already how the code works (`fresh_tables`; the constant data is copied once per fresh table at submission, 1.5 us at record time); deduplicating the copies by (address, size) would save at most the 10 MB memcpy at submission and ties into `card_steps` slot fills, for a gain the log does not show. Tables across lists cannot be shared safely (slots are held per list, constants are filled per submission).

## Test order (same spot in the open world, one change per round)

1. Loop 9a first: `VICTORY_SLOT_SCAN=1 VICTORY_SLOT_ARENA=1`, with `VICTORY_THIN_PROFILE` on. Read `draw path` (bind, tables, root views) and `lists finished translating`.
2. Add `VICTORY_BIND_SPLIT=1`. If asks are still the biggest: the arena is not enough (try `VICTORY_SLOT_ARENA=256`, read `DYNAMIC SLOTS`). If entries or the repeat path are the biggest: that is the next loop's target, with its us per call.
3. `VICTORY_RETIRED_SHARDS=1`: look at tables us per call and the frame.
4. `VICTORY_SIG_CACHE=1`: expect nothing visible; keep only if the line shows hits and no harm.

## Honest expectations

This loop does not by itself make the open world faster: it shows that the draw path has no hidden 80 us, that the copies of constants are not the cost, and it gives the counters that say what is left after loop 9a. If loop 9a removes the lock wait as hoped, the draw path should drop from about 400 us to something like 50-150 us per draw; whatever stays is in the `BIND SPLIT` line. Nothing was measured on the card.
