# Loop 8d: thread-level CPU load on a 6-thread machine

Nothing was run in the game or on the card; `cargo test -p victory-gpu --lib loop8d` (4 tests), `cargo check -p victory-hle` and `launcher -Check` only. All gains are hypotheses. Every change is behind a variable and off by default; new logic is in `crates/victory-gpu/src/loop8d.rs`, counters go to the frame line (target `victory_gpu::loop2`). Options: `launcher/options-loop8d.json`.

Problem: on an i5-9400F (6 cores, no SMT) the process is at 98-100 percent while the GPU waits. Defaults were set for more cores: 8 translating threads (`VICTORY_THIN_THREADS`) beside the title's own threads, the submitting thread, 2 wide helpers, 1 lander and the pipeline workers.

## Options

1. `VICTORY_AUTO_THREADS=1`. Pool sizes from `available_parallelism` (`loop8d::auto_pool`, pure, tested): translators `2n/3` clamped 2..8, wide helpers `n/3` clamped 2..6, landers (also the heap-sync record pool, `land::each_view`) `n/6` clamped 1..3. On 6 threads: 4, 2, 1 (the old defaults were 8, 2, 1, so only the translators change there). `VICTORY_THIN_THREADS`, `VICTORY_WIDE_THREADS`, `VICTORY_LAND_THREADS` still win when set. The adaptive gate (`VICTORY_THIN_ADAPT`) follows the new count. Hooks: `list/thin.rs`, `loop6.rs` (`loop8d::thin_threads`), `land.rs`, `shadow.rs`. Log: one line with the sizes picked.
2. `VICTORY_IDEAL_SPREAD=1`. Every thread that calls `cores::ask` (translators, wide helpers, landers) except `victory-submit` gets an ideal processor round-robin over processors 1..n-2 (`ideal_for`, tested), leaving the first (interrupts) and the last (where `VICTORY_SUBMIT_CORE` puts the submitting thread). A hint only, nothing is pinned; independent of `VICTORY_SUBMIT_CORE`/`VICTORY_SPREAD_THREADS`, which spread over a different set. Log: asked / accepted.
3. `VICTORY_SPIN_POLITE=1`. The wide helpers' stay-awake loop (`shadow.rs`) yields every 2nd round instead of every 16th; the 2 ms wait in `watch::change_over` (previously no yield) yields every 8th round. Log: extra yields (only counted for the shadow loop and change_over).
4. `VICTORY_TIMER_MS=<1..15>` (victory-hle `runtime::use_console_timers`). The `timeBeginPeriod` value, 1 as before. 2 halves the timer interrupt rate; sleeps round up to it. The title's mixer sleeps about 4 ms, so 2 should be safe, 4 may make audio uneven (marked needs-test).

## Looked at, not changed

- Audio/XMA idle: `VICTORY_XMA_IDLE` (loop 6) already lets the decoder park; the gameinput poll (8 ms), image watch (1 s) and capture threads are negligible.
- Title-thread spin waits: `VICTORY_MWAITX_SLEEP/PATIENT` (loop 8, `console_insn.rs`) cover them.
- `yield_now` in the other places is in tests or startup/shutdown handshakes (`threads.rs`, `host.rs`), not steady-state.
- Pipeline workers (`make.rs`) and replay/dstorage worker counts use `available_parallelism` already; `VICTORY_PIPELINE_WORKERS` sets the former by hand.
- Process priority is already above normal (`VICTORY_PROCESS_PRIORITY`); `VICTORY_THIN_PRIORITY` (-2..2) already lowers the translators.

## Expectations and order to try

Honest: unmeasured. If the CPU is saturated mainly by oversubscription (14+ runnable threads on 6 cores), `VICTORY_AUTO_THREADS=1` should lower context switches and can only help the title threads; if translation is the bottleneck, fewer translators may cost frame time. Try: `VICTORY_AUTO_THREADS=1` alone; add `VICTORY_IDEAL_SPREAD=1`; add `VICTORY_SPIN_POLITE=1`; with `VICTORY_SUBMIT_CORE=1` and `VICTORY_THIN_PRIORITY=-1` as existing companions; `VICTORY_TIMER_MS=2` last. Compare the frame line and CPU use, not one number.
