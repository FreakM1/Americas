# Loop 8h: exception/fault path and loader-facing kernel exports

Nothing was run in the game; `cargo check`/`cargo test` of victory-loader and victory-hle and `launcher -Check` only. All gains are hypotheses. New logic: `crates/victory-loader/src/loop8h.rs`, `crates/victory-hle/src/loop8h.rs`; options: `launcher/options-loop8h.json`.

## What the code showed

- The fault path is already lean (loops 2-8c): `clwb`, `monitorx`, `mwaitx`, `clzero` loops and (opt-in) `rdpru` are patched in place the first time; per-thread caches answer the memory queries; the page-guard handler checks the guarded block bitmap before taking any lock. Most HLE imports are host pass-through (no wrapper), so there is no per-call logging/locking to remove there. The remaining per-call costs found were small and are below.

## Changes

1. Always on, provably equal: the "instruction emulated (logged once)" warning took a global mutex and a vector scan on every emulated instruction (every fault of a kind still unpatched: lone `clzero`, `rdpid`, `extrq`/`insertq`, first hit of the rest). Now one atomic bit per kind (`loop8h::first_of_kind`). Same lines in the same order.
2. Always on, equal: `find_module` (behind `GetModuleHandle*`, `LoadLibrary*`) built `HostPolicy::default()` (about 30 `String`s) per call; now once (`hle::loop8h::host_policy`).
3. `VICTORY_PATCH_WAITS_LONG=1`: `monitorx`/`mwaitx` with prefixes (4-8 bytes) were never patched and faulted on every pass. Replaced like the 3-byte ones (no-op / `pause` + no-op, same length, same 16-byte cmpxchg store). Log: `loop 8h: prefixed monitorx/mwaitx ...` at powers of two. No effect with `VICTORY_MWAITX_SLEEP` / `VICTORY_WAIT_BACKOFF`.
4. `VICTORY_GETPROC_CACHE=1`: `GetProcAddress` on a host module did `GetModuleFileNameW`, string building and a linear search over all our exports, each call. Remembered per (module, name), found names only, not for the title's images; `FreeLibrary` clears. Log: hits/misses.

## Not done

- A lone `clzero` (3 bytes), `rdpid` (4 bytes, TSC_AUX vs processor number differ from `rdtscp`) and `extrq`/`insertq` cannot be replaced in place without a stub that fits; a lone clzero would need a 64-byte zeroing sequence. Left emulated. Read the `console CPU instructions` rates (diagnostics build) to see which still fault.
- Guard handler in `watch.rs`: already lock-free on the fast path; nothing provably equal left without measurements.

## Expectations

Honest: unmeasured and small. 1-2 save well under a microsecond per call against 2-5 us of exception dispatch. 3 matters only if the title has prefixed waits; 4 only if it resolves functions at run time often. Try both switches together.
