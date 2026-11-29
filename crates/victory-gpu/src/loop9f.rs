//! Counters of loop 9f (`docs/notes-loop9f.md`): how many of the fresh descriptor tables a frame
//! makes could be shared between lists. Everything here is off unless its variable is set; no
//! table is shared by this loop, and nothing was run in the game.
//!
//! - `VICTORY_TABLE_SPLIT=1`: the line `TABLE SHARE per frame` on target `victory_gpu::loop2`:
//!   tables asked for (a table not made in the list yet), repeats inside the list (the list's own
//!   `fresh_tables`), made, refused (no slots), and the made ones that could never be shared and
//!   why (a constant buffer entry, a UAV entry, entries picked by index), with their entries.
//! - `VICTORY_TABLE_PROBE=1` (implies the split): also keeps, for every table that is
//!   shareable by the plan, a hash of what its entries hold (the title's record words in order,
//!   the entry count and the title heap, NOT the table's address) and tells, against the tables
//!   made before, how many would have been found: made again in the same list at another address,
//!   made by another list in the same frame (the hit a cross-list share could have), or only seen
//!   in an earlier frame (not a hit: a slot is given back when its list has run). This is an
//!   upper bound: the words name a view and its generation, not the host resource the view
//!   resolves to now (a twin remade in between would make the real key differ), and the hash is
//!   64 bits.
//!
//! The reasons not to share are in the notes; this file only measures.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// `VICTORY_TABLE_PROBE=1`.
pub(crate) fn probe_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_TABLE_PROBE"))
}

/// `VICTORY_TABLE_SPLIT=1` (or the probe).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_TABLE_SPLIT") || probe_on())
}

/// Why a table cannot be shared between lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NotShared {
    /// A constant buffer entry: its bytes are copied per submission into the list's scratch.
    Cbv,
    /// A UAV entry: writes are tracked per list and the copy-back is the list's.
    Uav,
    /// Entries picked by an index the title computes: the span read depends on root constants.
    Indexed,
}

/// The reason a table of this plan group cannot be shared, `None` if it can.
pub(crate) fn classify(has_cbv: bool, has_uav: bool, indexed: bool) -> Option<NotShared> {
    if has_cbv {
        Some(NotShared::Cbv)
    } else if has_uav {
        Some(NotShared::Uav)
    } else if indexed {
        Some(NotShared::Indexed)
    } else {
        None
    }
}

/// What the probe found for a shareable table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Found {
    /// Not seen before.
    New,
    /// Made before by the same list (at another table address).
    SameList,
    /// Made in this frame by another list: what a cross-list share would hit.
    OtherList,
    /// Last made in an earlier frame.
    EarlierFrame,
}

const SHARDS: usize = 16;
/// Per shard; a shard past it is emptied (the probe then undercounts, never overcounts).
const SHARD_CAP: usize = 1 << 16;

/// The tables seen: content hash to (frame, list of the first maker in that frame).
pub(crate) struct Probe {
    shards: [Mutex<HashMap<u64, (u64, u64)>>; SHARDS],
}

impl Probe {
    pub(crate) fn new() -> Probe {
        Probe { shards: std::array::from_fn(|_| Mutex::new(HashMap::new())) }
    }

    /// Records a table of content `hash` made in `frame` by list `recording`, and what was known.
    pub(crate) fn see(&self, hash: u64, frame: u64, recording: u64) -> Found {
        let mut shard = self.shards[(hash >> 7) as usize % SHARDS].lock().unwrap_or_else(|e| e.into_inner());
        if shard.len() >= SHARD_CAP {
            shard.clear();
        }
        let found = match shard.get(&hash) {
            None => Found::New,
            Some(&(f, _)) if f != frame => Found::EarlierFrame,
            Some(&(_, r)) if r == recording => Found::SameList,
            Some(_) => Found::OtherList,
        };
        // The stamp stays the first maker's of the frame, so a hit is counted against it.
        if found == Found::New || found == Found::EarlierFrame {
            shard.insert(hash, (frame, recording));
        }
        found
    }
}

static PROBE: OnceLock<Probe> = OnceLock::new();

fn probe() -> &'static Probe {
    PROBE.get_or_init(Probe::new)
}

/// The frames presented (our own count: the queue's is diagnostics only).
static FRAME: AtomicU64 = AtomicU64::new(0);

/// A frame was presented (`queue.rs`).
#[inline]
pub(crate) fn next_frame() {
    if probe_on() {
        FRAME.fetch_add(1, Relaxed);
    }
}

#[derive(Clone, Copy)]
#[repr(usize)]
enum C {
    Asked,
    InList,
    Made,
    Refused,
    Cbv,
    Uav,
    Indexed,
    Shareable,
    SameList,
    OtherList,
    EarlierFrame,
    New,
    Entries,
    EntriesNotShared,
    EntriesOtherList,
}
const COUNTS: usize = 15;
const NAMES: [&str; COUNTS] = [
    "tables asked (not in the list yet)",
    "repeats inside the list (private, not asked)",
    "made",
    "refused (no slots)",
    "not shareable: constant buffer entry",
    "not shareable: UAV entry",
    "not shareable: entries picked by index",
    "shareable by the plan",
    "probe: again in the same list",
    "probe: made by another list this frame (cross-list hit)",
    "probe: seen only in an earlier frame",
    "probe: new content",
    "entries made",
    "entries of tables not shareable",
    "entries of tables a cross-list share would have hit",
];
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(c: C, n: u64) {
    COUNT[c as usize].fetch_add(n, Relaxed);
}

/// A table already made in the list was asked for again.
#[inline]
pub(crate) fn repeat() {
    if on() {
        add(C::InList, 1);
    }
}

/// No slots could be had for a table.
#[inline]
pub(crate) fn refused() {
    if on() {
        add(C::Asked, 1);
        add(C::Refused, 1);
    }
}

/// A table of `n` entries was made in list `recording`. `why`: [`classify`]; `content`: the hash
/// of its entries' record words, needed (`Some`) only with the probe on.
pub(crate) fn made(n: u32, why: Option<NotShared>, content: Option<u64>, recording: u64) {
    if !on() {
        return;
    }
    let n = u64::from(n);
    add(C::Asked, 1);
    add(C::Made, 1);
    add(C::Entries, n);
    match why {
        Some(why) => {
            add(
                match why {
                    NotShared::Cbv => C::Cbv,
                    NotShared::Uav => C::Uav,
                    NotShared::Indexed => C::Indexed,
                },
                1,
            );
            add(C::EntriesNotShared, n);
        }
        None => {
            add(C::Shareable, 1);
            if let Some(hash) = content {
                match probe().see(hash, FRAME.load(Relaxed), recording) {
                    Found::New => add(C::New, 1),
                    Found::SameList => add(C::SameList, 1),
                    Found::EarlierFrame => add(C::EarlierFrame, 1),
                    Found::OtherList => {
                        add(C::OtherList, 1);
                        add(C::EntriesOtherList, n);
                    }
                }
            }
        }
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !on() {
        return;
    }
    let frames = frames.max(1e-9);
    let totals: Vec<f64> = (0..COUNTS).map(|i| COUNT[i].swap(0, Relaxed) as f64).collect();
    if totals.iter().all(|&n| n == 0.0) {
        return;
    }
    let mut text: Vec<String> =
        (0..COUNTS).filter(|&i| totals[i] > 0.0).map(|i| format!("{} {:.0}", NAMES[i], totals[i] / frames)).collect();
    let probed = totals[C::SameList as usize] + totals[C::OtherList as usize] + totals[C::EarlierFrame as usize] + totals[C::New as usize];
    if probed > 0.0 {
        text.push(format!(
            "cross-list hit rate of shareable tables {:.1} %, of all made {:.1} %",
            100.0 * totals[C::OtherList as usize] / probed,
            100.0 * totals[C::OtherList as usize] / totals[C::Made as usize].max(1.0)
        ));
    }
    tracing::info!(target: "victory_gpu::loop2", "TABLE SHARE per frame (VICTORY_TABLE_PROBE={}): {}", u8::from(probe_on()), text.join("; "));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn reasons_are_told_in_order() {
        assert_eq!(classify(true, true, true), Some(NotShared::Cbv));
        assert_eq!(classify(false, true, true), Some(NotShared::Uav));
        assert_eq!(classify(false, false, true), Some(NotShared::Indexed));
        assert_eq!(classify(false, false, false), None);
    }

    #[test]
    fn the_probe_tells_where_a_table_was_made_before() {
        let p = Probe::new();
        assert_eq!(p.see(5, 1, 10), Found::New);
        assert_eq!(p.see(5, 1, 10), Found::SameList);
        assert_eq!(p.see(5, 1, 11), Found::OtherList);
        assert_eq!(p.see(5, 2, 11), Found::EarlierFrame);
        assert_eq!(p.see(5, 2, 12), Found::OtherList);
        assert_eq!(p.see(6, 2, 12), Found::New);
    }

    #[test]
    fn threads_racing_on_the_same_contents_have_one_first_maker() {
        let p = Arc::new(Probe::new());
        let firsts = Arc::new(AtomicU64::new(0));
        let others = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4u64)
            .map(|t| {
                let (p, firsts, others) = (p.clone(), firsts.clone(), others.clone());
                std::thread::spawn(move || {
                    for k in 0..5000u64 {
                        match p.see(k * 977, 7, 100 + t) {
                            Found::New => firsts.fetch_add(1, Relaxed),
                            Found::OtherList | Found::SameList => others.fetch_add(1, Relaxed),
                            Found::EarlierFrame => panic!("same frame"),
                        };
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // Each content has exactly one first maker; the other three asks of it are hits.
        assert_eq!(firsts.load(Relaxed), 5000);
        assert_eq!(others.load(Relaxed), 15000);
    }

    #[test]
    fn counters_stay_off_without_the_switch() {
        if !on() {
            made(4, None, Some(1), 1);
            repeat();
            refused();
            assert_eq!(COUNT[C::Asked as usize].load(Relaxed), 0);
        }
    }
}
