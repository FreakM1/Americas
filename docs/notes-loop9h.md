# Loop 9h: operating-system scheduling effects

Nothing was run in the game. Checked: `cargo test -p victory-hle -p victory-loader --lib` (163 + 58 pass), `cargo check -p victory --features play --profile diag`, `launcher -Check` (OK). All gains are hypotheses until measured. Code: `crates/victory-hle/src/loop9h.rs`, `crates/victory-loader/src/loop9h.rs`; options: `launcher/options-loop9h.json`; log target `victory_gpu::loop2`, lines start with `thread plan:`.

## Plain-language summary

The title pins its threads to cores 0-7 of the console. We never touched those calls: `SetThreadAffinityMask`, `SetThreadIdealProcessor` (and the Ex form, `SetProcessAffinityMask`) were not in our kernel table, so they went to Windows unchanged. On a 6-core PC that means two things. (a) A mask that names core 6 or 7 (for example 0xFF or 0xC0) makes Windows refuse the whole call, so that thread silently runs on all cores. (b) A mask that names only valid cores is applied literally, so two or three busy title threads that the console put on separate cores 6/7-style slots, or that the title pinned to the same 1-2 cores, now queue on one core while others sit idle. Nobody had ever logged what the title asks, so we do not know how often (b) happens. This loop adds the log (`VICTORY_THREAD_LOG=1`: per call asked/applied mask and a per-core line, "core N has K threads pinned to it alone") and a remap (`VICTORY_AFFINITY=1|2|3`) that fixes (b) by clipping, freeing narrow masks or ignoring pinning. It also adds off-by-default switches for MMCSS, finer timer, priority class, boost, power-throttling, memory priority and working set. Honest expectation: if the log shows a crowded core, the remap can matter a lot for the title's own threads; if not, none of this fixes translators that wait on locks (loop 9a/9c) and expect little.

## Evidence from the code

- Imports resolve through `HleResolver::resolve`: our registry first, then the host DLL (`crates/victory-hle/src/lib.rs`). `modules/kernel.rs` exported only `SetThreadPriority` (remapped: idle..lowest become below normal, `title_priority`). Affinity, ideal processor, priority boost: pass-through, no remap, no log. `grep` finds no other `SetThreadAffinityMask`/`SetThreadIdealProcessor`/`SetProcessAffinityMask` in the loader, hle or app.
- Windows rule: `SetThreadAffinityMask` fails (returns 0) if the mask has any bit outside the process mask. So on 6 cores 0xFF, 0xC0 and 0xC3 all fail; 0x3 pins to cores 0-1; 0x4 pins to core 2.
- `use_console_timers` (`runtime.rs`, called from `apps/victory/src/run.rs`): process opt-out of EcoQoS execution-speed throttling and of the Windows 11 timer-resolution drop when hidden, `timeBeginPeriod(1)` (or `VICTORY_TIMER_MS`), above-normal priority class. Already there: nothing new needed for the timer-ignore flag.
- DStorage workers set their own priority (`VICTORY_DSTORAGE_PRIORITY`, default 0); `xmem::lift_thread` lifts the streaming thread to above normal. No MMCSS, no `SetThreadInformation`, no memory priority, no working-set call, no `NtSetTimerResolution` anywhere.
- Frame sync: the title's waits (`WaitForSingleObject`, events, `Sleep`) are Windows' own, not hooked. The `Sleep(1)` poll loop of the title (`dstorage.rs`, `is_complete`) therefore wakes at the timer tick: 1 ms with `timeBeginPeriod(1)`, up to 2 ms in practice. `console_insn.rs`: `mwaitx` patched to `pause` by default (spin); `VICTORY_WAIT_BACKOFF=1|2` gives `SwitchToThread` / 100 us sleeps (loop 8x). `monitorx`/`mwaitx` with prefixes: `VICTORY_PATCH_WAITS_LONG` (8h). No `SwitchToThread` or `Sleep(1)` loop of ours on the translators' path was found beyond `queue/behind.rs` 1 ms condvar polls (see loop 7d). I did not hook `Sleep`: replacing it by spinning would burn the cores we are short of.
- Not done: large pages (needs `SeLockMemoryPrivilege`, a policy change), processor groups/NUMA (6 logical processors, one group).

## Options (all default off)

| Variable | Effect |
|---|---|
| `VICTORY_THREAD_LOG=1` | Logs every title affinity/ideal/priority call and the per-core summary. Max 400 lines. Also one startup line. |
| `VICTORY_AFFINITY=1` | Clip masks to existing cores (empty = all); ideal processor n -> n mod cores. |
| `VICTORY_AFFINITY=2` | As 1, and masks covering fewer than half the cores become "all cores". |
| `VICTORY_AFFINITY=3` | Ignore all affinity and ideal-processor requests (also `SetProcessAffinityMask`). |
| `VICTORY_PRIORITY_BOOST=1/2` | 1: refuse the title's disable of the boost; 2: boost off for the process. |
| `VICTORY_MMCSS=1/2` | MMCSS "Games" / "Pro Audio" on the main thread and on each title thread the first time it calls a hooked setter on itself (MMCSS is per calling thread). Our translators do not join. |
| `VICTORY_TIMER_NT=1` | `NtSetTimerResolution` to the finest value (log shows before/after). |
| `VICTORY_PROCESS_CLASS=high` | High instead of above-normal class. |
| `VICTORY_THREAD_THROTTLE_OFF=1` | Loader: each thread opts out of power throttling at start (TLS callback; one syscall, no logging inside the loader lock). |
| `VICTORY_MEMORY_PRIORITY=1` | Process memory priority 5. |
| `VICTORY_WORKING_SET_MB=n` | Minimum working set (maximum raised to fit + 256 MB). |

`VICTORY_THREAD_PLAN` (loop 7d, priorities of our own threads) is a different switch and is untouched; the new log is `VICTORY_THREAD_LOG`.

Limits: the log lists only the title's threads (the ones that call the hooked functions); our own translators' placement is in loops 7d/8d/9c. Thread names are not shown (only ids); match ids with the loader's stack dump (`stacks.rs`, which prints priority and affinity per thread).

## Test order

1. `VICTORY_THREAD_LOG=1` alone, load into the open world. Read the `thread plan:` lines: count REFUSED calls and any "core N has K threads pinned to it alone".
2. If a core is crowded or many calls are refused: `VICTORY_AFFINITY=2` (then 3 if 2 does not help). Compare the frame line and process CPU.
3. `VICTORY_TIMER_NT=1`, then `VICTORY_PROCESS_CLASS=high`, one at a time.
4. `VICTORY_MMCSS=1`, `VICTORY_THREAD_THROTTLE_OFF=1`, memory options last; they are small.
5. Keep the log on for every run so each result can be explained by the plan.
