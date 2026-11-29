//! Switches and counters of loop 7g (`docs/notes-loop7g.md`): fewer resource barrier entries and
//! fewer waits around the indirect-argument clamp. Everything here is off unless its variable is
//! set; the counters are read by [`log`] with the frame-rate line.
//!
//! - `VICTORY_BARRIER_FUSE=1|2`: a call of the title's resource barriers (`list::barrier`) gives
//!   the host one `ResourceBarrier` with the entries it made of them. With 1, a wait for the
//!   writes of one resource that the same call also asks for on every resource, and waits on the
//!   same resource twice, are left out (nothing waits for less than before). With 2, several waits
//!   on different resources become one wait on every resource (it waits for at least what the
//!   several did).
//! - `VICTORY_CLAMP_LEAN=1`: a single clamp of indirect arguments (the batched one already does
//!   so) does not wait for every shader write after its dispatch: the move of the scratch buffer
//!   out of unordered access orders its writes, and its other write (the list's budget) is read
//!   only by the next clamp, which waits first, and by the copy that moves it out at the end of
//!   the list, which changes its state first.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `VICTORY_BARRIER_FUSE`: 0 (off), 1, 2.
pub(crate) fn barrier_fuse() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| mode_of(std::env::var("VICTORY_BARRIER_FUSE").ok().as_deref()))
}

fn mode_of(value: Option<&str>) -> u8 {
    value.and_then(|v| v.trim().parse::<u8>().ok()).map_or(0, |m| m.min(2))
}

/// `VICTORY_CLAMP_LEAN=1` (off by default).
pub(crate) fn clamp_lean() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_CLAMP_LEAN"))
}

/// Since the last line: barrier calls, entries before fusing, entries after, single clamps
/// recorded lean.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn fused(before: usize, after: usize) {
    COUNT[0].fetch_add(1, Relaxed);
    COUNT[1].fetch_add(before as u64, Relaxed);
    COUNT[2].fetch_add(after as u64, Relaxed);
}

pub(crate) fn lean_clamp() {
    COUNT[3].fetch_add(1, Relaxed);
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    let frames = frames.max(1e-9);
    let [calls, before, after, lean] = [0, 1, 2, 3].map(|i| COUNT[i].swap(0, Relaxed) as f64);
    if calls > 0.0 {
        tracing::info!(
            "title barrier calls per frame (VICTORY_BARRIER_FUSE={}): {:.0}, {:.0} entries made of them, {:.0} given to the host",
            barrier_fuse(),
            calls / frames,
            before / frames,
            after / frames,
        );
    }
    if lean > 0.0 {
        tracing::info!(
            "single indirect clamps recorded without their second wait per frame (VICTORY_CLAMP_LEAN=1): {:.0}",
            lean / frames
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_is_clamped() {
        assert_eq!(mode_of(None), 0);
        assert_eq!(mode_of(Some("1")), 1);
        assert_eq!(mode_of(Some(" 2 ")), 2);
        assert_eq!(mode_of(Some("7")), 2);
        assert_eq!(mode_of(Some("x")), 0);
    }
}
