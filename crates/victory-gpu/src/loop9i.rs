//! Switches and counters of loop 9i (`docs/notes-loop9i.md`): why the texture queue never
//! drains, and what the drop count means. Everything here is off unless its variable is set.
//! Nothing was run in the game.
//!
//! - `VICTORY_QUEUE_LOG=1`: counters only. One line a frame-rate line on target
//!   `victory_gpu::loop2`, label `TEXTURE QUEUE`: the real length of the queue (the F3 panel
//!   stops counting at 9999), how many are due, never looked at, waiting for memory,
//!   hopeless, held back for lack of room on the card, the age of the oldest; per frame the
//!   passes (and those that found no room), the slots taken, looked at, put back for memory,
//!   refused for room, and the passes cut off by their budget; and the null views made by
//!   cause (the loop 8g causes).
//! - `VICTORY_QUEUE_ROOM_SHRINK=<s>` (1 = 60): the card room kept for render targets that are
//!   not made yet (`resource::targets_room_kept`, 3,072 MB less what targets hold) shrinks to a
//!   quarter once the bytes the host's targets hold have stood still for that many seconds.
//!   The run behind this loop had 1.2 GB of targets alive and 1.9 GB still kept, while 9,700
//!   title textures (7.2 GB of title memory) had no host copy: the card "had no room" with
//!   5.7 GB of 6.95 GB in use. Risk: targets made later find less room.
//! - `VICTORY_QUEUE_WANTED=1`: slots a draw asked for while their texture had no host copy
//!   (`HostHeap::mirror`, the "views waiting for a host copy") go first within their kind when
//!   the pass picks which due slots to serve, for the next 8 frames.
//! - `VICTORY_QUEUE_HOPELESS=<n>` (1 = 6): entries that waited for memory `n` looks in a row and
//!   never uploaded anything are served after every other kind, so new slots are not behind
//!   them. Their back-off is not changed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// `VICTORY_QUEUE_LOG=1`.
pub(crate) fn log_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_QUEUE_LOG"))
}

/// `VICTORY_QUEUE_WANTED=1`.
pub(crate) fn wanted_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_QUEUE_WANTED"))
}

fn parse(value: Option<&str>, one: u64) -> Option<u64> {
    match value?.trim().parse::<u64>().ok()? {
        0 => None,
        1 => Some(one),
        n => Some(n),
    }
}

/// Looks in a row after which an entry is hopeless (`VICTORY_QUEUE_HOPELESS`), `None`: off.
fn hopeless_after() -> Option<u8> {
    static N: OnceLock<Option<u8>> = OnceLock::new();
    *N.get_or_init(|| parse(std::env::var("VICTORY_QUEUE_HOPELESS").ok().as_deref(), 6).map(|n| n.min(200) as u8))
}

/// Seconds the targets stand still before the kept room shrinks (`VICTORY_QUEUE_ROOM_SHRINK`).
fn shrink_secs() -> Option<u64> {
    static S: OnceLock<Option<u64>> = OnceLock::new();
    *S.get_or_init(|| parse(std::env::var("VICTORY_QUEUE_ROOM_SHRINK").ok().as_deref(), 60))
}

/// Whether a queue entry with `looks` looks in a row and `mapped` bytes uploaded in part is
/// hopeless (waited for memory, never uploaded) under `VICTORY_QUEUE_HOPELESS`.
pub(crate) fn hopeless(looks: u8, mapped: u64) -> bool {
    hopeless_in(hopeless_after(), looks, mapped)
}

fn hopeless_in(after: Option<u8>, looks: u8, mapped: u64) -> bool {
    after.is_some_and(|n| looks >= n && mapped == 0)
}

/// The frames a slot a draw asked for stays wanted.
const WANTED_FRAMES: u64 = 8;

static WANTED: Mutex<Option<HashMap<u32, u64>>> = Mutex::new(None);

/// A draw asked for slot `index` while its texture has no host copy.
pub(crate) fn want(index: u32) {
    if !wanted_on() {
        return;
    }
    let frame = crate::frame::current();
    let mut wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner());
    let map = wanted.get_or_insert_with(HashMap::new);
    if map.len() > 1 << 17 {
        map.retain(|_, &mut at| at + WANTED_FRAMES >= frame);
        if map.len() > 1 << 17 {
            map.clear();
        }
    }
    map.insert(index, frame);
}

/// The rank of slot `index` for the order of a pass: 0 wanted lately, else 1.
pub(crate) fn rank(index: u32) -> u8 {
    if !wanted_on() {
        return 1;
    }
    let frame = crate::frame::current();
    let wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner());
    let lately = wanted.as_ref().and_then(|m| m.get(&index)).is_some_and(|&at| at + WANTED_FRAMES >= frame);
    u8::from(!lately)
}

/// The room kept for render targets, `kept`, given the bytes `alive` the host's targets hold
/// (`VICTORY_QUEUE_ROOM_SHRINK`; off: `kept`).
pub(crate) fn shrink(kept: u64, alive: u64) -> u64 {
    let Some(secs) = shrink_secs() else { return kept };
    static LAST: AtomicU64 = AtomicU64::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    let last = LAST.load(Relaxed);
    if last.abs_diff(alive) > STILL {
        LAST.store(alive, Relaxed);
        SINCE.store(now, Relaxed);
    }
    shrunk(kept, now.saturating_sub(SINCE.load(Relaxed)), secs * 1000)
}

/// The bytes the targets may change by and still stand still: 64 MiB.
const STILL: u64 = 64 << 20;

/// `kept` once the targets stood still for `still_ms` of the `needed_ms`: a quarter of it.
fn shrunk(kept: u64, still_ms: u64, needed_ms: u64) -> u64 {
    if still_ms >= needed_ms { kept / 4 } else { kept }
}

/// What the pass counts.
#[derive(Clone, Copy)]
pub(crate) enum P {
    /// A run of the pass over the queue.
    Passes,
    /// ... on a card with no room for new host copies.
    NoRoomPass,
    /// Slots taken as due by the passes.
    Taken,
    /// Slots the pass looked at (the others were left for later: its budget ran out).
    Looked,
    /// Passes ended by the bytes or the time they were given.
    Cut,
    /// Put back: the memory of the texture is not mapped.
    Away,
    /// Put back: partly mapped, and no more than at the last upload.
    NoMore,
    /// Refused for lack of room on the card (held back).
    Refused,
}

const PASS_NAMES: [&str; 8] = [
    "passes",
    "of them on a card without room",
    "slots taken as due",
    "looked at",
    "passes cut by their budget",
    "put back, memory not mapped",
    "put back, no more mapped",
    "refused, no room on the card",
];

static PASS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static CAUSE: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

pub(crate) fn count(p: P) {
    if log_on() {
        PASS[p as usize].fetch_add(1, Relaxed);
    }
}

/// A null view made, by the cause number of `loop8g::C`.
pub(crate) fn cause(c: usize) {
    if log_on()
        && let Some(n) = CAUSE.get(c)
    {
        n.fetch_add(1, Relaxed);
    }
}

/// The last look at the queue: length, due, waiting for memory, in part, oldest age, hopeless,
/// held back for room, due and never looked at.
static GAUGES: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Once a frame (the first pass of it): the queue's gauges. `census` is
/// `TextureQueue::census`; `taken` the slots this pass was handed; `room` whether the card has
/// room.
pub(crate) fn pass(host: &crate::descriptor::host::HostHeap, frame: u64, census: [u64; 5], taken: usize, _room: bool) {
    if !log_on() {
        return;
    }
    PASS[P::Passes as usize].fetch_add(1, Relaxed);
    PASS[P::Taken as usize].fetch_add(taken as u64, Relaxed);
    static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
    if FRAME.swap(frame, Relaxed) == frame {
        return;
    }
    let extra = host.texture_queue_extra(frame, hopeless_after().unwrap_or(6));
    let all = [census[0], census[1], census[2], census[3], census[4], extra[0], extra[1], extra[2]];
    for (gauge, now) in GAUGES.iter().zip(all) {
        gauge.store(now, Relaxed);
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !log_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let g: Vec<u64> = GAUGES.iter().map(|g| g.load(Relaxed)).collect();
    let pass: Vec<f64> = PASS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let cause: Vec<f64> = CAUSE.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    if g.iter().all(|&n| n == 0) && pass.iter().all(|&n| n == 0.0) {
        return;
    }
    let per_frame: Vec<String> = pass
        .iter()
        .zip(PASS_NAMES)
        .filter(|(n, _)| **n > 0.0)
        .map(|(n, name)| format!("{name} {:.1}", n / frames))
        .collect();
    let nulls: Vec<String> = cause
        .iter()
        .zip(crate::loop8g::NAMES)
        .filter(|(n, _)| **n > 0.0)
        .map(|(n, name)| format!("{name} {:.1}", n / frames))
        .collect();
    tracing::info!(
        target: "victory_gpu::loop2",
        "TEXTURE QUEUE (VICTORY_QUEUE_LOG=1; true length, the F3 panel stops at 9999): {} slots, {} due ({} of them never looked at), \
         {} waiting for memory, {} uploaded in part, {} hopeless, {} held back for room, oldest due written {} frames ago; \
         per frame: {}; null views made per frame: {}",
        g[0],
        g[1],
        g[7],
        g[2],
        g[3],
        g[5],
        g[6],
        g[4],
        per_frame.join("; "),
        nulls.join("; ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_values_parse() {
        assert_eq!(parse(None, 6), None);
        assert_eq!(parse(Some("0"), 6), None);
        assert_eq!(parse(Some("x"), 6), None);
        assert_eq!(parse(Some("1"), 6), Some(6));
        assert_eq!(parse(Some("12"), 6), Some(12));
    }

    #[test]
    fn hopeless_needs_many_looks_and_nothing_uploaded() {
        assert!(!hopeless_in(None, 200, 0));
        assert!(!hopeless_in(Some(6), 5, 0));
        assert!(hopeless_in(Some(6), 6, 0));
        assert!(!hopeless_in(Some(6), 9, 4096));
    }

    #[test]
    fn the_kept_room_shrinks_only_after_the_targets_stood_still() {
        let kept = 1888u64 << 20;
        assert_eq!(shrunk(kept, 59_000, 60_000), kept);
        assert_eq!(shrunk(kept, 60_000, 60_000), kept / 4);
        assert_eq!(shrunk(0, 90_000, 60_000), 0);
    }

    #[test]
    fn without_the_switches_nothing_is_changed() {
        // (The switches are unset in the test run.)
        assert_eq!(shrink(123, 456), 123);
        assert_eq!(rank(7), 1);
        assert!(!hopeless(200, 0));
        want(7);
        assert_eq!(rank(7), 1);
    }
}
