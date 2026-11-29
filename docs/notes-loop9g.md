# Loop 9g: frame pacing and queue depth (input lag)

Nothing was run in the game. `cargo check -p victory-gpu`, `cargo check -p victory --features play --profile diag` and `launcher -Check` are OK; `cargo test -p victory-gpu --lib` passes except the two old WARP `indirect` tests (the `loop9c` lock test failed once in a parallel run and passes alone and on rerun; it uses shared global counters). All gains are hypotheses until measured.

## Plain-language summary

The title runs 2-3 frames ahead of our translators (loop 9a: up to 2.3 s behind). That is pure input lag: what you press is seen only after everything the title queued before it has been translated and shown. This loop adds switches (all off by default) that stop the title from running that far ahead, and one line of counters that shows the lead. Honest trade-off: if translation is the bottleneck, bounding the lead does NOT raise the frame rate and may cost a little (the title idles instead of recording ahead); what it does is cut the lag, and the CPU the title no longer burns recording ahead is free for the translator threads, which can help. If the card is idle because lists reach it late (the loop 9a finding), the bound makes the lag smaller at about the same FPS. Fixing translation cost (loop 9a/9e switches) is what raises FPS; this is what makes a low FPS feel less delayed.

## How things are queued today (read from the code)

- With `VICTORY_THIN=1` the title's list calls are written down and translated by our threads (`list/thin.rs`, `READY` queue, a `Recording` per list, `done` when translated). A submit call (`queue/behind.rs::submit`) puts one `Job::Lists` in the lane and returns; the lane's thread waits for the recordings (`Job::Lists` ask), runs the lists, and sends the present (flights, `host.rs` `present_planes`, `execute_own`).
- Existing bounds: `VICTORY_SUBMIT_DEPTH` (default 64 submissions in the line) and `VICTORY_SUBMIT_FRAMES` (default 1 present in the line). They count lane entries, not untranslated lists, and a present leaves the line as soon as the lane took it, so the title can still be a frame or more ahead by the time the host really calls `Present`. That is the 2-3 frames in the log.
- Swap chain (`host.rs::presenter`): 2 buffers, `FLIP_DISCARD`, no flags, no waitable object (DXGI default max latency 3), `Present(0, 0)`: sync interval 0 but no tearing flag, so the compositor still limits it to refreshes.

## New switches (all in `crates/victory-gpu/src/loop9g.rs`, default off)

- `VICTORY_LEAD_LISTS=<n>`: a submit call does not return while more than n submitted lists are untranslated (gate over the `Recording`s; hook after `room()` in `behind::submit`; notified when a recording is done or abandoned). Try 256 then 128 in the open world (about 200 lists a frame).
- `VICTORY_LEAD_FRAMES=<n>`: a present call (after it is put in the line, `behind::present`) does not return while more than n of the title's frames are not yet shown by the host (counted at the host's `Present` call). 1 is tightest.
- `VICTORY_LEAD_WAIT_MS=<ms>` (default 500): longest wait of either bound; a wait that runs out is counted and the call goes on, so a bound cannot hang the title (a recording that never finishes cannot block it).
- `VICTORY_SWAP_LATENCY=1..8`: swap chain with `FRAME_LATENCY_WAITABLE_OBJECT` and `SetMaximumFrameLatency(n)`; the host waits on the object (250 ms at most) before taking a back buffer. Flags are kept for `ResizeBuffers`. 2 is the usual compromise; 1 lets the card idle while a frame is shown.
- `VICTORY_SWAP_TEARING=1`: if `DXGI_FEATURE_PRESENT_ALLOW_TEARING` is supported, the chain gets the flag and `Present(0, DXGI_PRESENT_ALLOW_TEARING)`. A frame goes to the screen at once (up to one refresh less delay); a tear line is possible; if unsupported nothing changes (the log says `tearing wanted ... yes=false`). Windowed tearing needs the flip model, which is already used; true independent flip also depends on the window and the driver.
- `VICTORY_LEAD_LOG=1` (also on when any switch above is set): counters only.

## Counters

Line `LEAD per frame ...` on `victory_gpu::loop2`: lead in frames (title presents minus host presents, average and maximum, sampled at each title present), untranslated lists at a submit (average, max), ms the title waited because of each bound and how many waits, waits that ran out, swap-chain waits, and the present-to-display estimate: time from the title's present call to the host's `Present` call. That estimate is honest but partial: it is the time a frame waits in our queues; the refresh and compositor after `Present` are not measured (with tearing about 0 to one refresh; without it up to a refresh plus the compositor). It only counts frames presented through the async line (`VICTORY_THIN=1` or `VICTORY_ASYNC_SUBMIT=1`).

## How to test (same spot in the open world, one change per round)

1. `VICTORY_LEAD_LOG=1` with your usual settings: read lead, untranslated lists, present-to-Present ms. That is the baseline lag.
2. `VICTORY_LEAD_FRAMES=1`: lead should fall to about 1; present-to-Present ms falls; note FPS (a drop means translation is the limit).
3. `VICTORY_LEAD_LISTS=256`, then 128 (alone, then with step 2). Watch `waits ran out`: many means the bound is too tight for the stall and the title was let go.
4. `VICTORY_SWAP_LATENCY=2` (then 1), then `VICTORY_SWAP_TEARING=1`: felt lag on the display side; look at the swap-wait ms in the line.
5. Keep what lowers the lag at an FPS you accept. Options: `launcher/options-loop9g.json` (`lead_log`, `lead_lists`, `lead_frames`, `lead_wait_ms`, `swap_latency`, `swap_tearing`), listed in `Freak-Launcher.ps1`.

## Honest expectations

Lag should fall from 2-3 frames toward 1-1.5 frames of the (long) frame time: at 1-3 FPS that is still hundreds of ms, just not seconds. FPS itself will not rise from these switches, except indirectly if the freed title CPU speeds the translators (not measured). Hooks: `host.rs` (Presenter fields, swap chain creation, resize flags, waitable wait, present flags), `queue/behind.rs` (two calls), `list/thin.rs` (`Recording::finished`, one notify), `loop2.rs` (log call).
