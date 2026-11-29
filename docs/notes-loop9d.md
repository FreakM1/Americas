# Loop 9d: cheaper descriptor tables

Nothing was run in the game. `cargo test -p victory-gpu --lib`: 452 pass, the 2 old WARP `indirect` tests fail as before. `cargo check -p victory --features play --profile diag` compiles. `launcher -Check` is OK.

## Plain-language summary

A frame of the open world makes 17,000-20,000 fresh descriptor tables (115,000-130,000 entries). Loop 9a took the shared slot lock out of the ask. What is left per table is the making of the entries: one D3D12 copy call per entry (and two for entries with a raw twin), and one lock on the shared "retired resources" queue per slot that let go of a resource. This loop adds two small switches for exactly those two things; both change only how many calls and locks there are, not what is made. I did NOT find a provably safe way to reuse whole tables across lists or frames, and I did not fake one (reasons below). So do not expect this loop alone to cure the waiting; it trims what 9a leaves.

## Ideas evaluated

- (a) Tables cached across lists/frames by contents: not done. A table's slots belong to one list (cut from the list's arena block, loop 9a) and are freed when the list's submission has run; the dynamic ring is reused. Constant buffer entries get their bytes per submission (a table with one is never identical across lists). A view's slot is also remade when its resource changes. A shared table needs its own lifetime (in-flight count per submission), version stamps of every view it names, and CBV-free detection; that is a redesign of slot ownership with GPU-in-flight risk, not a switch. Within a list the table is already made once (`fresh_tables`).
- (b)/(c) Batched copy: done as `VICTORY_COPY_BATCH`. The copies of `make_listed` (the hot path: 87,000-99,000 entries a frame) go into a thread-local list of (destination, source) handles while `State::tables` runs, and one `CopyDescriptors` call (n ranges of size 1, CBV/SRV/UAV) sends them at the end of the call, or at 256. Equivalence: destinations are slots owned by the list, sources are the thread's own slots of this recording, which cannot change before the end of the call (the recording changes only at a later `make_listed`). Nothing reads the destination slots during the call (the GPU executes after submission). Constant buffer and fresh-view entries still write directly (they make views in place, they are not copies).
- (d) Root views already take their one-slot tables from the same `State::dynamic_slots` (the 9a arena), so `VICTORY_SLOT_ARENA` already covers them; the per-slot `kept` mutex is uncontended (each slot belongs to one list) and was left.
- (e) Dropping tables of dropped draws: not done; the drop is decided after the bind and the tables are needed to decide it (`made` returns u32::MAX only for refused slots).
- (f) Retire traffic: done as `VICTORY_RETIRE_BATCH`. `host::retire_resource_batched` computes the submission number at the moment the slot lets go (identical to before; the immediate-drop fast path is unchanged), but pushes into a thread-local vector while `tables` runs and takes the shard lock once at the end (`flush_retired_batch`). No object is dropped earlier than before. Use with `VICTORY_RETIRED_SHARDS=1`.

## Switches (default off; new code in `crates/victory-gpu/src/loop9d.rs`; hooks: `descriptor/host.rs` `copy_from`, `keep`; `host.rs`; `draw.rs` start and end of `State::tables`)

- `VICTORY_COPY_BATCH=1`, `VICTORY_RETIRE_BATCH=1`. Options in `launcher/options-loop9d.json` (`copy_batch`, `retire_batch`), loaded by `Freak-Launcher.ps1`.
- Counters: line `TABLE BATCH per frame` on `victory_gpu::loop2`: copy batches, descriptors in them (descriptors minus batches = calls saved), KB copied, retired resources and lock takes. Hits/misses: every batched copy is a hit; there is no miss (a copy outside a table, or with the switch off, simply goes the old way).
- Tests: `loop9d::tests` (nothing held without the switch, scope toggles). The behaviour with the switch on needs a device and is untested except by the build.

## Evidence

From the 9a/9b logs: `tables` 3,539 ms a frame over all threads, 17,700-19,900 fresh tables, 6.5 entries each, 87,000-99,000 descriptor copies and 20,000+ retirements a frame. 9a measured the ask at about 4.5 s; with the arena in, what remains is these entries. Unmeasured: the cost of one `CopyDescriptorsSimple` to a shader-visible (write-combined) heap may be dominated by the memory writes, in which case batching gains only the call overhead.

## Test order (same spot in the open world)

1. `VICTORY_SLOT_SCAN=1 VICTORY_SLOT_ARENA=1 VICTORY_BIND_SPLIT=1` as baseline: read "entries of fresh tables" us per call.
2. Add `VICTORY_COPY_BATCH=1`: read the same line and `TABLE BATCH` (batch size near 6-30 means little saved per call).
3. Add `VICTORY_RETIRE_BATCH=1 VICTORY_RETIRED_SHARDS=1`.
4. If the picture shows stale or wrong textures, turn COPY_BATCH off first.

## Honest expectations

Small-to-moderate: perhaps 10-30 percent of the entries phase if call overhead dominates, nothing if memory writes do. It does not address the waiting seen as idle fans if that comes from elsewhere (thread oversubscription, loop 9a cause 3); the next real lever would be cross-list table sharing, which needs the redesign above. Nothing was measured on the card.
