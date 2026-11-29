//! Switches and counters of loop 8g (`docs/notes-loop8g.md`): black ground, water and clothes.
//! Everything here is off unless its variable is set. Nothing was run in the game.
//!
//! - `VICTORY_GRAY_NULL=1`: a null shader view of a 2D texture or a 2D array (what a slot shows
//!   while its texture is not made, was streamed out, or the host refused its view) is made as
//!   the 1x1 mid-gray texture of `descriptor/host.rs` (`neutral`) instead of a null view, which
//!   reads zeros (black, alpha 0). Unordered views, buffers and the other dimensions are not
//!   touched. Risk: a decal or particle sheet that read alpha 0 (invisible) now reads alpha 0.5.
//! - `VICTORY_PLACEHOLDER_LOG=1`: counts, per frame, the null or stand-in texture descriptors the
//!   host makes and why (line labelled `PLACEHOLDER TEXTURES` on target `victory_gpu::loop2`).
//! - `VICTORY_WAKE_WAITING=<ms>` (1 = 2000): every that many ms the slots of the texture queue
//!   that waited for memory for several looks in a row (back-off up to 256 frames) are looked at
//!   again at the next pass, a bounded number a pass, so a lost wakeup costs `ms`, not minutes.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `VICTORY_GRAY_NULL=1`.
pub(crate) fn gray_null() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    // The F1 menu's TEXTURES level below 100% leaves textures without a copy on purpose: they
    // show the gray stand-in, not black (checked each time: the menu changes the level live).
    *ON.get_or_init(|| crate::switch::on("VICTORY_GRAY_NULL")) || crate::resource::texture_share() < 100
}

/// `VICTORY_PLACEHOLDER_LOG=1`.
pub(crate) fn log_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACEHOLDER_LOG"))
}

/// Milliseconds between wake-ups (`VICTORY_WAKE_WAITING`), `None`: off.
pub(crate) fn wake_ms() -> Option<u64> {
    static MS: OnceLock<Option<u64>> = OnceLock::new();
    *MS.get_or_init(|| ms_of(std::env::var("VICTORY_WAKE_WAITING").ok().as_deref()))
}

fn ms_of(value: Option<&str>) -> Option<u64> {
    match value?.trim().parse::<u64>().ok()? {
        0 => None,
        1 => Some(2000),
        ms => Some(ms.max(100)),
    }
}

/// Whether the title's view dimension (2 = 1D ... 4 = 2D, 5 = 2D array) is one the gray stand-in
/// can take the place of.
pub(crate) fn gray_dimension(dimension: u32) -> bool {
    matches!(dimension, 4 | 5)
}

/// Whether a queue entry that waits for memory is looked at again now: several looks in a row
/// found nothing (so it is on a long back-off), nothing of it was ever uploaded, and it is not
/// due already.
pub(crate) fn should_wake(looks: u8, mapped: u64, due: u64, frame: u64) -> bool {
    looks >= 3 && mapped == 0 && due > frame + 1
}

/// What the counters count.
#[derive(Clone, Copy)]
pub(crate) enum C {
    /// Null view of a 2D texture or array made (reads black unless gray).
    NullTex,
    /// ... of which made gray (`VICTORY_GRAY_NULL`).
    Gray,
    /// Null view of another texture dimension.
    NullOther,
    /// The neutral texture put in a slot (`VICTORY_SHOW_AFTER`).
    Neutral,
    /// A draw's table entry of a texture the host could not make (null for that draw).
    DrawNull,
    /// A slot written with a view whose texture has no host copy yet: null until made.
    Waits,
    /// A slot made null because its memory was streamed out.
    Gone,
    /// The host refused the view (format family, depth, flags).
    Refused,
    /// A shader view of a texture with no host copy and no buffer.
    NoHostCopy,
    /// A placed texture view with address 0.
    ZeroAddress,
    /// A placed texture view with an address no host texture covers.
    Unmirrored,
    /// Queue entries woken by `VICTORY_WAKE_WAITING`.
    Woken,
}

pub(crate) const NAMES: [&str; 12] = [
    "null 2D views made",
    "of them gray",
    "null views of other dimensions",
    "neutral stand-ins",
    "draw table entries null",
    "views waiting for a host copy",
    "slots streamed out",
    "views refused by the host",
    "no host copy",
    "placed views at address 0",
    "placed views not mirrored",
    "waiting slots woken",
];

static COUNT: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

pub(crate) fn count(c: C) {
    if log_on() {
        COUNT[c as usize].fetch_add(1, Relaxed);
    }
    crate::loop9i::cause(c as usize);
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !log_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let now: Vec<f64> = COUNT.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    if now.iter().all(|&n| n == 0.0) {
        return;
    }
    let text: Vec<String> = now
        .iter()
        .zip(NAMES)
        .filter(|(n, _)| **n > 0.0)
        .map(|(n, name)| format!("{name} {:.1}", n / frames))
        .collect();
    tracing::info!(
        target: "victory_gpu::loop2",
        "PLACEHOLDER TEXTURES per frame (VICTORY_PLACEHOLDER_LOG=1; descriptors made, not draws; null = reads black): {}",
        text.join("; ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_interval_parses() {
        assert_eq!(ms_of(None), None);
        assert_eq!(ms_of(Some("0")), None);
        assert_eq!(ms_of(Some("x")), None);
        assert_eq!(ms_of(Some("1")), Some(2000));
        assert_eq!(ms_of(Some("5")), Some(100));
        assert_eq!(ms_of(Some(" 750 ")), Some(750));
    }

    #[test]
    fn only_2d_dimensions_get_gray() {
        assert!(gray_dimension(4));
        assert!(gray_dimension(5));
        assert!(!gray_dimension(1));
        assert!(!gray_dimension(8));
    }

    #[test]
    fn wake_only_long_waits_with_nothing_uploaded() {
        assert!(should_wake(3, 0, 100, 10));
        assert!(!should_wake(2, 0, 100, 10));
        assert!(!should_wake(5, 4096, 100, 10));
        assert!(!should_wake(5, 0, 11, 10));
    }

    #[test]
    fn names_match_counters() {
        assert_eq!(NAMES.len(), COUNT.len());
        assert_eq!(C::Woken as usize, NAMES.len() - 1);
    }
}
