//! Switches, rules and counters of loop 8f (`docs/notes-loop8f.md`): fewer, larger copies for the
//! PREP COPY path and cheaper bookkeeping after the BACK read-backs. All off unless the variable
//! is set; [`log`] is called with the frame-rate line (`crate::loop2::log`).
//!
//! - `VICTORY_COPY_MERGE=1`: copies (from, to, bytes) handed to `shadow::copy_all` and the
//!   snapshots of `shadow::take_snapshots` that follow each other in both source and destination
//!   are one copy ([`merge`], pure, tested). Order is kept; ranges that would overlap are not merged.
//! - `VICTORY_COPY_WIDE_MB=<n>`: the size from which `copy_all` spreads over the helper threads
//!   (4 MiB before).
//! - `VICTORY_DONE_SORTED=1`: `Shadow::copy_back_done` removes a submission's ranges from the
//!   pending list by binary search instead of `contains` for each (quadratic for thousands of
//!   ranges, under the `pending` lock).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const TARGET: &str = "victory_gpu::loop2";

fn flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == "1")
}

/// `VICTORY_COPY_MERGE`.
pub(crate) fn copy_merge() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("VICTORY_COPY_MERGE"))
}

/// `VICTORY_DONE_SORTED`.
pub(crate) fn done_sorted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("VICTORY_DONE_SORTED"))
}

/// Bytes from which `copy_all` goes wide: `VICTORY_COPY_WIDE_MB` or 4 MiB.
pub(crate) fn wide_from() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("VICTORY_COPY_WIDE_MB")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map_or(4 << 20, |mb| mb.clamp(1, 1024) << 20)
    })
}

static COPIES_IN: AtomicU64 = AtomicU64::new(0);
static COPIES_OUT: AtomicU64 = AtomicU64::new(0);
static DONE_FAST: AtomicU64 = AtomicU64::new(0);

fn overlap(a: usize, la: usize, b: usize, lb: usize) -> bool {
    a < b + lb && b < a + la
}

/// `copies` (from, to, bytes) with each copy that continues the one before it (both addresses
/// follow on) joined to it. Same order, same bytes to the same places. Empty copies are dropped
/// (they copy nothing). A join is made only if the joined source and destination do not overlap.
pub(crate) fn merge(copies: Vec<(usize, usize, usize)>) -> Vec<(usize, usize, usize)> {
    let before = copies.len();
    let mut out: Vec<(usize, usize, usize)> = Vec::with_capacity(copies.len());
    for (src, dst, len) in copies {
        if len == 0 {
            continue;
        }
        if let Some(last) = out.last_mut() {
            let joined = last.2 + len;
            if last.0 + last.2 == src && last.1 + last.2 == dst && !overlap(last.0, joined, last.1, joined) {
                last.2 = joined;
                continue;
            }
        }
        out.push((src, dst, len));
    }
    COPIES_IN.fetch_add(before as u64, Relaxed);
    COPIES_OUT.fetch_add(out.len() as u64, Relaxed);
    out
}

/// `copies`, merged with `VICTORY_COPY_MERGE`.
pub(crate) fn prepare(copies: Vec<(usize, usize, usize)>) -> Vec<(usize, usize, usize)> {
    if copy_merge() { merge(copies) } else { copies }
}

/// Removes from `pending` every range in `ranges`, as `pending.retain(|r| !ranges.contains(r))`
/// does, by binary search in a sorted copy of `ranges` when there are many.
pub(crate) fn remove_done(pending: &mut Vec<(usize, usize)>, ranges: &[(usize, usize)]) {
    if ranges.len() < 8 {
        pending.retain(|r| !ranges.contains(r));
        return;
    }
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    DONE_FAST.fetch_add(1, Relaxed);
    pending.retain(|r| sorted.binary_search(r).is_err());
}

/// One line with the frame-rate line.
pub(crate) fn log(_frames: f64) {
    if copy_merge() {
        tracing::info!(
            target: TARGET,
            "copies merged (VICTORY_COPY_MERGE=1), total: {} in, {} out",
            COPIES_IN.load(Relaxed),
            COPIES_OUT.load(Relaxed)
        );
    }
    if done_sorted() {
        tracing::info!(target: TARGET, "pending lists cleared by search (VICTORY_DONE_SORTED=1), total: {}", DONE_FAST.load(Relaxed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(copies: &[(usize, usize, usize)], src: &[u8], dst: &mut [u8]) {
        let (s, d) = (src.as_ptr() as usize, dst.as_mut_ptr() as usize);
        for &(a, b, n) in copies {
            unsafe { std::ptr::copy_nonoverlapping((s + a) as *const u8, (d + b) as *mut u8, n) };
        }
    }

    #[test]
    fn adjacent_copies_join_and_copy_the_same() {
        let src: Vec<u8> = (0..4096).map(|i| (i * 13 + i / 7) as u8).collect();
        let list = vec![(0, 2000, 100), (100, 2100, 50), (150, 2150, 0), (150, 2150, 10), (300, 2300, 20), (320, 2320, 5), (400, 2500, 8), (408, 2508, 8), (416, 2600, 8)];
        let merged = merge(list.clone());
        assert_eq!(merged, vec![(0, 2000, 160), (300, 2300, 25), (400, 2500, 16), (416, 2600, 8)]);
        let (mut a, mut b) = (vec![0u8; 4096], vec![0u8; 4096]);
        run(&list, &src, &mut a);
        run(&merged, &src, &mut b);
        assert!(a == b);
    }

    #[test]
    fn overlapping_joins_are_refused() {
        // Source 0..20 and destination 10..30 would overlap once joined.
        let list = vec![(0, 10, 10), (10, 20, 10)];
        assert_eq!(merge(list.clone()), list);
    }

    #[test]
    fn done_removal_equals_retain() {
        let pending: Vec<(usize, usize)> = (0..100).map(|i| (i * 10, i * 10 + 5)).collect();
        for n in [0usize, 3, 8, 50] {
            let ranges: Vec<(usize, usize)> = (0..n).map(|i| (((i * 7) % 100) * 10, ((i * 7) % 100) * 10 + 5)).collect();
            let mut a = pending.clone();
            a.retain(|r| !ranges.contains(r));
            let mut b = pending.clone();
            remove_done(&mut b, &ranges);
            assert_eq!(a, b, "{n}");
        }
    }
}
