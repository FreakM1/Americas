//! Loop 9h (loader half; see `docs/notes-loop9h.md`): per-thread power-throttling opt-out.
//!
//! `VICTORY_THREAD_THROTTLE_OFF=1` (off): every thread that starts in the process (our own
//! TLS callback sees all of them, whoever created them) tells Windows it must not run it in
//! "efficiency" mode (`ThreadPowerThrottling`, `EXECUTION_SPEED` controlled, state 0). The
//! process-wide opt-out (`use_console_timers`) already covers the process; a thread-level
//! setting overrides a thread that was throttled on its own (a thread created by a
//! throttled parent, or one that the system marked). Runs inside the loader lock: only one
//! system call, no allocation, no logging, no thread-local state (Rust's std aborts if its
//! per-thread state is touched before it set up). The counts are read later by [`counts`].

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static OK: AtomicU32 = AtomicU32::new(0);
static FAILED: AtomicU32 = AtomicU32::new(0);

/// Whether `VICTORY_THREAD_THROTTLE_OFF=1`.
pub fn throttle_off() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_THREAD_THROTTLE_OFF").is_some_and(|v| v == "1"))
}

/// `(threads that accepted, threads that refused)` so far.
pub fn counts() -> (u32, u32) {
    (OK.load(Relaxed), FAILED.load(Relaxed))
}

/// The calling thread opts out of power throttling (no-op with the switch off).
#[cfg(windows)]
pub fn opt_out_here() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, ThreadPowerThrottling,
    };
    if !throttle_off() {
        return;
    }
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: this thread's own setting; `state` outlives the call.
    let done = unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    } != 0;
    if done { &OK } else { &FAILED }.fetch_add(1, Relaxed);
}

#[cfg(not(windows))]
pub fn opt_out_here() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_counts_start_at_zero() {
        if std::env::var_os("VICTORY_THREAD_THROTTLE_OFF").is_none() {
            assert!(!throttle_off());
            opt_out_here();
            assert_eq!(counts(), (0, 0));
        }
    }
}
