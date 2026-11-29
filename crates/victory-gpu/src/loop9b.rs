//! Switches and counters of loop 9b (`docs/notes-loop9b.md`): what the translated draw path costs
//! per call once the descriptor slot lock (loop 9a) is out of the way. Everything here is off
//! unless its variable is set. Nothing was run in the game.
//!
//! What the log of the open world says (`draw path` line, `VICTORY_THIN_PROFILE`): `bind` is
//! 4,674 ms a frame, of which `tables` 3,539 ms, `root views` 1,079 ms and `early textures`
//! 22 ms: the rest is 33 ms. The 80 us "neither tables nor root views" of the loop 9a notes came
//! from dividing the nested phases by different call counts (a draw binds 1.65 stages). The
//! constant buffer copies, which the notes suspected, are 1.5 us each (33 ms a frame). So the
//! cost of a draw is made of the slot asks (tables: one per fresh table; root views: one per
//! distinct root view in a list), and the entries made in the tables.
//!
//! - `VICTORY_BIND_SPLIT=1`: counters only. Splits `tables` into the key (reading the table's
//!   records), the repeat path (a table the list made before), the ask for slots and the making
//!   of the entries; and `root views` into the slot asks. One line `BIND SPLIT` on
//!   `victory_gpu::loop2` per frame: calls, ms, and us per call.
//! - `VICTORY_SIG_CACHE=1`: `execute_indirect` takes the command signature of its kind and
//!   stride from a cache of the thread, not from a lock and a linear search shared by the four
//!   translating threads. A signature is made once and never changed (same object as before).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// `VICTORY_BIND_SPLIT=1`.
pub(crate) fn split_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_BIND_SPLIT"))
}

/// `VICTORY_SIG_CACHE=1`.
pub(crate) fn sig_cache_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SIG_CACHE"))
}

/// The parts of the draw path that are timed.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// A table's key: its records read and hashed.
    TableKey,
    /// A table the list made before: brought up to date, nothing made.
    TableRepeat,
    /// The ask for a table's slots (the lock of the heap, or the list's block).
    TableAsk,
    /// A fresh table's entries made.
    TableEntries,
    /// A root view table not made before in the list: the ask for its slot (also a root UAV table).
    RootAsk,
}

const NAMES: [&str; 5] = [
    "table keys",
    "tables made before in the list",
    "asks for table slots",
    "entries of fresh tables",
    "root view slot asks",
];

static CALLS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static NANOS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The start of a timed part, `None` with the counters off.
#[inline]
pub(crate) fn start() -> Option<Instant> {
    split_on().then(Instant::now)
}

/// The end of a timed part begun with [`start`].
#[inline]
pub(crate) fn stop(part: Part, started: Option<Instant>) {
    if let Some(started) = started {
        CALLS[part as usize].fetch_add(1, Relaxed);
        NANOS[part as usize].fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
    }
}

/// A cache of values by (kind, stride), searched linearly (there are a handful).
pub(crate) struct KeyCache<T> {
    made: Vec<((u32, u32), T)>,
}

impl<T: Clone> KeyCache<T> {
    pub(crate) const fn new() -> Self {
        KeyCache { made: Vec::new() }
    }

    pub(crate) fn get(&self, key: (u32, u32)) -> Option<T> {
        self.made.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    }

    pub(crate) fn put(&mut self, key: (u32, u32), value: T) {
        if self.get(key).is_none() {
            self.made.push((key, value));
        }
    }
}

static SIG_HITS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

thread_local! {
    static SIGNATURES: std::cell::RefCell<KeyCache<windows::Win32::Graphics::Direct3D12::ID3D12CommandSignature>> =
        const { std::cell::RefCell::new(KeyCache::new()) };
}

/// This thread's command signature for `key`, if it has one (`VICTORY_SIG_CACHE`).
pub(crate) fn signature(key: (u32, u32)) -> Option<windows::Win32::Graphics::Direct3D12::ID3D12CommandSignature> {
    if !sig_cache_on() {
        return None;
    }
    let found = SIGNATURES.try_with(|s| s.borrow().get(key)).ok().flatten();
    SIG_HITS[usize::from(found.is_none())].fetch_add(1, Relaxed);
    found
}

/// Remembers the signature the shared list made or found for `key`.
pub(crate) fn remember_signature(key: (u32, u32), signature: &windows::Win32::Graphics::Direct3D12::ID3D12CommandSignature) {
    if sig_cache_on() {
        let _ = SIGNATURES.try_with(|s| s.borrow_mut().put(key, signature.clone()));
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !split_on() && !sig_cache_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let calls: Vec<f64> = CALLS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let nanos: Vec<f64> = NANOS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let (hits, misses) = (SIG_HITS[0].swap(0, Relaxed) as f64, SIG_HITS[1].swap(0, Relaxed) as f64);
    if calls.iter().all(|&n| n == 0.0) && hits + misses == 0.0 {
        return;
    }
    let text: Vec<String> = (0..NAMES.len())
        .filter(|&i| calls[i] > 0.0)
        .map(|i| format!("{} {:.0}x {:.1} ms ({:.2} us each)", NAMES[i], calls[i] / frames, nanos[i] / 1e6 / frames, nanos[i] / 1e3 / calls[i]))
        .collect();
    tracing::info!(
        target: "victory_gpu::loop2",
        "BIND SPLIT per frame (VICTORY_BIND_SPLIT={}, VICTORY_SIG_CACHE={}; signature cache hits {:.0}, misses {:.0}): {}",
        u8::from(split_on()),
        u8::from(sig_cache_on()),
        hits / frames,
        misses / frames,
        text.join("; ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_returns_what_was_put_and_keeps_the_first() {
        let mut c: KeyCache<u32> = KeyCache::new();
        assert_eq!(c.get((0, 20)), None);
        c.put((0, 20), 7);
        c.put((1, 20), 8);
        c.put((0, 20), 9);
        assert_eq!(c.get((0, 20)), Some(7));
        assert_eq!(c.get((1, 20)), Some(8));
        assert_eq!(c.get((2, 20)), None);
    }

    #[test]
    fn timing_is_off_without_the_switch() {
        // (The switch is read once from the environment; the tests run without it.)
        if !split_on() {
            assert!(start().is_none());
            stop(Part::TableKey, None);
            assert_eq!(CALLS[0].load(Relaxed), 0);
        }
    }
}
