//! Switches and counters of loop 9j (`docs/notes-loop9j.md`): moving work off the translator
//! threads. Everything here is off unless its variable is set. Nothing was run in the game.
//!
//! The honest result of the loop is in the notes: a GPU cannot write descriptors, so "build the
//! tables on the GPU" does not exist in D3D12; the real way is bindless (a persistent heap and
//! per-draw index data), a shader-translation redesign. What fits in a switch:
//!
//! - `VICTORY_COPY_SPAN=1` (implies `VICTORY_COPY_BATCH`): the batched descriptor copies of loop
//!   9d are not sent at the end of each `State::tables` call (one `CopyDescriptors` call per
//!   draw stage, 15,000-20,000 a frame) but held for the whole stream a translator thread is
//!   translating (`Recording::run` in `list/thin.rs`: one recording, one thread, one stream at a
//!   time) and sent in one call when the stream is done, or at 256 copies. The same copies, the
//!   same slots; only the number of driver calls changes. Why the late send is safe: (1) the
//!   destinations are dynamic slots cut for this list; only the card reads them, and it runs
//!   the list after the whole recording is translated (`done` is set after the send); (2) the
//!   sources are this thread's per-recording view slots, written once per distinct record words
//!   and never rewritten while the recording stays the same (`make_listed` clears them only when
//!   the recording changes, which cannot happen inside one stream); (3) a stream that is
//!   abandoned, or a thread that panicked in the middle, DROPS what it holds (its slots may be
//!   given back to another list) instead of sending it; (4) the first thing a stream does is to
//!   drop anything an earlier stream of this thread left.
//! - `VICTORY_BINDLESS_PROBE=1`: counters only, line `BINDLESS PROBE per frame`: for each fresh
//!   table, its entries (views the title recorded, other words), and how many of those views a
//!   persistent heap would have had to write: a view (record words = title view number and
//!   generation) is "new" the first time it is ever seen, "kept" if an earlier frame had it
//!   (a persistent slot would still show it), "again" if seen earlier this same frame. The line
//!   is the number the bindless redesign is worth: descriptor writes per frame now (entries)
//!   against new views per frame. The probe reads each entry and takes one short shard lock, so
//!   it moves the frame time itself.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// `VICTORY_COPY_SPAN=1`.
pub(crate) fn span_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_COPY_SPAN"))
}

/// `VICTORY_BINDLESS_PROBE=1`.
pub(crate) fn probe_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_BINDLESS_PROBE"))
}

#[derive(Clone, Copy)]
#[repr(usize)]
enum C {
    /// Streams translated with the span on.
    Streams,
    /// Streams that held copies and sent them at the end.
    Sent,
    /// Streams that dropped what they held (abandoned, or left over).
    Dropped,
    /// Tables whose own send was left to the end of the stream.
    Deferred,
    /// Probe: tables made, with a constant buffer entry, entries, entries that are not views.
    Tables,
    TablesCbv,
    Entries,
    EntriesOther,
    /// Probe: view entries never seen / seen in an earlier frame / seen already this frame.
    ViewNew,
    ViewKept,
    ViewAgain,
}
const COUNTS: usize = 11;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(c: C, n: u64) {
    COUNT[c as usize].fetch_add(n, Relaxed);
}

thread_local! {
    static IN_SPAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread is inside a stream with the span on.
#[inline]
pub(crate) fn in_span() -> bool {
    span_on() && IN_SPAN.try_with(std::cell::Cell::get).unwrap_or(false)
}

/// A translator thread starts a stream: whatever an earlier stream of the thread left is dropped
/// (never sent: its slots may belong to another list now).
pub(crate) fn span_begin() {
    if !span_on() {
        return;
    }
    if crate::loop9d::drop_copies() {
        add(C::Dropped, 1);
    }
    let _ = IN_SPAN.try_with(|s| s.set(true));
    add(C::Streams, 1);
}

/// The stream is translated: what was held is sent in one call, or dropped if the recording was
/// abandoned.
pub(crate) fn span_end(abandoned: bool) {
    if !span_on() {
        return;
    }
    let _ = IN_SPAN.try_with(|s| s.set(false));
    if abandoned {
        if crate::loop9d::drop_copies() {
            add(C::Dropped, 1);
        }
    } else if crate::loop9d::has_copies() {
        crate::descriptor::host::flush_listed_copies();
        add(C::Sent, 1);
    }
}

/// The end of `State::tables`: send what the table held now, or leave it to the end of the stream.
pub(crate) fn table_end() {
    if in_span() {
        add(C::Deferred, 1);
    } else {
        crate::descriptor::host::flush_listed_copies();
    }
}

const SHARDS: usize = 16;
const SHARD_CAP: usize = 1 << 17;

/// What a view was last seen as: record words to the frame of the last sight.
pub(crate) struct Seen {
    shards: [Mutex<HashMap<u64, u64>>; SHARDS],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sight {
    New,
    Kept,
    Again,
}

impl Seen {
    pub(crate) fn new() -> Seen {
        Seen { shards: std::array::from_fn(|_| Mutex::new(HashMap::new())) }
    }

    /// The view `(index, generation)` is made a descriptor of in `frame`.
    pub(crate) fn see(&self, index: u32, generation: u32, frame: u64) -> Sight {
        let key = (u64::from(index) << 32) | u64::from(generation);
        let mut shard = self.shards[(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 60) as usize % SHARDS]
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if shard.len() >= SHARD_CAP {
            shard.clear();
        }
        match shard.insert(key, frame) {
            None => Sight::New,
            Some(f) if f == frame => Sight::Again,
            Some(_) => Sight::Kept,
        }
    }
}

static SEEN: OnceLock<Seen> = OnceLock::new();
static FRAME: AtomicU64 = AtomicU64::new(0);

/// A frame was presented (`queue.rs`).
#[inline]
pub(crate) fn next_frame() {
    if probe_on() {
        FRAME.fetch_add(1, Relaxed);
    }
}

/// A fresh table of `n` entries was made; `has_cbv`: the plan names a constant buffer in it.
pub(crate) fn table(n: u32, has_cbv: bool) {
    if !probe_on() {
        return;
    }
    add(C::Tables, 1);
    add(C::TablesCbv, u64::from(has_cbv));
    add(C::Entries, u64::from(n));
}

/// One entry of such a table: `words` if it holds a view record, `None` if not.
pub(crate) fn entry(words: Option<[u32; 3]>) {
    if !probe_on() {
        return;
    }
    let Some([_, index, generation]) = words else {
        add(C::EntriesOther, 1);
        return;
    };
    match SEEN.get_or_init(Seen::new).see(index, generation, FRAME.load(Relaxed)) {
        Sight::New => add(C::ViewNew, 1),
        Sight::Kept => add(C::ViewKept, 1),
        Sight::Again => add(C::ViewAgain, 1),
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !span_on() && !probe_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let c: Vec<f64> = COUNT.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    if c.iter().all(|&n| n == 0.0) {
        return;
    }
    if span_on() {
        tracing::info!(
            target: "victory_gpu::loop2",
            "COPY SPAN per frame (VICTORY_COPY_SPAN=1): {:.0} streams, {:.0} sent at their end in one call, {:.0} dropped (abandoned or left over), {:.0} tables whose own send was left to the end of the stream (copy calls saved; TABLE BATCH shows the calls made)",
            c[C::Streams as usize] / frames,
            c[C::Sent as usize] / frames,
            c[C::Dropped as usize] / frames,
            c[C::Deferred as usize] / frames,
        );
    }
    if probe_on() {
        let views = c[C::ViewNew as usize] + c[C::ViewKept as usize] + c[C::ViewAgain as usize];
        tracing::info!(
            target: "victory_gpu::loop2",
            "BINDLESS PROBE per frame (VICTORY_BINDLESS_PROBE=1): {:.0} fresh tables ({:.0} with a constant buffer), {:.0} entries: {:.0} view entries, {:.0} other words; views a persistent heap would have to write: {:.0} never seen before = {:.1} % of view entries; kept from earlier frames {:.0}, again within the frame {:.0}; distinct views per frame {:.0}",
            c[C::Tables as usize] / frames,
            c[C::TablesCbv as usize] / frames,
            c[C::Entries as usize] / frames,
            views / frames,
            c[C::EntriesOther as usize] / frames,
            c[C::ViewNew as usize] / frames,
            100.0 * c[C::ViewNew as usize] / views.max(1.0),
            c[C::ViewKept as usize] / frames,
            c[C::ViewAgain as usize] / frames,
            (c[C::ViewNew as usize] + c[C::ViewKept as usize]) / frames,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_view_is_new_then_again_then_kept() {
        let s = Seen::new();
        assert_eq!(s.see(7, 1, 10), Sight::New);
        assert_eq!(s.see(7, 1, 10), Sight::Again);
        assert_eq!(s.see(7, 1, 11), Sight::Kept);
        assert_eq!(s.see(7, 1, 11), Sight::Again);
        // Another generation of the same view number is another view.
        assert_eq!(s.see(7, 2, 11), Sight::New);
    }

    #[test]
    fn threads_racing_on_the_same_views_have_one_new_each() {
        let s = Arc::new(Seen::new());
        let news = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (s, news) = (s.clone(), news.clone());
                std::thread::spawn(move || {
                    for k in 0..4000u32 {
                        if s.see(k, 1, 3) == Sight::New {
                            news.fetch_add(1, Relaxed);
                        }
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(news.load(Relaxed), 4000);
    }

    #[test]
    fn without_the_switches_nothing_is_counted_or_held() {
        if !span_on() {
            assert!(!in_span());
            span_begin();
            assert!(!in_span());
            span_end(false);
        }
        if !probe_on() {
            table(5, true);
            entry(Some([1, 2, 3]));
            assert_eq!(COUNT[C::Tables as usize].load(Relaxed), 0);
            assert_eq!(COUNT[C::ViewNew as usize].load(Relaxed), 0);
        }
    }
}
