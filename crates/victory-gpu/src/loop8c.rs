//! Switches, rules and counters of loop 8c (`docs/notes-loop8c.md`): less CPU for the memory
//! guards, the texture refresh and the texture read-backs. Everything is off unless its variable
//! is set; [`log`] is called with the frame-rate line (`crate::loop2::log`).
//!
//! - `VICTORY_GUARD_BACKOFF=<ms>` (1 = 200): a block the title keeps writing rests longer each
//!   time it is opened again soon after its rest ([`next_hot`]), up to that many ms, instead of
//!   one fixed rest (`VICTORY_GUARD_HOT`). A resting block counts as written at every asking, so
//!   no write is missed; it costs copies, and saves faults and protection changes.
//! - `VICTORY_TEXREF_BUDGET_MS=<ms>`: once the texture refreshes of a frame have used this much
//!   thread time, the hash checks of guarded textures the guard saw no write to ("hot" and "turn"
//!   checks) wait for the next frame; each texture waits at most [`MAX_DEFERS`] times in a row.
//! - `VICTORY_PARTIAL_RECHECK=<frames>`: how long a partly mapped texture waits for its next
//!   read (30 as before).
//! - `VICTORY_TEXBACK_MIN_MS=<ms>`: a texture read-back (`texback::land`) of an allocation that
//!   landed less than this long ago is not written to title memory again.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const TARGET: &str = "victory_gpu::loop2";

/// A guarded texture's hash check is put off at most this many times in a row.
pub(crate) const MAX_DEFERS: u8 = 4;

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|&n| n > 0)
}

/// `VICTORY_GUARD_BACKOFF`: the longest rest of a block, if on (`1` means 200 ms).
pub(crate) fn guard_backoff() -> Option<Duration> {
    static CAP: OnceLock<Option<Duration>> = OnceLock::new();
    *CAP.get_or_init(|| number("VICTORY_GUARD_BACKOFF").map(|ms| Duration::from_millis(if ms == 1 { 200 } else { ms.min(10_000) })))
}

/// How long a block a write fault opens rests ([`crate::watch`]'s `opened`). `base` is
/// `VICTORY_GUARD_HOT`, `cap` is [`guard_backoff`], `prior` is, for a block opened before, the time
/// since then and the rest it had, `rest` the first short rest.
///
/// With no `cap` this is the fixed rule of `VICTORY_GUARD_HOT`: `base` if the block is opened
/// again within its rest plus `base`, else none. With a `cap` the rest doubles at each such
/// reopening (from `base`, 10 ms if none) up to `cap`.
pub(crate) fn next_hot(base: Option<Duration>, cap: Option<Duration>, prior: Option<(Duration, Duration)>, rest: Duration) -> Duration {
    let Some(floor) = base.or(cap.map(|_| Duration::from_millis(10))) else {
        return Duration::ZERO;
    };
    let Some((since, rested)) = prior else { return Duration::ZERO };
    if since >= rested.max(rest) + floor {
        return Duration::ZERO;
    }
    match cap {
        None => floor,
        Some(cap) => {
            let grown = if rested.is_zero() { floor } else { rested * 2 };
            let grown = grown.min(cap.max(floor));
            if grown > floor {
                GUARD[0].fetch_add(1, Relaxed);
            }
            grown
        }
    }
}

/// `VICTORY_TEXREF_BUDGET_MS`.
fn texref_budget_us() -> Option<u64> {
    static US: OnceLock<Option<u64>> = OnceLock::new();
    *US.get_or_init(|| number("VICTORY_TEXREF_BUDGET_MS").map(|ms| ms.min(10_000) * 1000))
}

/// What the texture refreshes of one frame have used, in microseconds of thread time.
struct Spend {
    frame: AtomicU64,
    us: AtomicU64,
}

static SPEND: Spend = Spend { frame: AtomicU64::new(0), us: AtomicU64::new(0) };

impl Spend {
    fn add(&self, frame: u64, us: u64) {
        if self.frame.swap(frame, Relaxed) != frame {
            self.us.store(0, Relaxed);
        }
        self.us.fetch_add(us, Relaxed);
    }

    fn over(&self, frame: u64, budget: u64) -> bool {
        self.frame.load(Relaxed) == frame && self.us.load(Relaxed) >= budget
    }
}

/// A texture refresh of `us` microseconds ended in `frame`.
pub(crate) fn texref_spent(frame: u64, us: u64) {
    if texref_budget_us().is_some() {
        SPEND.add(frame, us);
    }
}

/// Whether the hash check of a guarded texture the guard saw no write to waits for the next
/// frame: the budget is used up, and this texture has been put off fewer than [`MAX_DEFERS`]
/// times (`deferred`, which it keeps).
pub(crate) fn texref_defer(frame: u64, deferred: &mut u8) -> bool {
    let Some(budget) = texref_budget_us() else { return false };
    if *deferred < MAX_DEFERS && SPEND.over(frame, budget) {
        *deferred += 1;
        TEX[0].fetch_add(1, Relaxed);
        true
    } else {
        *deferred = 0;
        false
    }
}

/// `VICTORY_PARTIAL_RECHECK` (frames; 30 as before).
pub(crate) fn partial_recheck() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| number("VICTORY_PARTIAL_RECHECK").map_or(30, |n| n.min(100_000)))
}

/// `VICTORY_TEXBACK_MIN_MS`.
fn back_min() -> Option<Duration> {
    static MIN: OnceLock<Option<Duration>> = OnceLock::new();
    *MIN.get_or_init(|| number("VICTORY_TEXBACK_MIN_MS").map(|ms| Duration::from_millis(ms.min(60_000))))
}

/// Whether the landing of a read-back that last landed `last` ago is skipped.
fn back_skips(last: Option<Duration>, min: Duration) -> bool {
    last.is_some_and(|ago| ago < min)
}

/// Whether a read-back of the allocation at `at` is written now (and if it is, notes it).
pub(crate) fn back_due(at: usize) -> bool {
    let Some(min) = back_min() else { return true };
    static LAST: Mutex<Option<HashMap<usize, std::time::Instant>>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let mut map = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(HashMap::new);
    if map.len() > 4096 {
        map.retain(|_, then| now.duration_since(*then) < min);
    }
    let ago = map.get(&at).map(|then| now.duration_since(*then));
    if back_skips(ago, min) {
        BACK[1].fetch_add(1, Relaxed);
        return false;
    }
    map.insert(at, now);
    BACK[0].fetch_add(1, Relaxed);
    true
}

/// Rests grown past their start.
static GUARD: [AtomicU64; 1] = [const { AtomicU64::new(0) }; 1];
/// Hash checks put off.
static TEX: [AtomicU64; 1] = [const { AtomicU64::new(0) }; 1];
/// Read-backs landed, read-backs skipped.
static BACK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    let frames = frames.max(1e-9);
    let grown = GUARD[0].swap(0, Relaxed) as f64;
    let deferred = TEX[0].swap(0, Relaxed) as f64;
    let [landed, skipped] = [0, 1].map(|i| BACK[i].swap(0, Relaxed) as f64);
    if let Some(cap) = guard_backoff() {
        tracing::info!(target: TARGET, "guard rests grown by back-off per frame (VICTORY_GUARD_BACKOFF={} ms): {:.0}", cap.as_millis(), grown / frames);
    }
    if let Some(us) = texref_budget_us() {
        tracing::info!(target: TARGET, "texture hash checks put off per frame (VICTORY_TEXREF_BUDGET_MS={}): {:.1}", us / 1000, deferred / frames);
    }
    if let Some(min) = back_min() {
        tracing::info!(
            target: TARGET,
            "texture read-backs per frame (VICTORY_TEXBACK_MIN_MS={}): {:.1} landed, {:.1} skipped",
            min.as_millis(),
            landed / frames,
            skipped / frames
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn without_a_cap_the_rule_is_the_fixed_hot_rest() {
        let hot = Some(MS(300));
        assert_eq!(next_hot(None, None, Some((MS(1), MS(0))), MS(3)), Duration::ZERO);
        assert_eq!(next_hot(hot, None, None, MS(3)), Duration::ZERO);
        assert_eq!(next_hot(hot, None, Some((MS(1), MS(0))), MS(3)), MS(300));
        assert_eq!(next_hot(hot, None, Some((MS(500), MS(300))), MS(3)), MS(300));
        assert_eq!(next_hot(hot, None, Some((MS(700), MS(300))), MS(3)), Duration::ZERO);
    }

    #[test]
    fn the_rest_doubles_up_to_the_cap() {
        let cap = Some(MS(80));
        let mut rested = Duration::ZERO;
        let mut seen = vec![];
        for _ in 0..6 {
            rested = next_hot(None, cap, Some((MS(1), rested)), MS(3));
            seen.push(rested.as_millis());
        }
        assert_eq!(seen, [10, 20, 40, 80, 80, 80]);
        // Left alone for long, it starts again; a first opening rests nothing.
        assert_eq!(next_hot(None, cap, Some((MS(900), MS(80))), MS(3)), Duration::ZERO);
        assert_eq!(next_hot(None, cap, None, MS(3)), Duration::ZERO);
    }

    #[test]
    fn a_cap_below_the_base_keeps_the_base() {
        assert_eq!(next_hot(Some(MS(50)), Some(MS(20)), Some((MS(1), MS(50))), MS(3)), MS(50));
    }

    #[test]
    fn budget_counts_by_frame() {
        let s = Spend { frame: AtomicU64::new(0), us: AtomicU64::new(0) };
        s.add(5, 600);
        assert!(!s.over(5, 1000));
        s.add(5, 500);
        assert!(s.over(5, 1000));
        assert!(!s.over(6, 1000), "another frame starts at nothing");
        s.add(6, 10);
        assert!(!s.over(6, 1000));
    }

    #[test]
    fn read_backs_skip_only_inside_the_interval() {
        assert!(!back_skips(None, MS(30)));
        assert!(back_skips(Some(MS(10)), MS(30)));
        assert!(!back_skips(Some(MS(30)), MS(30)));
    }

    #[test]
    fn everything_is_off_without_the_variables() {
        assert_eq!(guard_backoff(), None);
        assert!(back_due(0x1000) && back_due(0x1000));
        let mut deferred = 3;
        assert!(!texref_defer(1, &mut deferred));
        assert_eq!(partial_recheck(), 30);
    }
}
