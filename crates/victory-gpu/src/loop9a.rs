//! Switches and counters of loop 9a (`docs/notes-loop9a.md`): the dynamic descriptor slot search.
//! Everything here is off unless its variable is set. Nothing was run in the game.
//!
//! Why: in the open world the title closes about 210 lists a frame; the threads that translate
//! them spent 1.4 to 3 s a frame (all threads) in calls whose time is nearly all in making
//! descriptor tables, and the log line `dynamic slots` says 26,000 to 29,000 asks and 4.5 to 5.8 s
//! "searching" a frame. Every ask takes the one lock of the host heap and walks a ring of 262,144
//! to 524,288 flags (`HostHeap::dynamic`) that lists not yet run keep full of holes: the translating
//! threads serialise on that lock, so the frame is as long as the sum of the walks, with the card
//! idle behind them.
//!
//! - `VICTORY_SLOT_LOG=1`: counters only: per frame, the asks of the heap, the time spent waiting
//!   for its lock and the time spent holding it, the asks refused, and how many slots were free
//!   at an ask (tells whether the lock or the walk is what costs, and how full the ring is).
//! - `VICTORY_SLOT_SCAN=1`: the walk compares 32 flags at a time instead of one (same answer; a
//!   walk of the whole ring takes about a tenth of the time).
//! - `VICTORY_SLOT_ARENA=<slots>` (1 = 64): a list takes its tables' slots from a block of its own
//!   (the first block of that many slots, each next block twice as big up to 1024), so a list asks
//!   the heap once for many tables instead of once for each; the blocks are given back with the
//!   list's other slots. Never more than half of a block is left over at the end of a list in the
//!   long run (the sizes double), and a table too big for a block, or a heap that refuses a block,
//!   goes the way it went before.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `VICTORY_SLOT_SCAN=1`.
pub(crate) fn scan_fast() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SLOT_SCAN"))
}

/// `VICTORY_SLOT_LOG=1`.
pub(crate) fn log_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SLOT_LOG"))
}

/// What one ask of the heap's `dynamic` came to (`VICTORY_SLOT_LOG`): the wait for the lock, the
/// time it was held, whether a run was found, the slots asked for and the slots free.
pub(crate) fn asked(wait: std::time::Duration, held: std::time::Duration, found: bool, n: u32, free: u32) {
    add(C::Asks, 1);
    add(C::WaitNs, wait.as_nanos() as u64);
    add(C::HeldNs, held.as_nanos() as u64);
    add(C::Failed, u64::from(!found));
    add(C::AskedSlots, u64::from(n));
    add(C::FreeSlots, u64::from(free));
}

/// The size of a list's first block of slots (`VICTORY_SLOT_ARENA`), `None`: off.
pub(crate) fn arena_first() -> Option<u32> {
    static FIRST: OnceLock<Option<u32>> = OnceLock::new();
    *FIRST.get_or_init(|| first_of(std::env::var("VICTORY_SLOT_ARENA").ok().as_deref()))
}

fn first_of(value: Option<&str>) -> Option<u32> {
    match value?.trim().parse::<u32>().ok()? {
        0 => None,
        1 => Some(64),
        n => Some(n.clamp(16, MAX_BLOCK)),
    }
}

/// The biggest block of slots a list takes at once.
pub(crate) const MAX_BLOCK: u32 = 1024;

/// What the counters count.
#[derive(Clone, Copy)]
enum C {
    /// Tables served from a list's block, with no look at the heap.
    Served,
    /// Blocks taken from the heap.
    Blocks,
    /// Slots in those blocks.
    Granted,
    /// Slots of blocks left over when the list's slots were given back.
    Slack,
    /// Blocks the heap refused (the list goes on as before).
    Refused,
    /// Tables too big for a block, or asked after a refusal.
    Direct,
    /// Nanoseconds the blocks' asks took (waiting for the lock included).
    AskNs,
    /// Walks of the ring done with the fast scan.
    Scans,
    /// `VICTORY_SLOT_LOG`: asks of the heap.
    Asks,
    /// Nanoseconds waited for the heap's lock.
    WaitNs,
    /// Nanoseconds the lock was held in asks.
    HeldNs,
    /// Asks that found no run.
    Failed,
    /// Slots asked for, summed.
    AskedSlots,
    /// Free slots seen at the asks, summed.
    FreeSlots,
}

const NAMES: [&str; 14] = [
    "tables served from a list's own block",
    "blocks taken from the heap",
    "slots in them",
    "slots left over",
    "blocks refused",
    "tables asked of the heap one by one",
    "ms asking for blocks",
    "ring walks with the fast scan",
    "asks of the heap",
    "ms waiting for the heap's lock",
    "ms holding it",
    "asks with no run found",
    "slots asked for",
    "free slots seen at asks",
];

static COUNT: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];

fn add(c: C, n: u64) {
    COUNT[c as usize].fetch_add(n, Relaxed);
}

/// Counted by the host heap when it walked the ring with the fast scan.
pub(crate) fn count_scan() {
    add(C::Scans, 1);
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !scan_fast() && arena_first().is_none() && !log_on() {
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
        .enumerate()
        .filter(|(_, (n, _))| **n > 0.0)
        .map(|(i, (n, name))| {
            let ms = [C::AskNs as usize, C::WaitNs as usize, C::HeldNs as usize].contains(&i);
            let n = if ms { n / 1e6 } else { *n };
            format!("{name} {:.1}", n / frames)
        })
        .collect();
    tracing::info!(
        target: "victory_gpu::loop2",
        "DYNAMIC SLOTS per frame (VICTORY_SLOT_ARENA={}, VICTORY_SLOT_SCAN={}, VICTORY_SLOT_LOG={}; free slots seen: {:.0} on average at an ask): {}",
        arena_first().unwrap_or(0),
        u8::from(scan_fast()),
        u8::from(log_on()),
        now[C::FreeSlots as usize] / now[C::Asks as usize].max(1.0),
        text.join("; ")
    );
}

/// A list's block of dynamic slots: tables are cut from it one after the other.
#[derive(Default)]
pub(crate) struct Arena {
    /// The title heap the block is of (an address; 0: no block).
    heap: usize,
    /// The next free slot of the block and the end of it.
    next: u32,
    end: u32,
    /// The size of the next block asked for (0: the first size).
    size: u32,
    /// The heap refused a block: no more are asked for until the list's slots are given back.
    off: bool,
}

impl Arena {
    /// `n` consecutive slots of title heap `heap`: from the block, or from a new one (`ask(size)`
    /// is the heap's own `dynamic`; `keep(first, size)` is told of each block so that it is given
    /// back with the list's slots). `None`: the caller asks the heap for `n` itself, as it did.
    pub(crate) fn take(
        &mut self,
        heap: usize,
        n: u32,
        first_size: u32,
        mut ask: impl FnMut(u32) -> Option<u32>,
        mut keep: impl FnMut(u32, u32),
    ) -> Option<u32> {
        if self.off || n == 0 {
            add(C::Direct, 1);
            return None;
        }
        if self.heap == heap && self.end - self.next >= n {
            let first = self.next;
            self.next += n;
            add(C::Served, 1);
            return Some(first);
        }
        let size = self.size.max(first_size).min(MAX_BLOCK.max(first_size));
        if u64::from(n) * 2 > u64::from(size) {
            // A table that big is a block of its own, as before.
            add(C::Direct, 1);
            return None;
        }
        add(C::Slack, u64::from(self.end - self.next));
        let began = std::time::Instant::now();
        let got = ask(size);
        add(C::AskNs, began.elapsed().as_nanos() as u64);
        let Some(base) = got else {
            add(C::Refused, 1);
            self.off = true;
            add(C::Direct, 1);
            return None;
        };
        keep(base, size);
        add(C::Blocks, 1);
        add(C::Granted, u64::from(size));
        add(C::Served, 1);
        self.heap = heap;
        self.next = base + n;
        self.end = base + size;
        self.size = (size * 2).min(MAX_BLOCK.max(first_size));
        Some(base)
    }

    /// The list's slots were given back.
    pub(crate) fn finish(&mut self) {
        if self.heap != 0 {
            add(C::Slack, u64::from(self.end - self.next));
        }
        *self = Arena::default();
    }
}

/// The first of `n` consecutive free slots of `taken` (`false`: free) in `[cursor, end)` and then in
/// `[0, second_end)`, a run being in one of the two, not across: the answer of
/// `descriptor::host::first_free_run`, found by looking at 32 flags at a time.
pub(crate) fn first_free_run(taken: &[bool], cursor: usize, end: usize, second_end: usize, n: usize) -> Option<usize> {
    count_scan();
    for (low, high) in [(cursor, end), (0, second_end)] {
        let high = high.min(taken.len());
        let mut at = low;
        while at < high {
            let Some(free) = position(&taken[at..high], false) else {
                break;
            };
            let start = at + free;
            let len = position(&taken[start..high], true).unwrap_or(high - start);
            if len >= n {
                return Some(start);
            }
            at = start + len;
        }
    }
    None
}

/// The index of the first flag equal to `want`, 32 flags at a time while they are all the other.
pub(crate) fn position(flags: &[bool], want: bool) -> Option<usize> {
    // SAFETY: a `bool` is one byte holding 0 or 1.
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(flags.as_ptr().cast(), flags.len()) };
    // A word of flags that are all not `want`.
    let skip: u64 = if want { 0 } else { 0x0101_0101_0101_0101 };
    let mut i = 0;
    while i + 32 <= bytes.len() {
        let w = |at: usize| u64::from_le_bytes(bytes[i + at..i + at + 8].try_into().unwrap_or([0; 8]));
        if (w(0) ^ skip) | (w(8) ^ skip) | (w(16) ^ skip) | (w(24) ^ skip) != 0 {
            break;
        }
        i += 32;
    }
    bytes[i..].iter().position(|&b| (b != 0) == want).map(|p| p + i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The walk that was there: one flag at a time.
    fn slow(taken: &[bool], cursor: usize, end: usize, second_end: usize, n: usize) -> Option<usize> {
        for (low, high) in [(cursor, end), (0, second_end)] {
            let mut at = low;
            while at < high {
                let Some(free) = taken[at..high].iter().position(|&slot| !slot) else {
                    break;
                };
                let start = at + free;
                let len = taken[start..high].iter().position(|&slot| slot).unwrap_or(high - start);
                if len >= n {
                    return Some(start);
                }
                at = start + len;
            }
        }
        None
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn the_fast_walk_finds_what_the_slow_one_did() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for round in 0..3000 {
            let len = 1 + (rng.next() % 700) as usize;
            // Runs of taken and free flags of mixed lengths.
            let mut taken = Vec::with_capacity(len);
            let mut state = rng.next() % 2 == 0;
            while taken.len() < len {
                let run = 1 + (rng.next() % if round % 3 == 0 { 3 } else { 90 }) as usize;
                taken.extend(std::iter::repeat_n(state, run));
                state = !state;
            }
            taken.truncate(len);
            let cursor = (rng.next() as usize) % len;
            let n = 1 + (rng.next() % 12) as usize;
            let second_end = cursor.saturating_add(n - 1).min(len);
            assert_eq!(
                first_free_run(&taken, cursor, len, second_end, n),
                slow(&taken, cursor, len, second_end, n),
                "len {len} cursor {cursor} n {n}"
            );
        }
    }

    #[test]
    fn position_is_the_first_flag_wanted() {
        for len in [0usize, 1, 31, 32, 33, 64, 100] {
            for hole in [None, Some(0usize), Some(31), Some(32), Some(len.saturating_sub(1))] {
                let mut flags = vec![true; len];
                if let Some(h) = hole.filter(|&h| h < len) {
                    flags[h] = false;
                }
                assert_eq!(position(&flags, false), flags.iter().position(|&f| !f));
                assert_eq!(position(&flags, true), flags.iter().position(|&f| f));
                let free = vec![false; len];
                assert_eq!(position(&free, true), None);
                assert_eq!(position(&free, false), if len == 0 { None } else { Some(0) });
            }
        }
    }

    #[test]
    fn the_size_of_the_first_block_parses() {
        assert_eq!(first_of(None), None);
        assert_eq!(first_of(Some("0")), None);
        assert_eq!(first_of(Some("x")), None);
        assert_eq!(first_of(Some("1")), Some(64));
        assert_eq!(first_of(Some("4")), Some(16));
        assert_eq!(first_of(Some("256")), Some(256));
        assert_eq!(first_of(Some("99999")), Some(MAX_BLOCK));
    }

    /// A heap's ring of slots as the host's `dynamic` and `release` keep it, for the block tests.
    struct Ring {
        taken: Vec<bool>,
        asks: u32,
    }
    impl Ring {
        fn ask(&mut self, n: u32) -> Option<u32> {
            self.asks += 1;
            let at = slow(&self.taken, 0, self.taken.len(), 0, n as usize)?;
            self.taken[at..at + n as usize].fill(true);
            Some(at as u32)
        }
    }

    #[test]
    fn a_block_serves_tables_in_order_and_doubles() {
        let mut ring = Ring { taken: vec![false; 20_000], asks: 0 };
        let mut arena = Arena::default();
        let mut held: Vec<(u32, u32)> = Vec::new();
        let mut handed = Vec::new();
        for _ in 0..200 {
            let first = arena
                .take(7, 5, 64, |n| ring.ask(n), |f, n| held.push((f, n)))
                .expect("a block of the ring");
            handed.push(first);
        }
        // 1000 slots in tables; the blocks were 64, 128, 256, 512 (and a 1024 one if 960 was not enough).
        let sizes: Vec<u32> = held.iter().map(|h| h.1).collect();
        assert_eq!(&sizes[..4], &[64, 128, 256, 512]);
        assert!(ring.asks as usize == held.len() && held.len() <= 5);
        // Tables never overlap and lie in the blocks.
        let mut sorted = handed.clone();
        sorted.sort_unstable();
        assert!(sorted.windows(2).all(|w| w[1] - w[0] >= 5));
        assert!(handed.iter().all(|&f| held.iter().any(|&(b, n)| f >= b && f + 5 <= b + n)));
        arena.finish();
        assert_eq!(arena.heap, 0);
    }

    #[test]
    fn a_big_table_or_a_refusal_goes_the_old_way() {
        let mut ring = Ring { taken: vec![false; 100], asks: 0 };
        let mut arena = Arena::default();
        let mut kept = 0;
        // 40 slots is more than half of a 64-slot block.
        assert_eq!(arena.take(1, 40, 64, |n| ring.ask(n), |_, _| kept += 1), None);
        assert_eq!(kept, 0);
        // A block of 64 fits, a second one of 128 does not: refused, and no more are asked for.
        assert_eq!(arena.take(1, 30, 64, |n| ring.ask(n), |_, _| kept += 1), Some(0));
        assert_eq!(arena.take(1, 30, 64, |n| ring.ask(n), |_, _| kept += 1), Some(30));
        let asks = ring.asks;
        assert_eq!(arena.take(1, 30, 64, |n| ring.ask(n), |_, _| kept += 1), None);
        assert_eq!(ring.asks, asks + 1);
        assert_eq!(arena.take(1, 2, 64, |n| ring.ask(n), |_, _| kept += 1), None);
        assert_eq!(ring.asks, asks + 1, "no more asks for blocks after a refusal");
        arena.finish();
        assert_eq!(arena.take(1, 2, 64, |n| ring.ask(n), |_, _| kept += 1), None, "the ring is full of the first block");
    }

    #[test]
    fn another_heap_gets_a_block_of_its_own() {
        let mut ring = Ring { taken: vec![false; 5000], asks: 0 };
        let mut arena = Arena::default();
        let a = arena.take(1, 4, 64, |n| ring.ask(n), |_, _| {}).unwrap();
        let b = arena.take(2, 4, 64, |n| ring.ask(n), |_, _| {}).unwrap();
        assert_ne!(a, b);
        assert_eq!(ring.asks, 2);
    }
}
