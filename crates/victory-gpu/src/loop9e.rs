//! Switches and counters of loop 9e (`docs/notes-loop9e.md`): the root views of a draw and the
//! indirect call paths beyond bind. Everything here is off unless its variable is set. Nothing was
//! run in the game.
//!
//! - `VICTORY_ROOT_SHARE=1`: the one-slot tables that show a root SRV (`draw.rs`
//!   `State::root_srv_table`) are shared between the lists. Today every list makes its own slot per
//!   distinct (heap, address) it binds: a slot ask of the heap (the lock of loop 9a) and a
//!   `CreateShaderResourceView` with its bookkeeping, and gives it back when it has run, although
//!   what the slot shows (the host buffer, the offset from its start, the length in bytes) is the
//!   same in most lists of a frame (the same mesh streams, the same arguments buffers). With the
//!   switch a slot is found by exactly that (heap, buffer, offset, length), reference counted:
//!   the first list to need it makes it, the others take a reference, and the slot goes back to
//!   the heap when the last list that holds it has run. The slot holds the buffer (as before), so
//!   the key cannot name a buffer that is gone and made again at the same address.
//!   The contents of a slot are a function of its key alone, so a shared slot shows what the
//!   private one would have; what a list still does for itself is the refresh of the host copy.
//! - `VICTORY_ROOT_SPLIT=1`: counters only, `ROOT SPLIT per frame`: the root view slots found,
//!   made and not shared, the live shared slots, and the time of the parts of a root SRV bind.
//! - `VICTORY_INDIRECT_SPLIT=1`: counters only, `INDIRECT SPLIT per frame`: the time of
//!   `execute_indirect` in its front (shadow lookups, signature), the clamp (batch, window or a
//!   pass of its own), the bind (`prepare`) and the `ExecuteIndirect` call, and how many calls
//!   were served by a batch, by a window, or by a clamp pass of their own.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const TARGET: &str = "victory_gpu::loop2";

/// `VICTORY_ROOT_SHARE=1`.
pub(crate) fn share_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_ROOT_SHARE"))
}

/// `VICTORY_ROOT_SPLIT=1`.
pub(crate) fn root_split_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_ROOT_SPLIT"))
}

/// `VICTORY_INDIRECT_SPLIT=1`.
pub(crate) fn indirect_split_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_INDIRECT_SPLIT"))
}

/// What a one-slot raw view shows: the host buffer (its address as a number, 0 with `len` 0 for a
/// view that reads zeros), the byte offset in it and its length, in the title heap whose host heap
/// has the slot.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Key {
    pub(crate) heap: usize,
    pub(crate) buffer: usize,
    pub(crate) offset: u64,
    pub(crate) len: u64,
}

impl Key {
    /// The view that reads zeros.
    pub(crate) fn null(heap: usize) -> Key {
        Key { heap, buffer: 0, offset: 0, len: 0 }
    }
}

/// The shared slots: key to (slot, lists holding it).
pub(crate) struct Share {
    slots: Mutex<BTreeMap<Key, (u32, u32)>>,
}

/// What [`Share::publish`] came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Published {
    /// The slot is the key's now (one reference).
    Mine,
    /// Another thread made one first: its slot, one reference taken; the caller gives its own back.
    Other(u32),
}

impl Share {
    pub(crate) const fn new() -> Share {
        Share { slots: Mutex::new(BTreeMap::new()) }
    }

    /// The slot made for `key`, with a reference taken, if there is one.
    pub(crate) fn acquire(&self, key: &Key) -> Option<u32> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let (slot, refs) = slots.get_mut(key)?;
        *refs += 1;
        Some(*slot)
    }

    /// `slot`, made and written, becomes the one of `key` (call only once it shows the key's view).
    pub(crate) fn publish(&self, key: Key, slot: u32) -> Published {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((other, refs)) = slots.get_mut(&key) {
            *refs += 1;
            return Published::Other(*other);
        }
        slots.insert(key, (slot, 1));
        Published::Mine
    }

    /// A list that held a reference to each of `keys` lets go; the slots no list holds any more
    /// are returned as (heap, slot), to be given back to their heaps.
    pub(crate) fn release(&self, keys: &[Key]) -> Vec<(usize, u32)> {
        let mut gone = Vec::new();
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            if let Some((slot, refs)) = slots.get_mut(key) {
                *refs -= 1;
                if *refs == 0 {
                    gone.push((key.heap, *slot));
                    slots.remove(key);
                }
            }
        }
        gone
    }

    /// The slots shared now.
    pub(crate) fn live(&self) -> usize {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// The slots all lists share.
pub(crate) static SHARED: Share = Share::new();

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum C {
    /// A root SRV slot found in the shared table.
    Hit,
    /// One made and published.
    Made,
    /// One made at the same moment by another thread: ours was given back.
    Raced,
    /// No slot could be had for it: the list made its own the old way.
    Refused,
    /// A shared slot given back (the last list let go).
    Freed,
    /// `execute_indirect` served by a batch of clamped records.
    Batched,
    /// ... by a window.
    Windowed,
    /// ... by a clamp pass of its own.
    Clamped,
}
const COUNTS: usize = 8;
const COUNT_NAMES: [&str; COUNTS] = [
    "shared root slots found",
    "made",
    "made twice at once",
    "refused (made privately)",
    "freed",
    "indirect calls from a batch",
    "from a window",
    "with a clamp pass of their own",
];
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
pub(crate) fn count(c: C) {
    if share_on() || root_split_on() || indirect_split_on() {
        COUNT[c as usize].fetch_add(1, Relaxed);
    }
}

/// The parts of a root SRV bind and of an indirect call that are timed.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Part {
    /// A root SRV table not in the list yet: shadow lookup, slot (found or made).
    RootMake,
    /// A root SRV: the host copy brought up to date.
    RootRefresh,
    /// A root SRV: the table set on the list.
    RootSet,
    /// A root descriptor (constant buffer view): the host address, the refresh.
    RootView,
    /// `execute_indirect` up to the clamp: pipeline, shadow lookups, signature.
    IndFront,
    /// The clamp: batch, window or a pass of its own.
    IndClamp,
    /// The bind of the call.
    IndPrepare,
    /// The `ExecuteIndirect` call itself.
    IndExec,
}
const PARTS: usize = 8;
const PART_NAMES: [&str; PARTS] = [
    "root srv slot (lookup, make)",
    "root srv refresh",
    "root srv table set",
    "root cbv/other view",
    "indirect front",
    "indirect clamp",
    "indirect bind",
    "ExecuteIndirect call",
];
static CALLS: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
static NANOS: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];

/// The start of a timed part, `None` with the counters off.
#[inline]
pub(crate) fn start(part: Part) -> Option<Instant> {
    let on = match part {
        Part::RootMake | Part::RootRefresh | Part::RootSet | Part::RootView => root_split_on(),
        _ => indirect_split_on(),
    };
    on.then(Instant::now)
}

/// The end of a timed part begun with [`start`].
#[inline]
pub(crate) fn stop(part: Part, started: Option<Instant>) {
    if let Some(started) = started {
        CALLS[part as usize].fetch_add(1, Relaxed);
        NANOS[part as usize].fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
    }
}

fn line(frames: f64, parts: std::ops::Range<usize>, counts: std::ops::Range<usize>, name: &str) {
    let calls: Vec<f64> = parts.clone().map(|i| CALLS[i].swap(0, Relaxed) as f64).collect();
    let nanos: Vec<f64> = parts.clone().map(|i| NANOS[i].swap(0, Relaxed) as f64).collect();
    let totals: Vec<f64> = counts.clone().map(|i| COUNT[i].swap(0, Relaxed) as f64).collect();
    if calls.iter().chain(&totals).all(|&n| n == 0.0) {
        return;
    }
    let mut text: Vec<String> = Vec::new();
    for (k, i) in parts.enumerate() {
        if calls[k] > 0.0 {
            text.push(format!("{} {:.0}x {:.1} ms ({:.2} us each)", PART_NAMES[i], calls[k] / frames, nanos[k] / 1e6 / frames, nanos[k] / 1e3 / calls[k]));
        }
    }
    for (k, i) in counts.enumerate() {
        if totals[k] > 0.0 {
            text.push(format!("{} {:.0}", COUNT_NAMES[i], totals[k] / frames));
        }
    }
    tracing::info!(target: TARGET, "{name} per frame: {}", text.join("; "));
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !share_on() && !root_split_on() && !indirect_split_on() {
        return;
    }
    let frames = frames.max(1e-9);
    if share_on() || root_split_on() {
        line(frames, 0..4, 0..5, &format!("ROOT SPLIT (VICTORY_ROOT_SHARE={}, {} slots shared now)", u8::from(share_on()), SHARED.live()));
    }
    if indirect_split_on() {
        line(frames, 4..8, 5..8, "INDIRECT SPLIT");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(buffer: usize, offset: u64) -> Key {
        Key { heap: 1, buffer, offset, len: 64 }
    }

    #[test]
    fn a_slot_is_found_by_what_it_shows_and_freed_with_the_last_list() {
        let share = Share::new();
        assert_eq!(share.acquire(&key(10, 0)), None);
        assert_eq!(share.publish(key(10, 0), 7), Published::Mine);
        assert_eq!(share.acquire(&key(10, 0)), Some(7));
        assert_eq!(share.acquire(&key(10, 16)), None);
        assert_eq!(share.acquire(&key(11, 0)), None);
        assert_eq!(share.live(), 1);
        // Two lists hold it (the maker and one that found it).
        assert!(share.release(&[key(10, 0)]).is_empty());
        assert_eq!(share.release(&[key(10, 0)]), vec![(1, 7)]);
        assert_eq!(share.live(), 0);
        assert_eq!(share.acquire(&key(10, 0)), None);
    }

    #[test]
    fn two_makers_end_with_one_slot() {
        let share = Share::new();
        assert_eq!(share.publish(key(3, 0), 5), Published::Mine);
        assert_eq!(share.publish(key(3, 0), 9), Published::Other(5));
        // Both lists hold slot 5; the loser's own slot 9 is theirs to give back.
        assert!(share.release(&[key(3, 0)]).is_empty());
        assert_eq!(share.release(&[key(3, 0)]), vec![(1, 5)]);
    }

    #[test]
    fn the_null_view_and_heaps_have_keys_of_their_own() {
        let share = Share::new();
        assert_eq!(share.publish(Key::null(1), 2), Published::Mine);
        assert_eq!(share.acquire(&Key::null(1)), Some(2));
        assert_eq!(share.acquire(&Key::null(2)), None);
        assert_eq!(share.release(&[Key::null(1), Key::null(1), Key::null(1)]), vec![(1, 2)]);
    }

    #[test]
    fn a_release_of_a_key_never_held_does_nothing() {
        let share = Share::new();
        assert!(share.release(&[key(1, 1)]).is_empty());
    }

    #[test]
    fn threads_that_share_a_key_give_it_back_once() {
        let share = std::sync::Arc::new(Share::new());
        let made = std::sync::Arc::new(AtomicU64::new(0));
        let freed = std::sync::Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let (share, made, freed) = (share.clone(), made.clone(), freed.clone());
                std::thread::spawn(move || {
                    for _ in 0..2000 {
                        let k = key(5, 0);
                        match share.acquire(&k) {
                            Some(_) => {}
                            None => {
                                if share.publish(k, 100 + t) == Published::Mine {
                                    made.fetch_add(1, Relaxed);
                                }
                            }
                        }
                        freed.fetch_add(share.release(&[k]).len() as u64, Relaxed);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // Every slot made was given back exactly once, and none is left.
        assert_eq!(made.load(Relaxed), freed.load(Relaxed));
        assert_eq!(share.live(), 0);
    }

    #[test]
    fn counters_are_off_without_the_switches() {
        if !share_on() && !root_split_on() && !indirect_split_on() {
            assert!(start(Part::RootMake).is_none());
            assert!(start(Part::IndExec).is_none());
            count(C::Hit);
            assert_eq!(COUNT[C::Hit as usize].load(Relaxed), 0);
        }
    }
}
