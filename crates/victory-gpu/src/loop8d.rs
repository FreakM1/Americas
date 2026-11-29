//! Switches, rules and counters of loop 8d (`docs/notes-loop8d.md`): thread-level CPU load on a
//! machine with few logical processors (6 threads, no SMT). Everything is off unless its variable
//! is set; [`log`] is called with the frame-rate line (`crate::loop2::log`).
//!
//! - `VICTORY_AUTO_THREADS=1`: the pools are sized from the logical processor count ([`auto_pool`])
//!   instead of the fixed defaults (8 translating threads on any machine). A pool's own variable
//!   (`VICTORY_THIN_THREADS`, `VICTORY_LAND_THREADS`, `VICTORY_WIDE_THREADS`) still wins.
//! - `VICTORY_IDEAL_SPREAD=1`: every thread that asks to be kept on the fast cores (translators,
//!   wide helpers, landing threads) is given an ideal processor, round-robin over the processors
//!   but the first (interrupts) and the last (the submitting thread's, `VICTORY_SUBMIT_CORE`),
//!   so they do not all queue on the same one ([`ideal_for`]).
//! - `VICTORY_SPIN_POLITE=1`: the awake waits of the wide helpers give way (`yield_now`) every
//!   second round instead of every sixteenth, and the 2 ms wait for a guard change yields every
//!   few rounds ([`yield_every`]): on six cores a spinning helper takes a core a title thread
//!   wants.
//! - `VICTORY_TIMER_MS=<n>` (victory-hle, `use_console_timers`): the timer resolution asked for,
//!   instead of 1 ms (fewer timer interrupts; the title's 4 ms mixer sleep is still met).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const TARGET: &str = "victory_gpu::loop2";

fn flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == "1")
}

/// `VICTORY_AUTO_THREADS`.
pub(crate) fn auto_threads() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("VICTORY_AUTO_THREADS"))
}

/// The pools [`auto_pool`] sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pool {
    /// The threads that translate lists (`list::thin`).
    Thin,
    /// The helpers that spread the preparing (`shadow::wide`).
    Wide,
    /// The landing threads and the heap sync's record pool (`land`).
    Land,
}

/// The size of a pool on `logical` processors: translators take two thirds of them (the title's
/// own threads and the submitting thread need the rest), helpers a third, landers a sixth. Pure.
pub(crate) fn auto_pool(pool: Pool, logical: usize) -> usize {
    let n = logical.max(1);
    match pool {
        Pool::Thin => (n * 2 / 3).clamp(2, 8),
        Pool::Wide => (n / 3).clamp(2, 6),
        Pool::Land => (n / 6).clamp(1, 3),
    }
}

static AUTO: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// The size of `pool`: `asked` (its own variable) if set, else with `VICTORY_AUTO_THREADS` from
/// the processor count, else `default`.
pub(crate) fn pool_size(pool: Pool, asked: Option<usize>, default: usize) -> usize {
    if let Some(n) = asked {
        return n;
    }
    if !auto_threads() {
        return default;
    }
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let n = auto_pool(pool, logical);
    AUTO[pool as usize].store(n as u64, Relaxed);
    n
}

/// `VICTORY_THIN_THREADS`, or the auto size, or 8.
pub(crate) fn thin_threads() -> usize {
    let asked = std::env::var("VICTORY_THIN_THREADS").ok().and_then(|v| v.trim().parse().ok());
    // `VICTORY_PLAN9C=2`: half of the logical processors, unless the variable above is set.
    #[cfg(windows)]
    if asked.is_none()
        && let Some(n) = crate::loop9c::plan_threads()
    {
        return n;
    }
    pool_size(Pool::Thin, asked, 8).clamp(1, 32)
}

/// `VICTORY_IDEAL_SPREAD`.
fn ideal_spread() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("VICTORY_IDEAL_SPREAD"))
}

/// The ideal processor of the `i`-th thread on `logical` processors: `None` below four; else
/// round-robin over 1..=logical-2. Pure.
pub(crate) fn ideal_for(i: usize, logical: usize) -> Option<u8> {
    if !(4..=64).contains(&logical) {
        return None;
    }
    Some((1 + i % (logical - 2)) as u8)
}

static IDEAL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Called by every thread that asks to be kept on the fast cores (`cores::ask`), but the
/// submitting one: gives it an ideal processor with `VICTORY_IDEAL_SPREAD`.
pub(crate) fn ideal(what: &str) {
    if !ideal_spread() || what == "victory-submit" {
        return;
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let logical = std::thread::available_parallelism().map_or(0, |n| n.get());
    let Some(p) = ideal_for(NEXT.fetch_add(1, Relaxed) as usize, logical) else { return };
    let ok = set_ideal(p);
    IDEAL[0].fetch_add(1, Relaxed);
    IDEAL[1].fetch_add(u64::from(ok), Relaxed);
    tracing::debug!(what, ok, logical = p, "a thread is given an ideal processor (VICTORY_IDEAL_SPREAD)");
}

#[cfg(windows)]
fn set_ideal(logical: u8) -> bool {
    use windows_sys::Win32::System::Kernel::PROCESSOR_NUMBER;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadIdealProcessorEx};
    let wanted = PROCESSOR_NUMBER { Group: 0, Number: logical, Reserved: 0 };
    let mut before = PROCESSOR_NUMBER { Group: 0, Number: 0, Reserved: 0 };
    // SAFETY: our own thread; two numbers of our own.
    unsafe { SetThreadIdealProcessorEx(GetCurrentThread(), &wanted, &mut before) != 0 }
}

#[cfg(not(windows))]
fn set_ideal(_: u8) -> bool {
    false
}

/// `VICTORY_SPIN_POLITE`.
fn polite() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("VICTORY_SPIN_POLITE"))
}

/// Whether `VICTORY_SPIN_POLITE` is on.
pub(crate) fn polite_on() -> bool {
    polite()
}

/// After how many rounds of an awake wait the thread yields: `default` without the switch,
/// an eighth of it (at least 1) with it.
pub(crate) fn yield_every(default: u32) -> u32 {
    if polite() { (default / 8).max(1) } else { default }
}

static YIELDS: AtomicU64 = AtomicU64::new(0);

/// Whether round `turn` of an awake wait that yields every `default` rounds is to yield now
/// (counts the yields that only the switch added).
pub(crate) fn yield_at(turn: u32, default: u32) -> bool {
    let now = turn % yield_every(default) == 0;
    if now && polite() && turn % default != 0 {
        YIELDS.fetch_add(1, Relaxed);
    }
    now
}

/// One line per kind of change, with the frame-rate line.
pub(crate) fn log(_frames: f64) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if auto_threads() {
        ONCE.call_once(|| {
            tracing::info!(
                target: TARGET,
                "pool sizes picked from the processor count (VICTORY_AUTO_THREADS=1): thin {}, wide {}, land {} (0: sized by hand or not started)",
                AUTO[0].load(Relaxed),
                AUTO[1].load(Relaxed),
                AUTO[2].load(Relaxed)
            );
        });
    }
    if ideal_spread() {
        tracing::info!(
            target: TARGET,
            "threads given an ideal processor (VICTORY_IDEAL_SPREAD=1): {} asked, {} accepted",
            IDEAL[0].load(Relaxed),
            IDEAL[1].load(Relaxed)
        );
    }
    if polite() {
        tracing::info!(target: TARGET, "extra yields in awake waits (VICTORY_SPIN_POLITE=1), total: {}", YIELDS.load(Relaxed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_threads_get_four_translators() {
        assert_eq!(auto_pool(Pool::Thin, 6), 4);
        assert_eq!(auto_pool(Pool::Thin, 1), 2);
        assert_eq!(auto_pool(Pool::Thin, 32), 8);
        assert_eq!(auto_pool(Pool::Wide, 6), 2);
        assert_eq!(auto_pool(Pool::Wide, 64), 6);
        assert_eq!(auto_pool(Pool::Land, 6), 1);
        assert_eq!(auto_pool(Pool::Land, 64), 3);
    }

    #[test]
    fn own_variable_and_default_win_without_the_switch() {
        assert_eq!(pool_size(Pool::Thin, Some(3), 8), 3);
        if !auto_threads() {
            assert_eq!(pool_size(Pool::Thin, None, 8), 8);
        }
    }

    #[test]
    fn ideal_processors_skip_first_and_last() {
        assert_eq!(ideal_for(0, 3), None);
        let all: Vec<u8> = (0..8).map(|i| ideal_for(i, 6).unwrap()).collect();
        assert_eq!(all, [1, 2, 3, 4, 1, 2, 3, 4]);
        assert!(all.iter().all(|&p| p != 0 && p != 5));
    }

    #[test]
    fn polite_default_is_the_old_cadence() {
        if !polite() {
            assert_eq!(yield_every(16), 16);
            assert!(!yield_at(1, 16) && yield_at(16, 16));
        }
    }
}
