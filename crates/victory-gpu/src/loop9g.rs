//! Switches and counters of loop 9g (`docs/notes-loop9g.md`): how far the title may run ahead of
//! our translators and of the screen, so input lag stays low even at a low frame rate. Everything
//! here is off unless its variable is set. Nothing was run in the game.
//!
//! - `VICTORY_LEAD_LISTS=<n>`: a submit call of the title (with `VICTORY_THIN=1`, the lists are
//!   written down and translated by threads of ours) does not return while more than `n` lists it
//!   submitted are still untranslated. The title then stops piling up work that the translators
//!   cannot reach, and the CPU time it would have spent goes to them.
//! - `VICTORY_LEAD_FRAMES=<n>`: a present call of the title does not return while more than `n`
//!   frames it presented have not been shown by the host yet (the host's `Present`). 1 is as tight
//!   as it gets (the frame just presented is the only one in the air). The line's own bound
//!   (`VICTORY_SUBMIT_FRAMES`, default 1) is looser in one way (it counts presents in the line, not
//!   those sent to the card) and this one can be used beside it.
//! - `VICTORY_LEAD_WAIT_MS=<ms>`: the longest one call waits for either bound (default 500); a wait
//!   that runs out is counted (`timeouts`) and the call goes on, so a bound can never hang the title.
//! - `VICTORY_SWAP_LATENCY=<1..8>`: the swap chain is made with a waitable object and
//!   `SetMaximumFrameLatency(n)`; the host waits on it before it takes a back buffer, so the card
//!   and the compositor never hold more than `n` frames of ours.
//! - `VICTORY_SWAP_TEARING=1`: if the system allows tearing (`DXGI_FEATURE_PRESENT_ALLOW_TEARING`),
//!   the swap chain has the flag and the host presents with `DXGI_PRESENT_ALLOW_TEARING` at sync
//!   interval 0: a frame goes to the screen at once instead of waiting for the next refresh (a
//!   tear line is possible; windowed this needs the flip model, which the chain already uses).
//! - `VICTORY_LEAD_LOG=1`: counters only (also on when any switch above is set).
//!
//! The counters are the line `LEAD per frame` on `victory_gpu::loop2`: the lead in frames and in
//! untranslated lists, the time the title waited because of each bound, and the time from the
//! title's present call to the host's `Present` call (what a frame waits in our queues; it does
//! not include the screen: the refresh and the compositor come after it and are not measured).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const TARGET: &str = "victory_gpu::loop2";

/// A bound's number: `None` for unset, empty, 0 or not a number.
pub(crate) fn parse_limit(value: Option<&str>) -> Option<u32> {
    match value?.trim().parse::<u32>().ok()? {
        0 => None,
        n => Some(n),
    }
}

fn env_limit(name: &str) -> Option<u32> {
    parse_limit(std::env::var(name).ok().as_deref())
}

/// `VICTORY_LEAD_LISTS`.
pub(crate) fn lists_limit() -> Option<u32> {
    static V: OnceLock<Option<u32>> = OnceLock::new();
    *V.get_or_init(|| env_limit("VICTORY_LEAD_LISTS"))
}

/// `VICTORY_LEAD_FRAMES`.
pub(crate) fn frames_limit() -> Option<u32> {
    static V: OnceLock<Option<u32>> = OnceLock::new();
    *V.get_or_init(|| env_limit("VICTORY_LEAD_FRAMES"))
}

/// `VICTORY_SWAP_LATENCY`, clamped to 1..=8.
pub(crate) fn swap_latency() -> Option<u32> {
    static V: OnceLock<Option<u32>> = OnceLock::new();
    *V.get_or_init(|| env_limit("VICTORY_SWAP_LATENCY").map(|n| n.clamp(1, 8)))
}

/// `VICTORY_SWAP_TEARING=1`.
pub(crate) fn tearing_wanted() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| crate::switch::on("VICTORY_SWAP_TEARING"))
}

/// How long one call waits for a bound at most.
pub(crate) fn wait_most() -> Duration {
    static V: OnceLock<u64> = OnceLock::new();
    Duration::from_millis(*V.get_or_init(|| env_limit("VICTORY_LEAD_WAIT_MS").map_or(500, u64::from)))
}

/// Whether the counters are kept.
pub(crate) fn log_on() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| {
        crate::switch::on("VICTORY_LEAD_LOG")
            || lists_limit().is_some()
            || frames_limit().is_some()
            || swap_latency().is_some()
            || tearing_wanted()
    })
}

/// The swap chain flags (`DXGI_SWAP_CHAIN_FLAG` values) for what was asked and what the system gave.
pub(crate) fn swap_flags(waitable: bool, tearing: bool) -> u32 {
    const LATENCY_WAITABLE: u32 = 64;
    const ALLOW_TEARING: u32 = 2048;
    (if waitable { LATENCY_WAITABLE } else { 0 }) | (if tearing { ALLOW_TEARING } else { 0 })
}

/// What a gate waits for.
pub(crate) trait Finished {
    fn finished(&self) -> bool;
}

/// What a wait did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waited {
    /// Pending when the call began.
    pub(crate) before: usize,
    pub(crate) took: Duration,
    pub(crate) timed_out: bool,
}

/// Things submitted and not finished yet; a call can wait until at most `n` are left.
pub(crate) struct Gate<T> {
    open: Mutex<VecDeque<T>>,
    moved: Condvar,
}

impl<T: Finished> Gate<T> {
    pub(crate) const fn new() -> Self {
        Gate { open: Mutex::new(VecDeque::new()), moved: Condvar::new() }
    }

    fn held(&self) -> MutexGuard<'_, VecDeque<T>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn add(&self, items: impl IntoIterator<Item = T>) {
        self.held().extend(items);
    }

    /// Something may have finished.
    pub(crate) fn moved(&self) {
        self.moved.notify_all();
    }

    /// How many are not finished.
    pub(crate) fn pending(&self) -> usize {
        let mut open = self.held();
        open.retain(|t| !t.finished());
        open.len()
    }

    /// Waits until at most `most` are not finished, or `limit` has passed.
    pub(crate) fn wait_at_most(&self, most: usize, limit: Duration) -> Waited {
        let began = Instant::now();
        let mut open = self.held();
        open.retain(|t| !t.finished());
        let before = open.len();
        while open.len() > most {
            let left = limit.saturating_sub(began.elapsed());
            if left.is_zero() {
                return Waited { before, took: began.elapsed(), timed_out: true };
            }
            // (A finish tells us, but one that finished without telling is found within 2 ms.)
            open = self.moved.wait_timeout(open, left.min(Duration::from_millis(2))).unwrap_or_else(|e| e.into_inner()).0;
            open.retain(|t| !t.finished());
        }
        Waited { before, took: began.elapsed(), timed_out: false }
    }
}

/// Frames the title presented and frames the host showed, and when the title presented those not
/// shown yet.
pub(crate) struct Frames {
    state: Mutex<FrameState>,
    moved: Condvar,
}

#[derive(Default)]
struct FrameState {
    title: u64,
    shown: u64,
    stamps: VecDeque<Instant>,
}

impl Frames {
    pub(crate) const fn new() -> Self {
        Frames {
            state: Mutex::new(FrameState { title: 0, shown: 0, stamps: VecDeque::new() }),
            moved: Condvar::new(),
        }
    }

    fn held(&self) -> MutexGuard<'_, FrameState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The title presented: how many frames of its are not shown now (this one included).
    pub(crate) fn title_presented(&self, at: Instant) -> u64 {
        let mut s = self.held();
        s.title += 1;
        s.stamps.push_back(at);
        while s.stamps.len() > 256 {
            s.stamps.pop_front();
        }
        s.title.saturating_sub(s.shown)
    }

    /// The host showed a frame: how long ago the title presented it, if known.
    pub(crate) fn shown(&self, at: Instant) -> Option<Duration> {
        let mut s = self.held();
        // (A frame the title did not present through us is not counted.)
        let since = s.stamps.pop_front().map(|t| at.saturating_duration_since(t));
        s.shown += u64::from(since.is_some());
        drop(s);
        self.moved.notify_all();
        since
    }

    /// Waits until at most `most` frames of the title are not shown, or `limit` has passed.
    pub(crate) fn wait_at_most(&self, most: u64, limit: Duration) -> Waited {
        let began = Instant::now();
        let mut s = self.held();
        let before = s.title.saturating_sub(s.shown) as usize;
        while s.title.saturating_sub(s.shown) > most {
            let left = limit.saturating_sub(began.elapsed());
            if left.is_zero() {
                return Waited { before, took: began.elapsed(), timed_out: true };
            }
            s = self.moved.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        Waited { before, took: began.elapsed(), timed_out: false }
    }
}

impl Finished for std::sync::Arc<crate::list::thin::Recording> {
    fn finished(&self) -> bool {
        crate::list::thin::Recording::finished(self)
    }
}

static LISTS: Gate<std::sync::Arc<crate::list::thin::Recording>> = Gate::new();
static FRAMES: Frames = Frames::new();

/// Counters since the last line.
#[derive(Clone, Copy)]
enum C {
    Presents,
    LeadSum,
    LeadMax,
    Submits,
    UntranslatedSum,
    UntranslatedMax,
    ListWaitUs,
    ListWaits,
    FrameWaitUs,
    FrameWaits,
    Timeouts,
    Shown,
    LatencyUs,
    LatencyMaxUs,
    SwapWaitUs,
    SwapWaits,
    SwapTimeouts,
}
const COUNTS: usize = 17;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

fn add(c: C, n: u64) {
    COUNT[c as usize].fetch_add(n, Relaxed);
}

fn max(c: C, n: u64) {
    COUNT[c as usize].fetch_max(n, Relaxed);
}

/// The title submitted lists (`VICTORY_THIN`): they are untranslated until their threads are done.
/// Waits if the bound `VICTORY_LEAD_LISTS` is passed.
pub(crate) fn submitted(recordings: &[std::sync::Arc<crate::list::thin::Recording>]) {
    if !log_on() {
        return;
    }
    LISTS.add(recordings.iter().cloned());
    let Some(most) = lists_limit() else {
        let n = LISTS.pending() as u64;
        add(C::Submits, 1);
        add(C::UntranslatedSum, n);
        max(C::UntranslatedMax, n);
        return;
    };
    let _waiting = crate::timeline::span("the title's submit waits for lists to be translated");
    let w = LISTS.wait_at_most(most as usize, wait_most());
    add(C::Submits, 1);
    add(C::UntranslatedSum, w.before as u64);
    max(C::UntranslatedMax, w.before as u64);
    if w.took > Duration::from_micros(50) {
        add(C::ListWaits, 1);
        add(C::ListWaitUs, w.took.as_micros() as u64);
    }
    add(C::Timeouts, u64::from(w.timed_out));
}

/// A list was translated (or let go of).
pub(crate) fn translated() {
    if log_on() {
        LISTS.moved();
    }
}

/// The title presented a frame (the call has been put in the line): waits if the bound
/// `VICTORY_LEAD_FRAMES` is passed.
pub(crate) fn title_presented() {
    if !log_on() {
        return;
    }
    let lead = FRAMES.title_presented(Instant::now());
    add(C::Presents, 1);
    add(C::LeadSum, lead);
    max(C::LeadMax, lead);
    let Some(most) = frames_limit() else { return };
    let _waiting = crate::timeline::span("the title's present waits for the host to show earlier frames");
    let w = FRAMES.wait_at_most(u64::from(most), wait_most());
    if w.took > Duration::from_micros(50) {
        add(C::FrameWaits, 1);
        add(C::FrameWaitUs, w.took.as_micros() as u64);
    }
    add(C::Timeouts, u64::from(w.timed_out));
}

/// The host is about to call `Present` for a frame.
pub(crate) fn host_presented() {
    if !log_on() {
        return;
    }
    if let Some(since) = FRAMES.shown(Instant::now()) {
        let us = since.as_micros() as u64;
        add(C::Shown, 1);
        add(C::LatencyUs, us);
        max(C::LatencyMaxUs, us);
    }
}

/// The host waited `took` on the swap chain's waitable object (`timed_out`: it did not signal).
pub(crate) fn swap_waited(took: Duration, timed_out: bool) {
    add(C::SwapWaits, 1);
    add(C::SwapWaitUs, took.as_micros() as u64);
    add(C::SwapTimeouts, u64::from(timed_out));
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !log_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let n: Vec<u64> = COUNT.iter().map(|c| c.swap(0, Relaxed)).collect();
    let get = |c: C| n[c as usize] as f64;
    if n.iter().all(|&x| x == 0) {
        return;
    }
    tracing::info!(
        target: TARGET,
        "LEAD per frame (VICTORY_LEAD_LISTS={}, VICTORY_LEAD_FRAMES={}, VICTORY_SWAP_LATENCY={}, VICTORY_SWAP_TEARING={}): \
         the title ran {:.1} frames ahead of the host's Present on average (at most {:.0}); {:.0} lists untranslated at a submit on \
         average (at most {:.0}); the title waited {:.1} ms in {:.2} submits for lists and {:.1} ms in {:.2} presents for frames, {:.2} \
         waits ran out; from the title's present to the host's Present {:.1} ms on average (at most {:.1}, {:.2} frames; the \
         refresh and the compositor come after and are not in it); the host waited {:.1} ms in {:.2} waits for the swap chain \
         ({:.2} ran out)",
        lists_limit().unwrap_or(0),
        frames_limit().unwrap_or(0),
        swap_latency().unwrap_or(0),
        u8::from(tearing_wanted()),
        get(C::LeadSum) / get(C::Presents).max(1.0),
        get(C::LeadMax),
        get(C::UntranslatedSum) / get(C::Submits).max(1.0),
        get(C::UntranslatedMax),
        get(C::ListWaitUs) / 1e3 / frames,
        get(C::ListWaits) / frames,
        get(C::FrameWaitUs) / 1e3 / frames,
        get(C::FrameWaits) / frames,
        get(C::Timeouts) / frames,
        get(C::LatencyUs) / 1e3 / get(C::Shown).max(1.0),
        get(C::LatencyMaxUs) / 1e3,
        get(C::Shown) / frames,
        get(C::SwapWaitUs) / 1e3 / frames,
        get(C::SwapWaits) / frames,
        get(C::SwapTimeouts) / frames,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    struct Job(Arc<AtomicBool>);
    impl Finished for Job {
        fn finished(&self) -> bool {
            self.0.load(Relaxed)
        }
    }

    fn jobs(n: usize) -> (Vec<Arc<AtomicBool>>, Vec<Job>) {
        let flags: Vec<_> = (0..n).map(|_| Arc::new(AtomicBool::new(false))).collect();
        let jobs = flags.iter().map(|f| Job(f.clone())).collect();
        (flags, jobs)
    }

    #[test]
    fn limits_parse() {
        assert_eq!(parse_limit(None), None);
        assert_eq!(parse_limit(Some("")), None);
        assert_eq!(parse_limit(Some("0")), None);
        assert_eq!(parse_limit(Some("x")), None);
        assert_eq!(parse_limit(Some(" 12 ")), Some(12));
    }

    #[test]
    fn flags_combine() {
        assert_eq!(swap_flags(false, false), 0);
        assert_eq!(swap_flags(true, false), 64);
        assert_eq!(swap_flags(false, true), 2048);
        assert_eq!(swap_flags(true, true), 64 | 2048);
    }

    #[test]
    fn gate_does_not_wait_under_the_bound() {
        let gate = Gate::new();
        let (_f, j) = jobs(3);
        gate.add(j);
        let w = gate.wait_at_most(3, Duration::from_millis(50));
        assert_eq!((w.before, w.timed_out), (3, false));
        assert!(w.took < Duration::from_millis(40));
    }

    #[test]
    fn gate_waits_until_enough_finished() {
        let gate = Arc::new(Gate::new());
        let (flags, j) = jobs(5);
        gate.add(j);
        let g = gate.clone();
        let finisher = std::thread::spawn(move || {
            for f in flags.iter().take(3) {
                std::thread::sleep(Duration::from_millis(10));
                f.store(true, Relaxed);
                g.moved();
            }
        });
        let w = gate.wait_at_most(2, Duration::from_secs(5));
        assert!(!w.timed_out);
        assert_eq!(w.before, 5);
        assert_eq!(gate.pending(), 2);
        finisher.join().unwrap();
    }

    #[test]
    fn gate_gives_up_after_the_limit() {
        let gate = Gate::new();
        let (_f, j) = jobs(4);
        gate.add(j);
        let w = gate.wait_at_most(1, Duration::from_millis(30));
        assert!(w.timed_out);
        assert!(w.took >= Duration::from_millis(30));
        assert_eq!(gate.pending(), 4);
    }

    #[test]
    fn gate_finishing_without_a_call_is_found() {
        let gate = Gate::new();
        let (flags, j) = jobs(2);
        gate.add(j);
        let first = flags[0].clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            first.store(true, Relaxed);
        });
        // nobody calls `moved`: the poll finds it
        let w = gate.wait_at_most(1, Duration::from_secs(5));
        assert!(!w.timed_out);
        t.join().unwrap();
    }

    #[test]
    fn frames_count_the_lead_and_the_latency() {
        let f = Frames::new();
        let t0 = Instant::now();
        assert_eq!(f.title_presented(t0), 1);
        assert_eq!(f.title_presented(t0), 2);
        assert_eq!(f.title_presented(t0), 3);
        let l = f.shown(t0 + Duration::from_millis(7)).unwrap();
        assert_eq!(l, Duration::from_millis(7));
        assert_eq!(f.title_presented(t0), 3);
        // a shown frame nobody presented does not underflow
        let g = Frames::new();
        assert_eq!(g.shown(t0), None);
        assert_eq!(g.title_presented(t0), 1);
    }

    #[test]
    fn frames_wait_until_the_host_shows() {
        let f = Arc::new(Frames::new());
        let now = Instant::now();
        for _ in 0..3 {
            f.title_presented(now);
        }
        let g = f.clone();
        let t = std::thread::spawn(move || {
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(10));
                g.shown(Instant::now());
            }
        });
        let w = f.wait_at_most(1, Duration::from_secs(5));
        assert!(!w.timed_out);
        assert_eq!(w.before, 3);
        t.join().unwrap();
        let w = f.wait_at_most(0, Duration::from_millis(20));
        assert!(w.timed_out);
    }
}
