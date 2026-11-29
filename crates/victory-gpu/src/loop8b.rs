//! Switches and counters of loop 8b (`docs/notes-loop8b.md`): fewer calls made on the host list
//! by the translator (`crate::list::thin`). Everything here is off unless its variable is set;
//! [`log`] is read with the frame-rate line.
//!
//! - `VICTORY_CARRY_CACHES=1`: the memory `VICTORY_ROOT_DEDUP` and `VICTORY_STATE_DEDUP` keep of
//!   what was set last is kept from one stream of a recording to the next. A recording is handed
//!   over in streams of about 1000 words ([`crate::list::thin`]'s `CHUNK`), run in order by one
//!   thread at a time, and every stream began with an empty memory, so the first call of each
//!   place in each stream was made even when it set what the stream before had set. With this the
//!   translation of a recording is that of one long stream: the same skips the two switches make
//!   inside a stream, no new rule. Without either of them (or `VICTORY_HEAPS_DEDUP`) it does nothing.
//! - `VICTORY_HEAPS_DEDUP=1`: a call that binds the descriptor heaps to the very heaps the call
//!   before it of the recording bound (nothing reset the list between) is not made. The draw
//!   state's heaps are written by that call alone; the one thing a repeat did was to take back a
//!   heap that a bind had lent to a list without one (`State::bind`), which a bind lends again.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `VICTORY_CARRY_CACHES=1` (off by default).
pub(crate) fn carry() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_CARRY_CACHES"))
}

/// `VICTORY_HEAPS_DEDUP=1` (off by default).
pub(crate) fn heaps_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_HEAPS_DEDUP"))
}

/// Since the last line: streams translated with a memory carried in, streams translated with
/// the switch on, heap calls seen, heap calls left out.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// A stream was translated; `warm` if it began with the memory of the one before.
pub(crate) fn stream(warm: bool) {
    COUNT[0].fetch_add(u64::from(warm), Relaxed);
    COUNT[1].fetch_add(1, Relaxed);
}

/// Heap calls seen and left out by one stream.
pub(crate) fn heaps(seen: u64, left: u64) {
    if seen != 0 {
        COUNT[2].fetch_add(seen, Relaxed);
        COUNT[3].fetch_add(left, Relaxed);
    }
}

/// What the last call of binding the heaps bound in this recording.
#[derive(Default)]
pub(crate) struct HeapsMemo(Option<Vec<u64>>);

impl HeapsMemo {
    /// Whether `w` (a heaps call's words) repeats the last; notes it.
    pub(crate) fn repeats(&mut self, w: &[u64]) -> bool {
        match &mut self.0 {
            Some(old) if old.as_slice() == w => true,
            Some(old) => {
                old.clear();
                old.extend_from_slice(w);
                false
            }
            none => {
                *none = Some(w.to_vec());
                false
            }
        }
    }

    /// A reset or a close of the list: the heaps are unknown.
    pub(crate) fn forget(&mut self) {
        self.0 = None;
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    let frames = frames.max(1e-9);
    let [warm, streams, seen, left] = [0, 1, 2, 3].map(|i| COUNT[i].swap(0, Relaxed) as f64);
    if streams > 0.0 {
        tracing::info!(
            target: "victory_gpu::loop2",
            "streams translated per frame (VICTORY_CARRY_CACHES={}): {:.0}, {:.0} of them began with the memory of the one before",
            u8::from(carry()),
            streams / frames,
            warm / frames,
        );
    }
    if seen > 0.0 {
        tracing::info!(
            target: "victory_gpu::loop2",
            "descriptor heap calls per frame (VICTORY_HEAPS_DEDUP={}): {:.0} seen, {:.0} left out",
            u8::from(heaps_dedup()),
            seen / frames,
            left / frames,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heaps_call_repeats_only_the_last() {
        let mut m = HeapsMemo::default();
        assert!(!m.repeats(&[2, 10, 20]), "the first is made");
        assert!(m.repeats(&[2, 10, 20]));
        assert!(!m.repeats(&[1, 10]), "another set is made");
        assert!(!m.repeats(&[2, 10, 20]), "A, B, A is no repeat");
        assert!(m.repeats(&[2, 10, 20]));
        m.forget();
        assert!(!m.repeats(&[2, 10, 20]), "forgotten, made again");
        assert!(!m.repeats(&[]), "an empty call is a call of its own");
        assert!(m.repeats(&[]));
    }

    /// Streams cut at any place leave out exactly what the whole stream leaves out when the
    /// memory is carried, and fewer when it is not.
    #[test]
    fn carrying_the_memory_equals_one_long_stream() {
        let calls: Vec<Vec<u64>> = (0..400u64).map(|i| vec![1, 10 + (i / 4) % 2, 20]).collect();
        let left_out = |cuts: usize, carried: bool| {
            let mut m = HeapsMemo::default();
            let mut left = 0;
            for (i, c) in calls.iter().enumerate() {
                if i % cuts == 0 && !carried {
                    m.forget();
                }
                left += usize::from(m.repeats(c));
            }
            left
        };
        let whole = left_out(usize::MAX, true);
        for cuts in [3, 10, 50] {
            assert_eq!(left_out(cuts, true), whole);
            assert!(left_out(cuts, false) <= whole);
        }
        assert!(left_out(3, false) < whole);
    }
}
