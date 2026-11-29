# Loop 9a: why the open world runs at 1-3 FPS with the card idle

Nothing was run in the game. Evidence is `logs9/run-loop7f-exe.log` (same file as `freakshow/logs/ultimo.log`); the code was read, built (`cargo check`, `cargo test -p victory-gpu --lib`: 448 pass, the 2 old WARP `indirect` tests fail as before) and `launcher -Check` is OK. All gains below are hypotheses until measured.

## Plain-language summary

You are right that the card is starved, but the cause is not the way commands travel to the card. The game records about 210 command lists a frame in the open world. Before the card can run them, four threads of ours must translate them, and those threads spend almost all their time making descriptor tables. Each table asks one shared heap for free slots under ONE lock and walks a ring of 262k-524k flags. The four threads queue behind each other, so translating a frame takes 0.5-1.2 s, and the card (9 percent busy by the log's own count) waits for lists that are not translated yet. F3's `THR WORK` only measures the submit thread, so it looks innocent. The 2-3 s "after the title closed them" is the queue: the title runs 2-3 frames ahead of the translators. This loop adds three switches that cut the lock traffic and the walk (all off by default). Try `VICTORY_SLOT_LOG=1` first, then `VICTORY_SLOT_SCAN=1 VICTORY_SLOT_ARENA=1`.

## Evidence (numbers from the log, open-world stretch, 15:23-15:33)

- Before the open world (15:20-15:22): 4 lists/frame, 0.3-2.5 ms "after the title closed them". From 15:23: 195-226 lists/frame, average lag 550-3380 ms, longest 1.0-4.9 s, practically all lists more than 1 ms late.
- Translation time (all threads) per frame: 1.4-5.0 s, 40,000-44,000 list calls; `execute_indirect` 4,000-11,500 calls at 220-520 us each (up to 4.1 s a frame), `dispatch_mesh` 500-2,300 at 330-930 us. Plain draws are 100-400 us. Per-call cost is also very uneven between frames (220 us vs 520 us for the same call), typical of waiting on a lock rather than computing.
- Where it goes: `draw path` line: `bind` 241 us per draw (1.41 s), of which `tables` 119 us (1.04 s) and `root views` 38 us (0.33 s). Both phases call `HostHeap::dynamic` (tables: one ask per table; root views: one-slot tables). `copystat recording` line: `dynamic slots: 26,000-29,900 tables asked, 0 refused, 4,500-5,800 ms searching` per frame, i.e. 150-200 us an ask. (The two lines are normalised per different "frame" counts, about 3:1, so 4.7 s / 3.1 is about 1.5 s, the same size as the whole `tables` phase: the ask is essentially all of it.) The measured time starts before the lock is taken, so it is waiting plus walking.
- The ring: `VICTORY_DYNAMIC_SLOTS=524288` in your config; a frame makes tens of thousands of slots of tables; lists hold them until their submission has run, i.e. 2-3 frames; so the ring is mostly full with holes, and an ask for a 7-slot table walks long stretches (`first_free_run` is a byte-per-step loop under the lock; a code comment records 0.33 ms for a walk of 131k flags). Four translators serialise on it.
- Card idle: `the card about 9 percent busy by this count`, 334 ms per frame with nothing of ours queued, only 37.6 ms of it while the submit thread worked and the rest "while the title had not submitted". So the card is idle because lists reach it late, not because submit is slow. Submit thread: `waiting for the card 0.2 ms`, `settles 0.3-0.5 per frame`; `CARD_STEPS` refused nothing.
- Process CPU per frame: 2.0 s user + 0.4 s kernel at roughly 1 s a frame: about 2.4 of 6 cores in use by the game. Threads are waiting, not computing (the F3/cpu-monitor 100 percent is system wide; `VICTORY_WAIT_BACKOFF=1` makes the title's idle waits spin, see cause 3).

## Ranked causes

1. (high confidence) Contended slot allocator: one mutex plus a byte-wise walk of a nearly full ring, per table, on every translating thread. It is the bulk of translation time, and translation time is the frame time (1.4-3 s of work over 2-3 effectively running threads = 0.5-1.2 s).
2. (high) Lag is queue depth: the title keeps 2-3 frames ahead of the translators (lag 2.3 s = about 2.5 frames x 0.9 s). It adds input latency, not frame time, and shrinks by itself when translation gets faster.
3. (medium) CPU oversubscription: title threads (~5), 4 translators, submit, relay, late-wait, heap-sync and helpers on 6 cores/6 threads, plus `VICTORY_WAIT_BACKOFF=1` (the title's idle waits become pause/yield loops that still burn their core). A preempted lock holder stalls the other three. Existing switches, not measured: `VICTORY_WAIT_BACKOFF=2` or `VICTORY_MWAITX_SLEEP=1 VICTORY_MWAITX_PATIENT=1` (loop 7f), `VICTORY_THIN_ADAPT=1`, `VICTORY_THREAD_PLAN=1` (loop 7d).
4. (medium) What is left per indirect draw once the lock is gone: about 80 us of `bind` is neither tables nor root views, and 4,000-11,000 indirect executions a frame each pay table building. Not attacked here.
5. (low) Texture queue (`TEX QUEUE 9999`, `DUE 9999`): texture refreshes cost 4.5 ms a frame in the log with 0.0 ms waiting; not a cause of the idle card. `dropped N/frame without a host pipeline` are compute pipelines still being made (a picture issue, not latency).
6. (ruled out) Fences, relay, submit thread: relay waited 8-13 ms and landed 47-95 ms a frame on its own thread; submit waited 0.2-0.8 ms for the card; no "no free dynamic slots" (0 refused). Nothing in loops 7-8 is shown to have added the cost: the open world is the first scene with 200+ lists and about 27k tables a frame, and the older 8 FPS scene was lighter. A direct A/B was not possible with the logs available.

## Changes (all off by default; new logic in `crates/victory-gpu/src/loop9a.rs`)

- `VICTORY_SLOT_LOG=1`: counters only. Line `DYNAMIC SLOTS per frame` on `victory_gpu::loop2`: asks, ms waiting for the lock, ms holding it, asks with no run, slots asked, free slots seen on average. It separates "lock wait" from "walk".
- `VICTORY_SLOT_SCAN=1`: `first_free_run` compares 32 flags per step (hook: 3 lines at the top of the function in `descriptor/host.rs`). Same answer; test `the_fast_walk_finds_what_the_slow_one_did` checks 3,000 random rings against the old loop.
- `VICTORY_SLOT_ARENA=<n>` (1 = 64): a list cuts its tables' slots from a block of its own (`draw.rs State::dynamic_slots`, field `arena`, one line in `tables_done`), asked of the heap once; blocks double up to 1024; the entries in `State::dynamic` are the blocks, so release is unchanged. A table of more than half a block, or a refused block (then no more blocks for that list), takes the old path including `settle_for_fence`. Slack is counted. Tests: order/doubling/no overlap, big table and refusal, another heap.
- The `DYNAMIC SLOTS` line also shows tables served from blocks, blocks, slots granted, slots left over, refused, direct asks.
- Options: `launcher/options-loop9a.json` (`slot_log`, `slot_scan`, `slot_arena`), listed in `Freak-Launcher.ps1`.

## How to test (same spot in the open world, one change per round)

1. `VICTORY_SLOT_LOG=1`: read ms waiting vs holding and free slots. Wait much larger than hold: contention (arena is the cure). Hold large: the walk (scan). Few free slots: the ring itself is the limit.
2. `VICTORY_SLOT_SCAN=1`. Read `lists finished translating ... after`, `dynamic slots ... ms searching` and the frame time.
3. `VICTORY_SLOT_SCAN=1 VICTORY_SLOT_ARENA=1`; then `VICTORY_SLOT_ARENA=256`. Watch slots left over against slots granted (under half) and that nothing is refused.
4. Then, if CPU is still saturated: `VICTORY_WAIT_BACKOFF=2` (or the MWAITX pair), `VICTORY_THIN_THREADS=5` (only after step 3; before it more threads just queue on the lock).
5. Do not raise `VICTORY_DYNAMIC_SLOTS` further: a bigger ring makes the old walks longer.
Expect translation per frame and "after the title closed them" to fall first; frame time follows. If translation falls but the frame does not, the next limiter is cause 3 or 4.

## Research (what to do beyond this loop)

- NVIDIA's DX12 CPU guidance: record on several threads, keep submits few (5-10 ExecuteCommandList a frame), use ExecuteIndirect with a count buffer to push work to the GPU. The search found no NVIDIA numbers for the 220-520 us per call seen here; most of that is our own table building, not the driver. Sources: [NVIDIA command buffers](https://developer.nvidia.com/blog/advanced-api-performance-command-buffers/), [NVIDIA CPUs](https://developer.nvidia.com/blog/advanced-api-performance-cpus/), [D3D12 indirect drawing spec](https://microsoft.github.io/DirectX-Specs/d3d/IndirectDrawing.html).
- Descriptor heaps: the usual design is a ring allocator for per-frame tables retired by GPU progress (fence serial) plus a free list for long-lived ones, with per-thread or per-list blocks so threads do not share a lock ([Dawn D3D12 DescriptorHeapAllocator](https://dawn.googlesource.com/dawn/+/refs/heads/chromium-gpu-experimental/src/dawn_native/d3d12/DescriptorHeapAllocator.cpp), [gamedev.net descriptor heap strategies](https://gamedev.net/forums/topic/686440-d3d12-descriptor-heap-strategies/5354525/)). `VICTORY_SLOT_ARENA` does that at list level. The searches returned nothing specific for Xenia, RPCS3 or Vita3K.
- Longer term, not done: (a) tables shared across the lists of a frame by (table, contents) instead of made per list (needs care with the rule that constant data is copied per draw); (b) a bindless layout (one big view heap indexed by the shader) so most tables disappear, a shader-translation change; (c) a recording is translated by one thread at a time, so one long list is a long pole: splitting at barriers needs state hand-off; (d) back-pressure on the title (limit frames in flight) to cut input latency, not to raise FPS.

## Honest expectations

If the lock is what the log suggests, translation should drop several-fold and the frame shorten with it (a guess: 1-3 FPS to something like 4-8 FPS; the 8 FPS of the older heavy scene is a plausible ceiling until cause 4). If `SLOT_LOG` shows hold and wait times small, the hypothesis is wrong and the cost is elsewhere in `bind` (root views, locks of the texture marking). Nothing was measured on the card.
