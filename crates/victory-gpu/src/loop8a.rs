//! Switches and counters of loop 8a (`docs/notes-loop8a.md`): less CPU in the descriptor heap
//! sync and in the writes of constant buffer views. Everything here is off unless its variable
//! is set; the counters are read by [`log`] with the frame-rate line.
//!
//! - `VICTORY_SYNC_INLINE=<n>`: a step of the heap sync (`descriptor::sync_heaps`) that has `n`
//!   items or fewer (pages, or slots) runs on the calling thread instead of being handed to the
//!   pool of record threads (a wake-up of up to 5 threads, a lock and a wait for the slowest).
//! - `VICTORY_SYNC_EARLY_BACKOFF=1`: the early rounds of the heap sync thread (every 4 ms while
//!   no submission asks) wait twice, four and eight times as long after each round that found
//!   nothing; a round that finds something, or a submission's, goes back to the base wait.
//! - `VICTORY_CBV_MEMO=count|1`: a dynamic slot whose constant buffer view and raw twin are
//!   made again from the same buffer, address and size it was made from, with nothing written
//!   to the slot since, is left as it is (`1`); `count` only counts how often that would be.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

fn number(name: &str) -> usize {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// `VICTORY_SYNC_INLINE`: 0 (off) or the most items of a step done on the calling thread.
pub(crate) fn sync_inline() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| number("VICTORY_SYNC_INLINE"))
}

/// Whether a step of `items` goes on the calling thread under a limit of `below` (0: never).
fn inline_for(items: usize, below: usize) -> bool {
    below > 0 && items <= below
}

/// `each_view` of `crate::land` for `count` jobs that hold `items` things in all; with
/// `VICTORY_SYNC_INLINE` a small step is done here, in order, with no hand-over.
#[cfg(windows)]
pub(crate) fn each_view(records: bool, count: usize, items: usize, f: &(dyn Fn(usize) + Sync)) {
    if count >= 2 && inline_for(items, sync_inline()) {
        INLINE[0].fetch_add(1, Relaxed);
        (0..count).for_each(f);
    } else {
        if count >= 2 && sync_inline() > 0 {
            INLINE[1].fetch_add(1, Relaxed);
        }
        crate::land::each_view(records, count, f);
    }
}

/// Steps kept on the calling thread, steps handed over (only counted while the switch is on).
static INLINE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// `VICTORY_SYNC_EARLY_BACKOFF=1`.
fn backoff_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SYNC_EARLY_BACKOFF").is_some_and(|v| v == "1"))
}

/// The wait after `idle` early rounds in a row that found nothing.
fn backed_off(base: Duration, idle: u32) -> Duration {
    base * (1u32 << idle.min(3))
}

/// What rounds found since the sync thread last looked, and early rounds in a row that found
/// nothing.
static FOUND: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicU32 = AtomicU32::new(0);
/// Early rounds made, of them empty.
static EARLY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// What a round of the sync found (pages looked at, slots mirrored).
#[allow(dead_code)]
pub(crate) fn round_found(n: u64) {
    if backoff_on() && n > 0 {
        FOUND.fetch_add(n, Relaxed);
    }
}

/// The wait of the sync thread between early rounds, `base` without the switch.
#[allow(dead_code)]
pub(crate) fn early_every(base: Duration) -> Duration {
    if backoff_on() { backed_off(base, IDLE.load(Relaxed)) } else { base }
}

/// A round of the sync thread is over (`asked`: for a submission, else an early one).
#[allow(dead_code)]
pub(crate) fn round_over(asked: bool) {
    if !backoff_on() {
        return;
    }
    let found = FOUND.swap(0, Relaxed) > 0;
    if found || asked {
        IDLE.store(0, Relaxed);
    } else {
        let _ = IDLE.fetch_update(Relaxed, Relaxed, |i| Some((i + 1).min(3)));
    }
    if !asked {
        EARLY[0].fetch_add(1, Relaxed);
        EARLY[1].fetch_add(u64::from(!found), Relaxed);
    }
}

/// `VICTORY_CBV_MEMO`: 0 off, 1 count only, 2 skip.
pub(crate) fn memo_mode() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| memo_mode_of(std::env::var("VICTORY_CBV_MEMO").ok().as_deref()))
}

fn memo_mode_of(value: Option<&str>) -> u8 {
    match value.map(str::trim) {
        Some("count") => 1,
        Some("1") => 2,
        _ => 0,
    }
}

/// What a dynamic slot was last made from by a constant buffer view of title memory in place:
/// the buffer (its address), the address in it and the size. One entry per slot, allocated when
/// first asked (only with the switch on). An entry is valid until anything else writes the slot
/// ([`SlotMemo::forget`]).
pub(crate) struct SlotMemo {
    slots: OnceLock<Box<[[AtomicU64; 3]]>>,
    count: usize,
}

/// Since the last line: constant buffer views asked for, of them the same as the slot's.
static MEMO: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

impl SlotMemo {
    pub(crate) fn new(count: u32) -> Self {
        SlotMemo { slots: OnceLock::new(), count: count as usize }
    }

    fn slots(&self) -> &[[AtomicU64; 3]] {
        self.slots.get_or_init(|| (0..self.count).map(|_| Default::default()).collect())
    }

    /// Whether slot `index` was made from exactly this and not written since (a key is never
    /// 0: the address of a live buffer is not).
    pub(crate) fn same(&self, index: u32, buffer: u64, gpu: u64, size: u32) -> bool {
        MEMO[0].fetch_add(1, Relaxed);
        let Some(slot) = self.slots().get(index as usize) else { return false };
        let hit = buffer != 0
            && slot[0].load(Relaxed) == buffer
            && slot[1].load(Relaxed) == gpu
            && slot[2].load(Relaxed) == u64::from(size);
        MEMO[1].fetch_add(u64::from(hit), Relaxed);
        hit
    }

    /// Slot `index` was made from this.
    pub(crate) fn made(&self, index: u32, buffer: u64, gpu: u64, size: u32) {
        if let Some(slot) = self.slots().get(index as usize) {
            slot[0].store(buffer, Relaxed);
            slot[1].store(gpu, Relaxed);
            slot[2].store(u64::from(size), Relaxed);
        }
    }

    /// Something else wrote slot `index`. Free while the switch is off.
    #[inline]
    pub(crate) fn forget(&self, index: u32) {
        if memo_mode() == 0 {
            return;
        }
        if let Some(slot) = self.slots.get().and_then(|s| s.get(index as usize)) {
            slot[0].store(0, Relaxed);
        }
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    let frames = frames.max(1e-9);
    let [kept, handed] = [0, 1].map(|i| INLINE[i].swap(0, Relaxed) as f64);
    if kept + handed > 0.0 {
        tracing::info!(
            "heap sync steps per frame (VICTORY_SYNC_INLINE={}): {:.1} done on the calling thread, {:.1} handed to the pool",
            sync_inline(),
            kept / frames,
            handed / frames
        );
    }
    let [early, empty] = [0, 1].map(|i| EARLY[i].swap(0, Relaxed) as f64);
    if early > 0.0 {
        tracing::info!(
            "early heap sync rounds per frame (VICTORY_SYNC_EARLY_BACKOFF=1): {:.1}, {:.1} of them found nothing",
            early / frames,
            empty / frames
        );
    }
    let [asked, same] = [0, 1].map(|i| MEMO[i].swap(0, Relaxed) as f64);
    if asked > 0.0 {
        let count = memo_mode() == 1;
        tracing::info!(
            "constant buffer views of title memory in place per frame (VICTORY_CBV_MEMO={}): {:.0} asked for, {:.0} the same as the slot's own{}",
            if count { "count" } else { "1" },
            asked / frames,
            same / frames,
            if count { " (counted only)" } else { " (not made again)" }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_decision() {
        assert!(!inline_for(0, 0));
        assert!(!inline_for(10, 0));
        assert!(inline_for(10, 10));
        assert!(!inline_for(11, 10));
    }

    #[cfg(windows)]
    #[test]
    fn every_job_runs_once() {
        let seen = std::sync::Mutex::new(Vec::new());
        each_view(true, 5, 5, &|n| seen.lock().unwrap().push(n));
        let mut seen = seen.into_inner().unwrap();
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn backoff_grows_and_stops() {
        let base = Duration::from_millis(4);
        assert_eq!(backed_off(base, 0), base);
        assert_eq!(backed_off(base, 1), base * 2);
        assert_eq!(backed_off(base, 3), base * 8);
        assert_eq!(backed_off(base, 9), base * 8);
    }

    #[test]
    fn memo_mode_names() {
        assert_eq!(memo_mode_of(None), 0);
        assert_eq!(memo_mode_of(Some("count")), 1);
        assert_eq!(memo_mode_of(Some(" 1 ")), 2);
        assert_eq!(memo_mode_of(Some("0")), 0);
        assert_eq!(memo_mode_of(Some("x")), 0);
    }

    #[test]
    fn memo_hits_only_the_same_and_unwritten() {
        let memo = SlotMemo::new(8);
        assert!(!memo.same(3, 0x10, 0x2000, 256));
        memo.made(3, 0x10, 0x2000, 256);
        assert!(memo.same(3, 0x10, 0x2000, 256));
        assert!(!memo.same(3, 0x11, 0x2000, 256));
        assert!(!memo.same(3, 0x10, 0x2100, 256));
        assert!(!memo.same(3, 0x10, 0x2000, 512));
        assert!(!memo.same(4, 0x10, 0x2000, 256));
        assert!(!memo.same(99, 0x10, 0x2000, 256));
        // A null buffer is never a hit, even on a slot never made.
        assert!(!memo.same(5, 0, 0, 0));
    }

    #[test]
    fn forgotten_slot_is_not_a_hit() {
        // `forget` does nothing while the switch is off; test the store it makes directly.
        let memo = SlotMemo::new(4);
        memo.made(1, 7, 8, 9);
        memo.slots()[1][0].store(0, Relaxed);
        assert!(!memo.same(1, 7, 8, 9));
    }
}
