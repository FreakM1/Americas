//! Switches of loop 7d (`docs/notes-loop7d.md`): threads, priorities and scheduling on a six-core,
//! six-thread processor. Everything here is off unless its variable is set.
//!
//! - `VICTORY_SUBMIT_CORE=1|2`: the thread that prepares and sends submissions (the one a frame
//!   waits for) gets a core of its own. 1: it is told that core is its ideal processor and the
//!   threads of ours that ask for a place are told another one (the scheduler may still move any of
//!   them); 2: as 1, and the core is also taken from every thread of the process that has no
//!   selection of its own (the title's too) and the submitting thread is bound to it.
//!   (`VICTORY_LANE_CORE` does this only where the processor has two kinds of cores or a larger
//!   cache on some; on six alike cores it asked for nothing.)
//! - `VICTORY_SPREAD_THREADS=1`: the other threads of ours that ask for a place (translators,
//!   relay, late-wait, helpers) get ideal processors in turn on the cores that are not the
//!   submitting thread's, when `VICTORY_SUBMIT_CORE` picked one.
//! - `VICTORY_THREAD_PLAN=1`: priorities of the threads of ours as one plan (submitting thread
//!   highest, relay above normal, late-wait below normal); each `VICTORY_*_PRIORITY` still wins.
//! - `VICTORY_THIN_ADAPT=1`: the number of translating threads that run at once follows the load
//!   (see [`next_cap`]); `VICTORY_THIN_ACTIVE` set wins.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// `VICTORY_SUBMIT_CORE`: 0 (off), 1 (ideal processors), 2 (ideal processors and the core kept
/// from the rest).
pub(crate) fn submit_core() -> u32 {
    static MODE: OnceLock<u32> = OnceLock::new();
    *MODE.get_or_init(|| mode_of(std::env::var("VICTORY_SUBMIT_CORE").ok().as_deref()))
}

fn mode_of(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).map_or(0, |m| m.min(2))
}

/// `VICTORY_SPREAD_THREADS=1` (off by default).
pub(crate) fn spread() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SPREAD_THREADS"))
}

/// `VICTORY_THREAD_PLAN=1` (off by default).
fn plan() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_THREAD_PLAN"))
}

/// What a thread's priority is where its own variable (`name`) is not set: `default`, or the
/// plan's.
pub(crate) fn plan_default(name: &str, default: i32) -> i32 {
    if plan() { planned(name).unwrap_or(default) } else { default }
}

/// The plan: the submitting thread is the one a frame waits for (highest); the relay lands what
/// the card has run beside it (above normal); the late-wait thread resets lists, which nothing
/// waits for (below normal). The translating threads keep the normal priority they have.
fn planned(name: &str) -> Option<i32> {
    match name {
        "VICTORY_SUBMIT_PRIORITY" => Some(2),
        "VICTORY_RELAY_PRIORITY" => Some(1),
        "VICTORY_LATE_PRIORITY" => Some(-1),
        _ => None,
    }
}

/// `VICTORY_THIN_ADAPT=1` (off by default).
pub(crate) fn adapt() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_THIN_ADAPT"))
}

/// `VICTORY_THIN_ADAPT_MIN` (3): the fewest translating threads the adaptation leaves running.
pub(crate) fn adapt_min() -> usize {
    std::env::var("VICTORY_THIN_ADAPT_MIN").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(3usize).max(1)
}

/// The system's CPU use (percent) at or above which the adaptation takes a thread away.
const BUSY_HIGH: u32 = 95;
/// The system's CPU use below which it may give one back, if work was turned away.
const BUSY_LOW: u32 = 85;
/// Microseconds between two looks at the load.
const WINDOW_US: u64 = 500_000;

/// How many translating threads may run at once for the next window. `busy`: the system's CPU
/// use in percent over the last one; `refused`: the times a thread found work and no place.
/// Saturated: one less, to `min`. Not busy and work was turned away: one more, to `max`.
/// In between: as it was.
pub(crate) fn next_cap(cap: usize, min: usize, max: usize, busy: u32, refused: u32) -> usize {
    let (max, cap) = (max.max(1), cap.max(1));
    let min = min.clamp(1, max);
    let cap = cap.clamp(min, max);
    if busy >= BUSY_HIGH {
        (cap - 1).max(min)
    } else if busy < BUSY_LOW && refused > 0 {
        (cap + 1).min(max)
    } else {
        cap
    }
}

/// Percent of the processors' time that was not idle between two readings of
/// `(idle, kernel, user)` (kernel includes idle, as `GetSystemTimes` says).
pub(crate) fn busy_percent(before: (u64, u64, u64), now: (u64, u64, u64)) -> u32 {
    let total = now.1.wrapping_sub(before.1).wrapping_add(now.2.wrapping_sub(before.2));
    if total == 0 {
        return 0;
    }
    let idle = now.0.wrapping_sub(before.0).min(total);
    (100 - idle * 100 / total) as u32
}

fn system_times() -> Option<(u64, u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: three out parameters of our own.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let long = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Some((long(idle), long(kernel), long(user)))
}

static LAST_US: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);
static TIMES: Mutex<Option<(u64, u64, u64)>> = Mutex::new(None);

/// A thread found work and no place (a gate of translating threads is full).
#[inline]
pub(crate) fn refused() {
    REFUSED.fetch_add(1, Relaxed);
}

/// Called by a thread that gives its place back: once a window, the one that finds the window
/// over looks at the load and sets `cap` (between `min` and `max`).
pub(crate) fn tick(cap: &AtomicUsize, min: usize, max: usize) {
    let now = crate::loop2::now_us();
    let last = LAST_US.load(Relaxed);
    if now.saturating_sub(last) < WINDOW_US || LAST_US.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
        return;
    }
    let Some(times) = system_times() else { return };
    let before = TIMES.lock().unwrap_or_else(|e| e.into_inner()).replace(times);
    let Some(before) = before else { return };
    let busy = busy_percent(before, times);
    let refused = REFUSED.swap(0, Relaxed);
    let was = cap.load(Relaxed);
    let next = next_cap(was, min, max, busy, refused);
    if next != was {
        cap.store(next, Relaxed);
        tracing::info!(was, now = next, busy, refused, "translating threads allowed at once follow the load (VICTORY_THIN_ADAPT)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_is_zero_one_or_two() {
        assert_eq!([None, Some(""), Some("x"), Some("0"), Some("1"), Some(" 2 "), Some("7")].map(mode_of), [0, 0, 0, 0, 1, 2, 2]);
    }

    #[test]
    fn a_saturated_system_loses_threads_down_to_the_least_and_an_idle_one_with_work_waiting_gains() {
        // Saturated: one less each window, never below min.
        assert_eq!(next_cap(4, 3, 4, 99, 0), 3);
        assert_eq!(next_cap(3, 3, 4, 99, 50), 3);
        assert_eq!(next_cap(8, 3, 8, 95, 0), 7);
        // Room and work turned away: one more, never above max.
        assert_eq!(next_cap(3, 3, 4, 70, 5), 4);
        assert_eq!(next_cap(4, 3, 4, 70, 5), 4);
        // Room but nothing turned away, or in between: as it was.
        assert_eq!(next_cap(3, 3, 4, 70, 0), 3);
        assert_eq!(next_cap(3, 3, 4, 90, 5), 3);
        // Odd bounds are put right.
        assert_eq!(next_cap(0, 0, 0, 99, 0), 1);
        assert_eq!(next_cap(9, 5, 2, 10, 1), 2);
        // Whatever the load, the answer stays between min and max.
        for busy in [0, 50, 84, 85, 94, 95, 100] {
            for refused in [0, 1, 1000] {
                for cap in 0..12 {
                    let n = next_cap(cap, 2, 6, busy, refused);
                    assert!((2..=6).contains(&n), "{cap} {busy} {refused} -> {n}");
                }
            }
        }
    }

    #[test]
    fn busy_is_what_was_not_idle() {
        assert_eq!(busy_percent((0, 0, 0), (0, 0, 0)), 0);
        assert_eq!(busy_percent((0, 0, 0), (100, 100, 0)), 0);
        assert_eq!(busy_percent((0, 0, 0), (0, 100, 100)), 100);
        assert_eq!(busy_percent((10, 20, 30), (35, 70, 80)), 75);
        // Idle larger than the total (clock skew): none busy, no wrap.
        assert_eq!(busy_percent((0, 0, 0), (500, 100, 0)), 0);
    }

    #[test]
    fn the_plan_names_the_three_threads_only() {
        assert_eq!(planned("VICTORY_SUBMIT_PRIORITY"), Some(2));
        assert_eq!(planned("VICTORY_RELAY_PRIORITY"), Some(1));
        assert_eq!(planned("VICTORY_LATE_PRIORITY"), Some(-1));
        assert_eq!(planned("VICTORY_THIN_PRIORITY"), None);
        // Off: the default.
        assert_eq!(plan_default("VICTORY_SUBMIT_PRIORITY", 1), 1);
    }

    #[test]
    fn the_system_times_can_be_read() {
        let (idle, kernel, user) = system_times().expect("GetSystemTimes");
        assert!(kernel >= idle && kernel + user > 0);
    }
}
