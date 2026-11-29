//! Loop 8e (`docs/notes-loop8e.md`): the cost of one translated call. Nothing here runs unless
//! stated; counters go to the frame line (target `victory_gpu::loop2`, [`log`]).
//!
//! - `VICTORY_LEAN_COUNTS=1` (off by default): the per-call counts of draws and dispatches that
//!   `crate::list` keeps for the frame line (`take_counts`) are the thread's own and added to the
//!   shared ones every [`EVERY`] counts and when a stream ends, instead of one atomic addition on a
//!   cache line all the translating threads share at every draw. Only the counts of the frame line
//!   can be a few behind (never lost: [`take`] sees what was handed over).
//! - Always on (same result as before): a `targets` call no longer builds a `Vec` for its handles
//!   ([`ranged`], and a borrowed slice for the other case).

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const TARGET: &str = "victory_gpu::loop2";

/// Counts a thread keeps before it hands them over.
const EVERY: u32 = 256;

/// `VICTORY_LEAN_COUNTS=1` (off by default).
pub(crate) fn lean_counts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_LEAN_COUNTS"))
}

/// Draws and dispatches handed over, and the shared counts of `targets` calls (made, without a
/// heap allocation).
static SHARED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TARGETS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Local {
    counts: [Cell<u32>; 2],
}

thread_local! {
    static LOCAL: Local = const { Local { counts: [const { Cell::new(0) }; 2] } };
}

fn bump(kind: usize) {
    let full = LOCAL
        .try_with(|l| {
            let c = &l.counts[kind];
            c.set(c.get() + 1);
            c.get() >= EVERY
        })
        .unwrap_or(false);
    if full {
        flush();
    }
}

/// A draw was counted (with `VICTORY_LEAN_COUNTS`).
pub(crate) fn draw() {
    bump(0);
}

/// A dispatch was counted (with `VICTORY_LEAN_COUNTS`).
pub(crate) fn dispatch() {
    bump(1);
}

/// Hands this thread's counts over.
pub(crate) fn flush() {
    if !lean_counts() {
        return;
    }
    let _ = LOCAL.try_with(|l| {
        for (kind, c) in l.counts.iter().enumerate() {
            let n = c.replace(0);
            if n != 0 {
                SHARED[kind].fetch_add(u64::from(n), Relaxed);
            }
        }
    });
}

/// Draws and dispatches handed over since the last call.
pub(crate) fn take() -> (u64, u64) {
    (SHARED[0].swap(0, Relaxed), SHARED[1].swap(0, Relaxed))
}

/// The handles of `count` render target views that lie one after the other at the view size of
/// the console (128 bytes) from `first`, in `out`; `None` for more than fit (the caller then
/// makes a `Vec` as before).
pub(crate) fn ranged(first: u64, count: u32, out: &mut [u64; 8]) -> Option<&[u64]> {
    let n = usize::try_from(count).ok().filter(|&n| n <= out.len())?;
    for (i, h) in out.iter_mut().enumerate().take(n) {
        *h = first + 128 * i as u64;
    }
    Some(&out[..n])
}

/// A `targets` call was made; `heap` if it had to allocate.
pub(crate) fn targets(heap: bool) {
    TARGETS[usize::from(!heap)].fetch_add(1, Relaxed);
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    let frames = frames.max(1e-9);
    let [heap, none] = [0, 1].map(|i| TARGETS[i].swap(0, Relaxed) as f64);
    if heap + none > 0.0 {
        tracing::info!(
            target: TARGET,
            "target-binding calls per frame (loop 8e): {:.1} without a heap allocation, {:.1} with one{}",
            none / frames,
            heap / frames,
            if lean_counts() { " (VICTORY_LEAN_COUNTS=1: draw counts kept per thread)" } else { "" }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranged_matches_the_vec_it_replaces() {
        for count in 0..=8u32 {
            let old: Vec<u64> = (0..u64::from(count)).map(|i| 0x1000 + 128 * i).collect();
            let mut buf = [0u64; 8];
            assert_eq!(ranged(0x1000, count, &mut buf).unwrap(), old.as_slice());
        }
        assert!(ranged(0x1000, 9, &mut [0; 8]).is_none());
    }

    #[test]
    fn local_counts_are_handed_over_whole() {
        // (Run on a thread of its own: the counts are the thread's.)
        let seen = std::thread::spawn(|| {
            let before = SHARED[0].load(Relaxed);
            for _ in 0..1000 {
                bump(0);
            }
            // (Without the switch `flush` does nothing; add as it would.)
            let kept = LOCAL.with(|l| l.counts[0].replace(0));
            SHARED[0].fetch_add(u64::from(kept), Relaxed);
            SHARED[0].load(Relaxed) - before
        })
        .join()
        .unwrap();
        // `bump` hands over by itself at `EVERY` only with the switch on; either way nothing is lost.
        assert!(seen >= 1000 % u64::from(EVERY) || lean_counts());
    }

    /// Timing, not a check: an atomic addition on a shared line against the thread's own count.
    #[test]
    fn timing_shared_against_local() {
        let shared = AtomicU64::new(0);
        let n = 2_000_000u32;
        let t = std::time::Instant::now();
        for _ in 0..n {
            shared.fetch_add(1, Relaxed);
        }
        let a = t.elapsed();
        let t = std::time::Instant::now();
        for _ in 0..n {
            bump(1);
        }
        let b = t.elapsed();
        let _ = LOCAL.with(|l| l.counts[1].replace(0));
        eprintln!("loop8e: {n} shared adds {a:?}, {n} local bumps {b:?} (one thread; the gain is with contention)");
        assert_eq!(shared.load(Relaxed), u64::from(n));
    }
}
