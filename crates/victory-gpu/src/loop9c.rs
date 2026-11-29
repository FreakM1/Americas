//! Switches and counters of loop 9c (`docs/notes-loop9c.md`): contention between the translating
//! threads that is not the descriptor slot ring (loop 9a). Everything here is off unless its
//! variable is set. Nothing was run in the game.
//!
//! - `VICTORY_LOCK_LOG=1`: counters only, one line per frame on `victory_gpu::loop2`:
//!   * `LOCK WAITS`: for the named locks the translators take per call or per draw ([`Lock`]), the
//!     asks, the asks that found the lock taken (and the time they then waited), and the average
//!     time of an ask by a sample of every 16th (a lock nobody holds can still cost 100 ns or
//!     more when its line goes from core to core: that is the cost of "shared" itself).
//!   * `TRANSLATORS`: for the threads of `list::thin`, the wall time and the processor cycles they
//!     spent running streams, and waiting for work; the cycles per microsecond of a thread that
//!     runs all the time are its clock (about 3,900 on an i5-9400F), so a lower number is time the
//!     thread was in the system's queue or blocked while it was "running"; the delay between a
//!     stream being handed over and a thread picking it up.
//! - `VICTORY_VIEW_CACHE=<ways>` (1 = 2048): the lookup of the view a descriptor record names
//!   (`descriptor::view`, one shared lock taken at every table entry by every thread, and by the
//!   title's own threads at every descriptor it writes) is first looked for in a cache of the
//!   thread's own, valid as long as the entries of the shared table did not change (a counter that
//!   moves whenever an entry is freed or reused). The answer is the one the lock would give.
//! - `VICTORY_SIG_CACHE=1`: the command signatures of `execute_indirect` (one shared lock at each
//!   of 4,000 to 11,500 calls a frame) are kept by each thread too; a signature, once made, is
//!   never replaced.
//! - `VICTORY_PLAN9C=1|2`: thread plan for six cores: 1, the priorities of `VICTORY_THREAD_PLAN`
//!   (submit highest, relay above normal, late-wait below normal) and the translators above
//!   normal; 2, also half as many translators as logical processors (3 on six). Each
//!   `VICTORY_*_PRIORITY` and `VICTORY_THIN_THREADS` still wins when set.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard, TryLockError};
use std::time::{Duration, Instant};

const TARGET: &str = "victory_gpu::loop2";

/// `VICTORY_LOCK_LOG=1`.
pub(crate) fn lock_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_LOCK_LOG"))
}

/// The locks that are named in the log.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Lock {
    /// `descriptor::VIEWS` (read): every table entry a draw reads, every descriptor the title writes.
    Views,
    /// `shadow::BUFFERS` (read): a buffer found by address when the thread's own memory has no answer.
    Buffers,
    /// A list's draw state: taken at every call of the stream.
    ListState,
    /// The line of recordings waiting for a translating thread.
    Ready,
    /// A recording's chunks.
    Inner,
    /// The streams' memory to use again.
    Words,
    /// The host command signatures.
    Signature,
    /// A host heap's texture queue (the table's slots read by a draw, the title's writes).
    Textures,
    /// `resource::PLACED_TEXTURES`: the texture a placed view shows, found by address and description.
    Placed,
    /// `resource::TARGETS_AT`: the texture the host writes that lies in the memory of a placed one.
    Targets,
    /// A title texture's host copy (`resource::hosted_with`, one lock for each texture).
    ResourceMade,
}
const LOCKS: usize = 11;
const LOCK_NAMES: [&str; LOCKS] = [
    "views",
    "buffers",
    "list state",
    "ready line",
    "recording",
    "words pool",
    "signatures",
    "texture queue",
    "placed textures",
    "texture targets",
    "host copy of a texture",
];
/// Per lock: asks, asks that found it taken, nanoseconds those waited, asks sampled, nanoseconds the
/// sampled asks took.
const PER_LOCK: usize = 5;

/// Counts of the translating threads, after the locks'.
#[derive(Clone, Copy)]
#[repr(usize)]
enum T {
    BusyUs = LOCKS * PER_LOCK,
    BusyCycles,
    IdleUs,
    IdleCycles,
    Runs,
    Wakes,
    WakeUs,
    ViewHits,
    ViewMisses,
    SigHits,
    SigMisses,
    PlacedHits,
    PlacedMisses,
}
const COUNTS: usize = LOCKS * PER_LOCK + 13;

/// The counters of some threads, in lines of the processor's memory of their own (a set for all
/// threads would be the cache line fight this log looks for).
#[repr(align(64))]
struct Bank([AtomicU64; COUNTS]);

const BANKS: usize = 16;
static COUNT: [Bank; BANKS] = [const { Bank([const { AtomicU64::new(0) }; COUNTS]) }; BANKS];
/// The longest wake-up delay (microseconds) since the last line, and the fastest cycle rate of a
/// run of 300 us or more (cycles per microsecond).
static WAKE_MAX: AtomicU64 = AtomicU64::new(0);
static FASTEST: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static MINE: Cell<usize> = const { Cell::new(usize::MAX) };
    static TICK: Cell<u32> = const { Cell::new(0) };
}

fn bank() -> &'static [AtomicU64; COUNTS] {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let at = MINE
        .try_with(|m| {
            if m.get() == usize::MAX {
                m.set(NEXT.fetch_add(1, Relaxed) as usize % BANKS);
            }
            m.get()
        })
        .unwrap_or(0);
    &COUNT[at].0
}

fn bump(at: usize, n: u64) {
    bank()[at].fetch_add(n, Relaxed);
}

/// Whether this ask is one of the sampled (every 16th of the thread's).
fn sampled() -> bool {
    TICK.try_with(|t| {
        let n = t.get().wrapping_add(1);
        t.set(n);
        n & 15 == 0
    })
    .unwrap_or(false)
}

fn noted(id: Lock, took: Option<Duration>) {
    let base = id as usize * PER_LOCK;
    bump(base, 1);
    if let Some(took) = took {
        bump(base + 3, 1);
        bump(base + 4, took.as_nanos() as u64);
    }
}

fn blocked(id: Lock, waited: Duration) {
    let base = id as usize * PER_LOCK;
    bump(base + 1, 1);
    bump(base + 2, waited.as_nanos() as u64);
}

/// `m.lock()` (a poisoned lock is used as it is), counted under `id` with `VICTORY_LOCK_LOG`.
#[inline]
pub(crate) fn lock<T>(id: Lock, m: &Mutex<T>) -> MutexGuard<'_, T> {
    if !lock_log() {
        return m.lock().unwrap_or_else(|e| e.into_inner());
    }
    let began = sampled().then(Instant::now);
    let guard = match m.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let at = Instant::now();
            let g = m.lock().unwrap_or_else(|e| e.into_inner());
            blocked(id, at.elapsed());
            g
        }
    };
    noted(id, began.map(|b| b.elapsed()));
    guard
}

/// `l.read()` (a poisoned lock is used as it is), counted under `id` with `VICTORY_LOCK_LOG`.
#[inline]
pub(crate) fn read<T>(id: Lock, l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    if !lock_log() {
        return l.read().unwrap_or_else(|e| e.into_inner());
    }
    let began = sampled().then(Instant::now);
    let guard = match l.try_read() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let at = Instant::now();
            let g = l.read().unwrap_or_else(|e| e.into_inner());
            blocked(id, at.elapsed());
            g
        }
    };
    noted(id, began.map(|b| b.elapsed()));
    guard
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> *mut core::ffi::c_void;
    fn QueryThreadCycleTime(thread: *mut core::ffi::c_void, cycles: *mut u64) -> i32;
}

/// The processor cycles this thread has run.
#[cfg(windows)]
fn thread_cycles() -> u64 {
    let mut cycles = 0u64;
    // SAFETY: the pseudo handle of the calling thread and an out parameter of our own.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

#[cfg(not(windows))]
fn thread_cycles() -> u64 {
    0
}

/// The start of a stretch of a translating thread's time (`VICTORY_LOCK_LOG`).
pub(crate) struct Slice {
    at: Instant,
    cycles: u64,
}

/// Begins a stretch (nothing without `VICTORY_LOCK_LOG`).
pub(crate) fn begin() -> Option<Slice> {
    lock_log().then(|| Slice { at: Instant::now(), cycles: thread_cycles() })
}

/// The stretch was the thread running a stream.
pub(crate) fn end_busy(slice: Option<Slice>) {
    let Some(s) = slice else { return };
    let (us, cycles) = (s.at.elapsed().as_micros() as u64, thread_cycles().saturating_sub(s.cycles));
    bump(T::BusyUs as usize, us);
    bump(T::BusyCycles as usize, cycles);
    bump(T::Runs as usize, 1);
    if us >= 300 {
        FASTEST.fetch_max(cycles / us.max(1), Relaxed);
    }
}

/// The stretch was the thread waiting for work.
pub(crate) fn end_idle(slice: Option<Slice>) {
    let Some(s) = slice else { return };
    bump(T::IdleUs as usize, s.at.elapsed().as_micros() as u64);
    bump(T::IdleCycles as usize, thread_cycles().saturating_sub(s.cycles));
}

/// A stream handed over at `queued` (`crate::loop2::now_us`) was picked up by a thread now.
pub(crate) fn picked_up(queued: u64) {
    if queued == 0 {
        return;
    }
    let late = crate::loop2::now_us().saturating_sub(queued);
    bump(T::Wakes as usize, 1);
    bump(T::WakeUs as usize, late);
    WAKE_MAX.fetch_max(late, Relaxed);
}

/// The time to put on a stream when it is handed over (0: not asked).
pub(crate) fn queued_now() -> u64 {
    if lock_log() { crate::loop2::now_us() } else { 0 }
}

/// A lookup of the view cache was a hit or a miss.
pub(crate) fn view_cache_result(hit: bool) {
    if lock_log() {
        bump(if hit { T::ViewHits } else { T::ViewMisses } as usize, 1);
    }
}

/// A lookup of the placed texture cache was a hit or a miss.
pub(crate) fn placed_cache_result(hit: bool) {
    if lock_log() {
        bump(if hit { T::PlacedHits } else { T::PlacedMisses } as usize, 1);
    }
}

/// A lookup of the signature cache was a hit or a miss.
pub(crate) fn sig_cache_result(hit: bool) {
    if lock_log() {
        bump(if hit { T::SigHits } else { T::SigMisses } as usize, 1);
    }
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !lock_log() {
        return;
    }
    let frames = frames.max(1e-9);
    let mut sum = [0u64; COUNTS];
    for b in &COUNT {
        for (s, c) in sum.iter_mut().zip(&b.0) {
            *s += c.swap(0, Relaxed);
        }
    }
    let rows: Vec<String> = (0..LOCKS)
        .filter(|&l| sum[l * PER_LOCK] > 0)
        .map(|l| {
            let s = &sum[l * PER_LOCK..(l + 1) * PER_LOCK];
            format!(
                "{} {:.0} asks, {:.0} found it taken ({:.2}%), {:.1} ms waited, {:.0} ns an ask (sampled)",
                LOCK_NAMES[l],
                s[0] as f64 / frames,
                s[1] as f64 / frames,
                s[1] as f64 * 100.0 / s[0].max(1) as f64,
                s[2] as f64 / 1e6 / frames,
                s[4] as f64 / s[3].max(1) as f64
            )
        })
        .collect();
    if !rows.is_empty() {
        tracing::info!(target: TARGET, "LOCK WAITS per frame (VICTORY_LOCK_LOG): {}", rows.join("; "));
    }
    let at = |t: T| sum[t as usize];
    if at(T::Runs) > 0 || at(T::IdleUs) > 0 {
        let rate = |cycles: u64, us: u64| cycles as f64 / us.max(1) as f64;
        let fastest = FASTEST.swap(0, Relaxed).max(1) as f64;
        let busy_rate = rate(at(T::BusyCycles), at(T::BusyUs));
        tracing::info!(
            target: TARGET,
            "TRANSLATORS per frame (VICTORY_LOCK_LOG, all threads): running {:.1} ms wall in {:.0} runs at {:.0} cycles/us (fastest run {:.0}: about {:.0}% of the time on a processor); waiting for work {:.1} ms at {:.0} cycles/us; {:.0} pick-ups, {:.0} us late on average, {:.0} us at most",
            at(T::BusyUs) as f64 / 1e3 / frames,
            at(T::Runs) as f64 / frames,
            busy_rate,
            fastest,
            (busy_rate / fastest * 100.0).min(100.0),
            at(T::IdleUs) as f64 / 1e3 / frames,
            rate(at(T::IdleCycles), at(T::IdleUs)),
            at(T::Wakes) as f64 / frames,
            at(T::WakeUs) as f64 / at(T::Wakes).max(1) as f64,
            WAKE_MAX.swap(0, Relaxed) as f64
        );
    }
    let (vh, vm, sh, sm) = (at(T::ViewHits), at(T::ViewMisses), at(T::SigHits), at(T::SigMisses));
    let (ph, pm) = (at(T::PlacedHits), at(T::PlacedMisses));
    if vh + vm + sh + sm + ph + pm > 0 {
        tracing::info!(
            target: TARGET,
            "CACHES per frame: views {:.0} hits {:.0} misses (VICTORY_VIEW_CACHE={}); signatures {:.0} hits {:.0} misses (VICTORY_SIG_CACHE={}); placed textures {:.0} hits {:.0} misses (VICTORY_PLACED_CACHE={})",
            vh as f64 / frames,
            vm as f64 / frames,
            view_ways(),
            sh as f64 / frames,
            sm as f64 / frames,
            u8::from(sig_cache()),
            ph as f64 / frames,
            pm as f64 / frames,
            u8::from(placed_cache())
        );
    }
}

/// `VICTORY_VIEW_CACHE=<ways>` (0: off; 1: 2,048; else rounded to a power of two between 256 and
/// 16,384).
pub(crate) fn view_ways() -> usize {
    static WAYS: OnceLock<usize> = OnceLock::new();
    *WAYS.get_or_init(|| ways_of(std::env::var("VICTORY_VIEW_CACHE").ok().as_deref()))
}

fn ways_of(value: Option<&str>) -> usize {
    match value.and_then(|v| v.trim().parse::<usize>().ok()) {
        None | Some(0) => 0,
        Some(1) => 2048,
        Some(n) => n.clamp(256, 16384).next_power_of_two().min(16384),
    }
}

/// `VICTORY_SIG_CACHE=1`.
pub(crate) fn sig_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SIG_CACHE"))
}

/// `VICTORY_PLACED_CACHE=1`.
pub(crate) fn placed_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_CACHE"))
}

/// A hash for the keys of [`Placed`]: the words of an address and a description, mixed.
#[derive(Default)]
pub(crate) struct Mix(u64);

impl std::hash::Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

/// A thread's own copy of `resource::PLACED_TEXTURES` (address and description to a texture): an
/// entry of it is made once and kept for the run, so what a thread has found there stays true.
pub(crate) type Placed = std::collections::HashMap<(u64, [u32; 14]), usize, std::hash::BuildHasherDefault<Mix>>;

/// A counter that moves whenever an entry of the shared table of views is freed or reused. Read by
/// every thread at every lookup, written rarely, and kept on a line of its own.
#[repr(align(64))]
pub(crate) struct Epoch(AtomicU64);

pub(crate) static VIEWS_EPOCH: Epoch = Epoch(AtomicU64::new(1));

/// An entry of the shared table of views was freed or reused (called under its write lock, after
/// the change).
pub(crate) fn views_changed() {
    VIEWS_EPOCH.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// The table's epoch now.
pub(crate) fn views_epoch() -> u64 {
    VIEWS_EPOCH.0.load(std::sync::atomic::Ordering::SeqCst)
}

/// A thread's own answers, by the two words of a record: direct mapped, each slot stamped with
/// the epoch it was fetched in, so that a slot of an older epoch is simply not there.
pub(crate) struct Direct<T> {
    slots: Vec<Option<(u64, u32, u32, T)>>,
}

impl<T: Clone> Direct<T> {
    pub(crate) const fn new() -> Self {
        Direct { slots: Vec::new() }
    }

    fn at(&self, i: u32, generation: u32) -> usize {
        let h = (u64::from(i) ^ u64::from(generation).rotate_left(17)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (h >> 40) as usize & (self.slots.len() - 1)
    }

    /// What was put for `(i, generation)` in `epoch`, if it is still there.
    pub(crate) fn get(&self, epoch: u64, i: u32, generation: u32) -> Option<T> {
        if self.slots.is_empty() {
            return None;
        }
        match &self.slots[self.at(i, generation)] {
            Some((e, a, g, v)) if *e == epoch && *a == i && *g == generation => Some(v.clone()),
            _ => None,
        }
    }

    /// Remembers `value`, fetched while `epoch` was the table's.
    pub(crate) fn put(&mut self, ways: usize, epoch: u64, i: u32, generation: u32, value: T) {
        if self.slots.is_empty() {
            self.slots.resize_with(ways.max(2).next_power_of_two(), || None);
        }
        let at = self.at(i, generation);
        self.slots[at] = Some((epoch, i, generation, value));
    }
}

/// `VICTORY_PLAN9C` (0 off, 1, 2).
pub(crate) fn plan() -> u32 {
    static MODE: OnceLock<u32> = OnceLock::new();
    *MODE.get_or_init(|| {
        std::env::var("VICTORY_PLAN9C").ok().and_then(|v| v.trim().parse::<u32>().ok()).map_or(0, |m| m.min(2))
    })
}

/// What a thread's priority is where its variable is not set and `VICTORY_THREAD_PLAN` has said
/// nothing: with the plan, the translators one above normal and the plan of loop 7d's three.
pub(crate) fn plan_default(name: &str, default: i32) -> i32 {
    if plan() == 0 {
        return default;
    }
    planned(name).unwrap_or(default)
}

fn planned(name: &str) -> Option<i32> {
    match name {
        "VICTORY_THIN_PRIORITY" => Some(1),
        "VICTORY_SUBMIT_PRIORITY" => Some(2),
        "VICTORY_RELAY_PRIORITY" => Some(1),
        "VICTORY_LATE_PRIORITY" => Some(-1),
        _ => None,
    }
}

/// The translators' count under the plan (mode 2), or `None`: half of the logical processors, 2 to 8.
pub(crate) fn plan_threads() -> Option<usize> {
    if plan() < 2 {
        return None;
    }
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    Some(threads_for(logical))
}

pub(crate) fn threads_for(logical: usize) -> usize {
    (logical / 2).clamp(2, 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_are_powers_of_two_in_range() {
        assert_eq!(ways_of(None), 0);
        assert_eq!(ways_of(Some("0")), 0);
        assert_eq!(ways_of(Some("x")), 0);
        assert_eq!(ways_of(Some("1")), 2048);
        assert_eq!(ways_of(Some("10")), 256);
        assert_eq!(ways_of(Some("1000")), 1024);
        assert_eq!(ways_of(Some("999999")), 16384);
    }

    #[test]
    fn plan_for_six_logical_processors() {
        assert_eq!(threads_for(6), 3);
        assert_eq!(threads_for(2), 2);
        assert_eq!(threads_for(32), 8);
        assert_eq!(planned("VICTORY_THIN_PRIORITY"), Some(1));
        assert_eq!(planned("VICTORY_SUBMIT_PRIORITY"), Some(2));
        assert_eq!(planned("VICTORY_NOTHING"), None);
    }

    #[test]
    fn a_slot_of_an_older_epoch_is_not_there() {
        let mut c: Direct<u32> = Direct::new();
        assert_eq!(c.get(1, 5, 7), None, "empty");
        c.put(256, 1, 5, 7, 99);
        assert_eq!(c.get(1, 5, 7), Some(99));
        assert_eq!(c.get(2, 5, 7), None, "the table changed");
        assert_eq!(c.get(1, 5, 8), None, "another generation");
        assert_eq!(c.get(1, 6, 7), None, "another entry");
        c.put(256, 2, 5, 7, 100);
        assert_eq!(c.get(2, 5, 7), Some(100));
        assert_eq!(c.get(1, 5, 7), None);
    }

    #[test]
    fn a_collision_replaces_and_never_answers_for_another_key() {
        let mut c: Direct<u64> = Direct::new();
        for i in 0..5000u32 {
            c.put(256, 1, i, i + 1, u64::from(i) * 3);
        }
        for i in 0..5000u32 {
            if let Some(v) = c.get(1, i, i + 1) {
                assert_eq!(v, u64::from(i) * 3);
            }
        }
        let kept = (0..5000u32).filter(|&i| c.get(1, i, i + 1).is_some()).count();
        assert!(kept > 0 && kept <= 256, "kept {kept}");
    }

    #[test]
    fn locks_are_counted_and_blocked_ones_wait() {
        // The switch is read once per process: count through the functions the log is made of.
        let m = Mutex::new(5u32);
        noted(Lock::Words, None);
        noted(Lock::Words, Some(Duration::from_nanos(200)));
        let held = m.lock().unwrap();
        std::thread::scope(|s| {
            let h = s.spawn(|| {
                let t = Instant::now();
                let g = m.lock().unwrap();
                blocked(Lock::Words, t.elapsed());
                *g
            });
            std::thread::sleep(Duration::from_millis(20));
            drop(held);
            assert_eq!(h.join().unwrap(), 5);
        });
        let mut asks = 0;
        let mut waited = 0;
        for b in &COUNT {
            asks += b.0[Lock::Words as usize * PER_LOCK].load(Relaxed);
            waited += b.0[Lock::Words as usize * PER_LOCK + 2].load(Relaxed);
        }
        assert!(asks >= 2);
        assert!(waited >= 10_000_000, "waited {waited} ns");
    }

    #[test]
    fn the_placed_map_hashes_and_finds() {
        let mut m = Placed::default();
        for n in 0..500u32 {
            let mut d = [n; 14];
            d[3] = n.wrapping_mul(7);
            m.insert((u64::from(n) << 20, d), n as usize);
        }
        for n in 0..500u32 {
            let mut d = [n; 14];
            d[3] = n.wrapping_mul(7);
            assert_eq!(m.get(&(u64::from(n) << 20, d)), Some(&(n as usize)));
            d[13] ^= 1;
            assert_eq!(m.get(&(u64::from(n) << 20, d)), None);
        }
    }

    #[test]
    fn thread_cycles_move() {
        let a = thread_cycles();
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = x.wrapping_add(std::hint::black_box(i));
        }
        std::hint::black_box(x);
        assert!(thread_cycles() > a);
    }
}
