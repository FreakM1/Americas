# Loop 7f: the title's idle waits (MWAITX/MONITORX), XMA wake-ups, DStorage workers

Nothing was run in the game and no exe was built. Checked with `cargo check -p victory-loader -p victory-hle` and the new unit tests (`console_insn::tests::*`, `audio::tests::the_decoder_idles_only_as_the_level_allows`). Every gain below is a hypothesis until measured.
Marks: [CODE] read in the code; [GUESS].

## 1. How each AMD instruction is handled [CODE]

`console_insn.rs`, called from the vectored handler in `crash.rs` for STATUS_ILLEGAL_INSTRUCTION:

| Instruction | Handling | Cost after the first fault |
|---|---|---|
| `clwb` | patched to NOPs at first fault | none |
| `monitorx`, `mwaitx` (3 bytes) | by default patched in place (`VICTORY_PATCH_WAITS`, on): `monitorx` -> 3-byte nop, `mwaitx` -> `pause; nop`. The title's wait loops then **spin on `pause`** with no exception, so a waiting thread burns a full core. Not patched (stays an exception) with `VICTORY_MWAITX_SLEEP=1` or `VICTORY_WAIT_BACKOFF>0` | patched: 0 exceptions but up to 100 percent of a core per waiting thread [GUESS: this is the load the F3 shows]; emulated: one exception per pass (~2-5 us, loop 2 notes) |
| `clzero`, `clzero` loop | loop patched into a stub with plain stores (`VICTORY_PATCH_CLZERO`, on); `clzero` alone emulated per call | a line per exception |
| `rdpru` | **always an exception**: QueryPerformanceCounter into edx:eax | ~2-5 us a call; invisible until now |
| `rdpid`, `extrq`, `insertq` | emulated per call | an exception each |

Existing, off by default (loop 2 / 8GB fork): `VICTORY_WAIT_BACKOFF=1|2` (pause, then `SwitchToThread`; level 2 also sleeps 100 us after 2 ms) and `VICTORY_MWAITX_SLEEP=1` (after `VICTORY_MWAITX_SPIN_US`=50 us of spinning, `WaitOnAddress` on the 8 bytes `monitorx` named, 1 ms timeout; the fence side already calls `WakeByAddressAll`).

Problems found in `MWAITX_SLEEP` [CODE]:
- After a 1 ms sleep the loop's next `mwaitx` comes more than 100 us after the last, so it is taken for a **new** wait and spins another 50 us (about 5 percent of a core per loop even with nothing moving).
- An address that is not 8-aligned never sleeps (returned false silently), and nothing in the log said so.
- The 1 ms timeout is fixed: an idle loop wakes 1000 times a second.

HLE side: the title calls Windows' own wait functions, so its locks and events are not ours. In `victory-hle/src/modules` there is no spin or short-sleep polling on a hot path: DStorage workers wait on a `Condvar` (`dstorage.rs work`), the XAsync pool uses real waits, the `host.rs` spins are test-only, `timeBeginPeriod(1)` is set once (`runtime.rs use_console_timers`). The only periodic wake-up found is the XMA decoder every 2 ms (`audio.rs wake_decoder`, 500/s). `VICTORY_DSTORAGE_WORKERS` already exists (default: one per processor). `apps/victory/src` has no wait code.

## 2. Counters (always on, no variable)

`console_insn.rs mod stats`: per kind (clwb, monitorx, mwaitx, clzero, clzero loop, rdpru, rdpid, extrq, insertq) calls and handler nanoseconds; for `mwaitx` also sleeps and time asleep, and why a wait was **not** slept ("still spinning", "no monitorx before", "address not 8-aligned", "address unreadable"); count of waits patched. Cost: a clock read and a few relaxed atomic adds per emulation (~50 ns against microseconds of exception). One line every 2 s, only while something is emulated:

`console CPU instructions emulated (handler time only, exception dispatch not included), per second over 2.0 s: mwaitx <n>/s <x> ms/s <y> us each, ...; mwaitx slept <n>/s for <x> ms/s; not slept: ...; waits patched so far <n>`

Limits: it is per second, not per frame (the loader has no frame hook; at 5-9 fps one line covers 10-18 frames); the exception dispatch before and after the handler is not in "ms/s" (add 2-5 us a call); **a patched wait never faults and is invisible**. To measure the title's spin, run with `VICTORY_WAIT_BACKOFF=1` (the patch is off): the `mwaitx` rate is then the passes a second. The old `diagnostics` per-site line is unchanged.

## 3. Implemented (all off by default; `launcher/options-loop7f.json`)

1. `VICTORY_MWAITX_PATIENT=1` (needs `VICTORY_MWAITX_SLEEP=1`; `console_insn.rs sleep_on_monitor`): a slept wait continues as the same wait (no new 50 us spin after each wake); sleeps double 1, 2, 4... up to `VICTORY_MWAITX_MAX_MS` (default 4, 1..16) while the 8 bytes did not move, back to 1 ms on a move; a non-aligned monitored address sleeps on the aligned quadword around it. Memory order is untouched: the sleep only waits, and the title's loop re-reads its value after every `mwaitx` as it did with the spin. Tests: `patient_sleeps_double_up_to_the_cap_and_start_again_on_a_move`, `a_monitored_address_is_slept_on_aligned_only_if_asked`, `a_sleep_on_a_word_ends_when_it_moves` (real `WaitOnAddress` and `WakeByAddressAll`, timeout and wake).
2. `VICTORY_XMA_IDLE=1|2` (`audio.rs`): the decoder parks without timeout when no voice is enabled (`enable` and `advance_read` already unpark; the park token prevents a lost wake); 2: 8 ms instead of 2 ms while voices are enabled but none has room (bit 31 of word 1 clear). Test: `the_decoder_idles_only_as_the_level_allows`.
3. The counters (section 2).
4. Existing variables listed in the options file for the rounds: `VICTORY_MWAITX_SLEEP`, `VICTORY_WAIT_BACKOFF`, `VICTORY_DSTORAGE_WORKERS`.

## 4. Variables to test, in this order (same pier spot; read CPU percent, ms/frame and the new log line)
1. `VICTORY_WAIT_BACKOFF=1` for one short round **only to read the `mwaitx` rate** (it also changes behaviour: yield). Without it the spin is invisible.
2. `VICTORY_MWAITX_SLEEP=1`: read "slept" and "not slept" in the line. If "address not 8-aligned" dominates go to 3; if "no monitorx before" dominates, the title waits without monitorx and this cannot help.
3. `VICTORY_MWAITX_SLEEP=1 VICTORY_MWAITX_PATIENT=1` (then `VICTORY_MWAITX_MAX_MS=2` or `8`).
4. `VICTORY_WAIT_BACKOFF=1` alone (or 2) if 2-3 did not apply.
5. `VICTORY_DSTORAGE_WORKERS=4`, then 3, only while streaming.
6. `VICTORY_XMA_IDLE=1` (small).
Watch for: hitches at loading (job queue latency), audio pops, lower FPS together with lower CPU (a thread asleep when work arrives).

## 5. Risks
- A waiting thread asleep when work arrives without a `WakeByAddress`: the title's job runs up to 1 ms (patient: up to the cap) late; on a frame-critical queue this can lower FPS even while CPU drops. The fence path wakes explicitly; other writers do not.
- If the loop watches a different word of the line than the one `monitorx` named, the sleep ends at the timeout only (a bounded delay, not a hang).
- `WaitOnAddress` timeout granularity follows `timeBeginPeriod(1)`, set at start.
- Memory visibility and ordering are not changed (these only wait longer before the title re-reads).

## 6. Left out
- Counting the patched spin directly (needs a sampler of per-thread CPU time of the title's threads, or an unpatched run). `rdpru` is emulated per call and is now visible in the counters; an inline stub was not attempted before seeing its rate.
- A cap on concurrently spinning waiters (more state, unclear value over MWAITX_SLEEP).
- Honouring the `mwaitx` timer operand (ebx/ecx) as a timeout.
- Grouping timers: no short timers found outside XMA in the hle modules; the title's own audio mixer wake-ups (4 ms) are in the title.
- `launcher/Freak-Launcher.ps1` does not list `options-loop7f.json` (not edited; add the name to the list near line 185).
