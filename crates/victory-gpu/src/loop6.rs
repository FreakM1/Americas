//! Switches and counters of the sixth CPU loop (`docs-loop6.md`): the cost of
//! translating the title's list calls (`crate::list::thin`).
//!
//! - Always counted, nearly free (a local array per stream, a few atomic adds
//!   per stream): the calls translated per frame by kind ([`CALLS`]).
//! - `VICTORY_ROOT_DEDUP=1` (off): a call that sets a root argument, the
//!   pipeline, the index buffer or the vertex buffers to exactly what the call
//!   right before it on the same place set, is not made (`crate::list::thin`
//!   decides; the repeats are counted even when it is off if profiling is on).
//! - `VICTORY_THIN_PROFILE=1` (off): the time the draw path spends per phase
//!   (bind, early textures, tables, constant buffer copies, vertex and index
//!   buffers, targets, the host call) and the constant buffers copied by size.
//!   Two clock reads per phase while on; nothing but one flag read while off.
//! - `VICTORY_THIN_ACTIVE=<n>` (unset: no limit, as before): at most `n` of
//!   the translating threads run a stream at the same time, however many were
//!   started (`VICTORY_THIN_THREADS`).
//!
//! Loop 7b (`docs/notes-loop7b.md`):
//! - the profile's counters are the thread's own and are added to the shared ones when a
//!   stream ends (`flush_local`): before, every phase of every draw added to two atomics all
//!   the translating threads share, which cost more than the clock reads and made the
//!   measured time larger than the real one;
//! - with the profile on, the draws that came with nothing set since the one before them
//!   ([`draw_seen`]) and what the tables made ([`tables_seen`]) are counted and logged;
//! - `VICTORY_LEAN_DRAW=1` ([`lean`], off by default): see `crate::draw`.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::OnceLock;
use std::time::Instant;

/// `VICTORY_ROOT_DEDUP=1` (off by default).
pub(crate) fn root_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_ROOT_DEDUP"))
}

/// `VICTORY_THIN_PROFILE=1` (off by default).
pub(crate) fn profile() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_THIN_PROFILE"))
}

/// `VICTORY_LEAN_DRAW=1` (off by default): the draw path's small savings that leave what the
/// card is given as it was (see `crate::draw`: the counters of draws are the thread's own, a
/// root view's copy is not taken and given back at every draw, the interfaces a list is asked
/// for are asked once).
pub(crate) fn lean() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_LEAN_DRAW"))
}

/// Since the last line: root-argument calls seen (of the kinds
/// `VICTORY_ROOT_DEDUP` looks at) and those that repeated the call before.
pub(crate) static ROOT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Since the last line: calls translated by kind (the numbers of
/// `crate::list::thin`'s ops).
pub(crate) static CALLS: [AtomicU64; crate::loop2::OPS] = [const { AtomicU64::new(0) }; crate::loop2::OPS];

/// Adds a stream's counts (`counts[op]`) to [`CALLS`]; nothing for a kind
/// that did not occur.
pub(crate) fn add_calls(counts: &[u32; crate::loop2::OPS]) {
    for (total, &n) in CALLS.iter().zip(counts) {
        if n != 0 {
            total.fetch_add(u64::from(n), Relaxed);
        }
    }
}

/// The phases of the draw path timed with `VICTORY_THIN_PROFILE=1`. They nest:
/// `Bind` holds the next four.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Phase {
    Bind,
    EarlyTextures,
    Tables,
    CbvCopies,
    RootViews,
    VertexIndex,
    Targets,
    HostCall,
}
const PHASES: [&str; 8] = ["bind", "early textures", "tables", "constant buffers", "root views", "vertex+index", "targets", "host draw call"];
static PHASE: [[AtomicU64; 2]; 8] = [const { [const { AtomicU64::new(0) }; 2] }; 8];
/// Constant buffers copied for tables: count, bytes, and how many of 256 bytes
/// or less, 257 to 1024, 1025 to 4096, more.
static CBV: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
/// Of the draws and dispatches that were bound: how many, and how many came with nothing set
/// since the one before (see [`draw_seen`]).
static DRAWS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// What the tables made (see [`tables_seen`]).
static TABLES: [AtomicU64; TABLE_COUNTS] = [const { AtomicU64::new(0) }; TABLE_COUNTS];

/// The counters of [`TABLES`], in order: 0 tables made afresh, 1 the entries made in them, 2 of
/// those the ones a shader names (a used resource or an index it computes), 3 the entries a list
/// had made before (a descriptor copied), 4 tables the list had made before, 5 constant buffers
/// copied for the tables, 6 of the tables made before the ones left without a look at their
/// entries.
pub(crate) const TABLE_COUNTS: usize = 7;

/// A thread's counts of the profile, added to the shared ones every [`LOCAL_EVERY`] events and
/// when a stream ends ([`flush_local`]): an atomic that all the translating threads add to at
/// every phase of every draw is a cache line they fight for.
struct Local {
    phase: [[Cell<u64>; 2]; 8],
    cbv: [Cell<u64>; 6],
    draws: [Cell<u64>; 2],
    tables: [Cell<u64>; TABLE_COUNTS],
    events: Cell<u32>,
}

const LOCAL_EVERY: u32 = 8192;

thread_local! {
    static LOCAL: Local = const {
        Local {
            phase: [const { [const { Cell::new(0) }; 2] }; 8],
            cbv: [const { Cell::new(0) }; 6],
            draws: [const { Cell::new(0) }; 2],
            tables: [const { Cell::new(0) }; TABLE_COUNTS],
            events: Cell::new(0),
        }
    };
}

impl Local {
    fn event(&self) {
        let n = self.events.get() + 1;
        self.events.set(n);
        if n >= LOCAL_EVERY {
            self.flush();
        }
    }

    fn flush(&self) {
        fn drain<const N: usize>(from: &[Cell<u64>; N], to: &[AtomicU64; N]) {
            for (from, to) in from.iter().zip(to) {
                let n = from.replace(0);
                if n != 0 {
                    to.fetch_add(n, Relaxed);
                }
            }
        }
        for (from, to) in self.phase.iter().zip(&PHASE) {
            drain(from, to);
        }
        drain(&self.cbv, &CBV);
        drain(&self.draws, &DRAWS);
        drain(&self.tables, &TABLES);
        self.events.set(0);
    }
}

/// Adds this thread's counts of the profile to the shared ones (a stream ended).
pub(crate) fn flush_local() {
    if profile() {
        let _ = LOCAL.try_with(Local::flush);
    }
}

/// A phase being timed; it ends when this is dropped.
#[must_use]
pub(crate) struct Span(Option<(Phase, Instant)>);

/// Starts timing `phase` (nothing is read unless `VICTORY_THIN_PROFILE=1`).
#[inline]
pub(crate) fn span(phase: Phase) -> Span {
    Span(profile().then(|| (phase, Instant::now())))
}

impl Drop for Span {
    #[inline]
    fn drop(&mut self) {
        if let Some((phase, began)) = self.0.take() {
            let ns = began.elapsed().as_nanos() as u64;
            let _ = LOCAL.try_with(|l| {
                let slot = &l.phase[phase as usize];
                slot[0].set(slot[0].get() + 1);
                slot[1].set(slot[1].get() + ns);
                l.event();
            });
        }
    }
}

/// A constant buffer of `size` bytes was copied for a table.
#[inline]
pub(crate) fn cbv_copied(size: u32) {
    if !profile() {
        return;
    }
    let _ = LOCAL.try_with(|l| {
        let add = |c: &Cell<u64>, n: u64| c.set(c.get() + n);
        add(&l.cbv[0], 1);
        add(&l.cbv[1], u64::from(size));
        add(&l.cbv[2 + bucket(size)], 1);
        l.event();
    });
}

/// A draw or dispatch is about to be bound: `identical` if nothing the bind goes by was set
/// since the one before it was bound and nothing in the list changed (the draws a skip of the
/// bind could be about; see `docs/notes-loop7b.md`).
#[inline]
pub(crate) fn draw_seen(identical: bool) {
    let _ = LOCAL.try_with(|l| {
        l.draws[0].set(l.draws[0].get() + 1);
        l.draws[1].set(l.draws[1].get() + u64::from(identical));
        l.event();
    });
}

/// A table group was gone through: `counts` as [`TABLE_COUNTS`] says, to be added.
#[inline]
pub(crate) fn tables_seen(counts: &[u32; TABLE_COUNTS]) {
    let _ = LOCAL.try_with(|l| {
        for (c, &n) in l.tables.iter().zip(counts) {
            c.set(c.get() + u64::from(n));
        }
        l.event();
    });
}

fn bucket(size: u32) -> usize {
    match size {
        0..=256 => 0,
        257..=1024 => 1,
        1025..=4096 => 2,
        _ => 3,
    }
}

/// How many translating threads may run a stream at once
/// (`VICTORY_THIN_ACTIVE`; 0: all of them; with `VICTORY_THIN_ADAPT=1` the limit follows the load,
/// between a least and a most: `crate::loop7d`).
pub(crate) struct Gate {
    cap: AtomicUsize,
    active: AtomicUsize,
    /// The least and the most the limit may be, if it follows the load.
    adaptive: Option<(usize, usize)>,
}

impl Gate {
    pub(crate) const fn new(cap: usize) -> Self {
        Gate { cap: AtomicUsize::new(cap), active: AtomicUsize::new(0), adaptive: None }
    }

    /// A gate whose limit starts at `max` and is moved between `min` and `max` by the load.
    pub(crate) const fn following_load(min: usize, max: usize) -> Self {
        Gate { cap: AtomicUsize::new(max), active: AtomicUsize::new(0), adaptive: Some((min, max)) }
    }

    /// Takes a place if there is one (always, with no limit).
    pub(crate) fn enter(&self) -> bool {
        let mut now = self.active.load(Relaxed);
        loop {
            let cap = self.cap.load(Relaxed);
            if cap == 0 {
                return true;
            }
            if now >= cap {
                if self.adaptive.is_some() {
                    crate::loop7d::refused();
                }
                return false;
            }
            match self.active.compare_exchange_weak(now, now + 1, AcqRel, Relaxed) {
                Ok(_) => return true,
                Err(seen) => now = seen,
            }
        }
    }

    /// Gives the place back.
    pub(crate) fn leave(&self) {
        if self.cap.load(Relaxed) != 0 {
            self.active.fetch_sub(1, AcqRel);
            if let Some((min, max)) = self.adaptive {
                crate::loop7d::tick(&self.cap, min, max);
            }
        }
    }

    pub(crate) fn limited(&self) -> bool {
        self.cap.load(Relaxed) != 0
    }
}

/// The gate of the translating threads (`VICTORY_THIN_ACTIVE`, or `VICTORY_THIN_ADAPT=1`).
pub(crate) fn gate() -> &'static Gate {
    static GATE: OnceLock<Gate> = OnceLock::new();
    GATE.get_or_init(|| {
        let cap = std::env::var("VICTORY_THIN_ACTIVE").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(64);
        if cap == 0 && crate::loop7d::adapt() {
            // As many as `crate::list::thin` starts.
            let threads = std::env::var("VICTORY_THIN_THREADS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(8usize).clamp(1, 32);
            let min = crate::loop7d::adapt_min().min(threads);
            return Gate::following_load(min, threads);
        }
        Gate::new(cap)
    })
}

/// For the frame-rate line (`crate::loop2::log`), with the names of the kinds
/// of list call.
pub(crate) fn log(frames: f64, names: &[&str]) {
    let frames = frames.max(1e-9);
    let total: f64 = CALLS.iter().map(|c| c.load(Relaxed) as f64).sum();
    if total > 0.0 {
        let mut rows: Vec<(usize, f64)> = (0..CALLS.len()).filter_map(|op| {
            let n = CALLS[op].swap(0, Relaxed) as f64;
            (n > 0.0).then_some((op, n / frames))
        }).collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        let text: Vec<String> = rows.iter().take(16).map(|&(op, n)| format!("{} {n:.0}", names.get(op).copied().unwrap_or("?"))).collect();
        tracing::info!("list calls translated per frame by kind (loop 6): {:.0} in all; {}", total / frames, text.join(", "));
    }
    let [seen, left] = [0, 1].map(|i| ROOT[i].swap(0, Relaxed) as f64 / frames);
    if seen > 0.0 {
        tracing::info!(
            "calls that set a root argument, the pipeline, the index or the vertex buffers, per frame (VICTORY_ROOT_DEDUP={}): {seen:.0} seen, {left:.0} repeating the call before on the same place and left out",
            u8::from(root_dedup()),
        );
    }
    if profile() {
        let rows: Vec<String> = (0..PHASES.len())
            .filter_map(|i| {
                let [n, ns] = [0, 1].map(|k| PHASE[i][k].swap(0, Relaxed) as f64);
                (n > 0.0).then(|| format!("{} {:.0}x {:.1} ms ({:.2} us each)", PHASES[i], n / frames, ns / 1e6 / frames, ns / 1e3 / n))
            })
            .collect();
        if !rows.is_empty() {
            tracing::info!("draw path per frame and phase, all threads, nested (bind holds early textures, tables with the constant buffers, root views) (VICTORY_THIN_PROFILE): {}", rows.join("; "));
        }
        let [draws, identical] = [0, 1].map(|i| DRAWS[i].swap(0, Relaxed) as f64);
        if draws > 0.0 {
            tracing::info!(
                "draws and dispatches bound per frame (VICTORY_THIN_PROFILE, loop 7b): {:.0}, of them {:.0} with nothing set since the one bound before and nothing changed in the list ({:.1} %)",
                draws / frames,
                identical / frames,
                identical * 100.0 / draws,
            );
        }
        let t = TABLES.each_ref().map(|c| c.swap(0, Relaxed) as f64);
        if t[0] + t[4] > 0.0 {
            tracing::info!(
                "tables per frame (VICTORY_THIN_PROFILE, loop 7b): {:.0} made afresh with {:.0} entries ({:.0} named by a shader, {:.0} copied from a view the list had made, {:.0} constant buffers); {:.0} made before in the list, {:.0} of them left without a look at their entries",
                t[0] / frames,
                t[1] / frames,
                t[2] / frames,
                t[3] / frames,
                t[5] / frames,
                t[4] / frames,
                t[6] / frames,
            );
        }
        let [n, bytes, a, b, c, d] = [0, 1, 2, 3, 4, 5].map(|i| CBV[i].swap(0, Relaxed) as f64);
        if n > 0.0 {
            tracing::info!(
                "constant buffers copied for tables per frame (VICTORY_THIN_PROFILE): {:.0}, {:.2} MB; by size up to 256 B {:.0}, up to 1 KiB {:.0}, up to 4 KiB {:.0}, more {:.0}",
                n / frames,
                bytes / 1e6 / frames,
                a / frames,
                b / frames,
                c / frames,
                d / frames,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gate_with_no_limit_lets_everyone_in() {
        let g = Gate::new(0);
        assert!((0..100).all(|_| g.enter()));
        g.leave();
        assert!(!g.limited());
    }

    #[test]
    fn a_gate_holds_back_what_is_over_its_limit() {
        let g = Gate::new(2);
        assert!(g.enter() && g.enter());
        assert!(!g.enter(), "the third waits");
        g.leave();
        assert!(g.enter(), "a place was given back");
        assert!(!g.enter());
    }

    #[test]
    fn a_gate_is_never_over_its_limit_with_threads_at_it() {
        use std::sync::Arc;
        let g = Arc::new(Gate::new(3));
        let inside = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let (g, inside, most) = (g.clone(), inside.clone(), most.clone());
                std::thread::spawn(move || {
                    for _ in 0..2000 {
                        if g.enter() {
                            let n = inside.fetch_add(1, SeqCst) + 1;
                            most.fetch_max(n, SeqCst);
                            inside.fetch_sub(1, SeqCst);
                            g.leave();
                        }
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert!(most.load(SeqCst) <= 3);
        assert!(g.enter() && g.enter() && g.enter() && !g.enter(), "every place was given back");
    }

    #[test]
    fn constant_buffer_sizes_fall_in_their_buckets() {
        assert_eq!([0, 256, 257, 1024, 1025, 4096, 4097, u32::MAX].map(bucket), [0, 0, 1, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn a_threads_counts_are_added_up_when_it_flushes() {
        let before = [DRAWS[0].load(Relaxed), DRAWS[1].load(Relaxed), TABLES[1].load(Relaxed), PHASE[3][0].load(Relaxed)];
        LOCAL.with(|l| {
            l.draws[0].set(5);
            l.draws[1].set(2);
            l.tables[1].set(7);
            l.phase[3][0].set(4);
            l.flush();
            // Handed over once.
            l.flush();
            assert_eq!(l.events.get(), 0);
        });
        assert_eq!(DRAWS[0].load(Relaxed) - before[0], 5);
        assert_eq!(DRAWS[1].load(Relaxed) - before[1], 2);
        assert_eq!(TABLES[1].load(Relaxed) - before[2], 7);
        assert_eq!(PHASE[3][0].load(Relaxed) - before[3], 4);
    }

    #[test]
    fn calls_are_added_by_kind() {
        let mut counts = [0u32; crate::loop2::OPS];
        counts[3] = 5;
        counts[44] = 2;
        let before = [CALLS[3].load(Relaxed), CALLS[44].load(Relaxed)];
        add_calls(&counts);
        assert_eq!([CALLS[3].load(Relaxed) - before[0], CALLS[44].load(Relaxed) - before[1]], [5, 2]);
    }
}
