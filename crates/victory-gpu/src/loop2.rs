//! Switches and counters of the second CPU loop (`docs-loop2-cpu.md`). Nothing
//! here changes what the card is given unless its `VICTORY_*` switch says so;
//! the counters are read by [`log`] with the frame-rate line.
//!
//! - `VICTORY_UAV_DEDUP=1`: of the title's waits for every earlier shader
//!   write (its barrier groups and pipeline syncs), one that directly repeats
//!   the one before records nothing ([`crate::list::thin`] decides).
//! - `VICTORY_BARRIER_LOG=1`: the shapes of the title's barrier groups
//!   (synchronisation and access bits, layouts) are counted and listed.
//! - `VICTORY_THIN_OPS=1`: the time the translating threads spend per kind of
//!   list call is counted and listed (two clock reads a call while on).
//!
//! Always counted (a few atomics a list): the time of the two halves of a host
//! list's reset, and how late lists finish translating after the title closed
//! them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// `VICTORY_UAV_DEDUP=1` (off by default).
pub(crate) fn uav_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_UAV_DEDUP"))
}

/// `VICTORY_STATE_DEDUP=1` (off by default): a call of the title that sets the topology, the stencil
/// reference, the depth bounds, the viewports, the scissors or the blend factor to what the
/// list's translation already set, with nothing between that could have changed it
/// ([`crate::list::thin`] decides), is not made.
pub(crate) fn state_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_STATE_DEDUP"))
}

/// Since the last line: calls of those kinds seen, and left out.
pub(crate) static STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// `VICTORY_BARRIER_LOG=1` (off by default).
pub(crate) fn barrier_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_BARRIER_LOG"))
}

/// `VICTORY_THIN_OPS=1` (off by default).
pub(crate) fn thin_ops() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_THIN_OPS"))
}

/// The priority a thread of ours asked for by `name` (`VICTORY_THIN_PRIORITY`,
/// `VICTORY_SUBMIT_PRIORITY`, `VICTORY_RELAY_PRIORITY`, `VICTORY_LATE_PRIORITY`):
/// a whole number from -2 (lowest) to 2 (highest) relative to the process's, or
/// `default` where the variable is unset or says something else. Time-critical
/// and idle are not offered: a thread that spins at those starves the others.
pub(crate) fn priority_of(name: &str, default: i32) -> i32 {
    parse_priority(
        std::env::var(name).ok().as_deref(),
        crate::loop9c::plan_default(name, crate::loop7d::plan_default(name, default)),
    )
}

fn parse_priority(value: Option<&str>, default: i32) -> i32 {
    value.and_then(|v| v.trim().parse::<i32>().ok()).filter(|p| (-2..=2).contains(p)).unwrap_or(default)
}

/// Sets this thread's priority from `name` (see [`priority_of`]); a variable
/// that is not set leaves the thread as it is, which is what the code did
/// before (`default` is what it set, if anything: nothing is asked of the system
/// when the two are equal and `default` is the system's own).
pub(crate) fn set_priority(name: &str, default: i32, own: i32) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    let wanted = priority_of(name, default);
    if wanted == own {
        return;
    }
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), wanted) };
}

/// Since the last line: waits for every earlier shader write the title asked
/// for that were recorded, of them those that directly repeated the one
/// before (left out with `VICTORY_UAV_DEDUP=1`), and those left out.
pub(crate) static UAV: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// The most kinds of list call told apart.
pub(crate) const OPS: usize = 64;
/// Since the last line: by kind of list call, calls and nanoseconds.
static OP: [[AtomicU64; 2]; OPS] = [const { [const { AtomicU64::new(0) }; 2] }; OPS];

/// A stream's own counts by kind (`[calls, nanoseconds]`), added to the shared ones at its end
/// (loop 7b: the shared atomics were added to twice at every call, by all the translating
/// threads, which made the time that `VICTORY_THIN_OPS=1` measures larger than the real one).
pub(crate) fn ops_done(local: &[[u64; 2]; OPS]) {
    for (slot, [n, ns]) in OP.iter().zip(local) {
        if *n != 0 {
            slot[0].fetch_add(*n, Relaxed);
            slot[1].fetch_add(*ns, Relaxed);
        }
    }
}

/// Since the last line: nanoseconds in the allocator's reset and in the
/// list's, and resets.
static RESET: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// A host list was reset: the allocator took `allocator`, the list `list`.
pub(crate) fn reset_done(allocator: std::time::Duration, list: std::time::Duration) {
    RESET[0].fetch_add(allocator.as_nanos() as u64, Relaxed);
    RESET[1].fetch_add(list.as_nanos() as u64, Relaxed);
    RESET[2].fetch_add(1, Relaxed);
}

/// Microseconds since the first call.
pub(crate) fn now_us() -> u64 {
    static BASE: OnceLock<Instant> = OnceLock::new();
    BASE.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
}

/// Since the last line: lists whose translation ended after the title closed
/// them, the microseconds it ended after (sum), the lists that ended more
/// than a millisecond after, and the longest.
static LAG: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// A list the title closed at `closed` ([`now_us`]; 0: not known) finished
/// translating.
pub(crate) fn translated(closed: u64) {
    if closed == 0 {
        return;
    }
    let lag = now_us().saturating_sub(closed);
    LAG[0].fetch_add(1, Relaxed);
    LAG[1].fetch_add(lag, Relaxed);
    if lag > 1000 {
        LAG[2].fetch_add(1, Relaxed);
    }
    LAG[3].fetch_max(lag, Relaxed);
}

/// One barrier of a barrier group of the title's, as far as the log tells
/// them apart: the group's kind (0 global, 1 texture, 2 buffer; `u32::MAX`
/// where the group could not be read), the synchronisation and access bits
/// before and after, and the layouts of a texture's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct Shape {
    pub kind: u32,
    pub sync: [u32; 2],
    pub access: [u32; 2],
    pub layout: [u32; 2],
}

/// How big a barrier of each group kind is (D3D12's enhanced barriers: the
/// console's `Barrier` takes the same groups).
const SIZES: [usize; 3] = [16, 64, 40];
/// The most groups and barriers a group looked at.
const MOST: usize = 64;

/// The barriers of `count` groups at `groups` (each: kind and count as words,
/// then the address of its barriers), read by `read` (the title's memory:
/// whether it was all there). An unreadable group is one shape of kind
/// `u32::MAX`.
pub(crate) fn shapes_of(count: u32, groups: *const u8, read: &dyn Fn(*const u8, &mut [u8]) -> bool) -> Vec<Shape> {
    let broken = Shape { kind: u32::MAX, sync: [0; 2], access: [0; 2], layout: [0; 2] };
    let mut out = Vec::new();
    let count = (count as usize).min(MOST);
    if groups.is_null() || count == 0 {
        return out;
    }
    let mut table = vec![0u8; count * 16];
    if !read(groups, &mut table) {
        return vec![broken];
    }
    let word = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    for group in table.chunks_exact(16) {
        let (kind, n) = (word(group, 0), word(group, 4) as usize);
        let address = u64::from_le_bytes(group[8..16].try_into().unwrap_or([0; 8]));
        let Some(&size) = SIZES.get(kind as usize) else {
            out.push(broken);
            continue;
        };
        if n == 0 || n > MOST || address == 0 {
            out.push(broken);
            continue;
        }
        let mut barriers = vec![0u8; n * size];
        if !read(address as *const u8, &mut barriers) {
            out.push(broken);
            continue;
        }
        for b in barriers.chunks_exact(size) {
            out.push(Shape {
                kind,
                sync: [word(b, 0), word(b, 4)],
                access: [word(b, 8), word(b, 12)],
                layout: if kind == 1 { [word(b, 16), word(b, 20)] } else { [0; 2] },
            });
        }
    }
    out
}

/// Since the last line: groups seen, and the shapes of their barriers with
/// how often each was.
static GROUPS: Mutex<Option<(u64, HashMap<Shape, u64>)>> = Mutex::new(None);

/// The title called a barrier group call: count its shapes (`VICTORY_BARRIER_LOG=1`).
pub(crate) fn note_groups(count: u32, groups: *const u8) {
    if count == 0 {
        return;
    }
    let shapes = shapes_of(count, groups, &|at, into| crate::host::read_into(at, into));
    let mut all = GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    let (calls, map) = all.get_or_insert_with(Default::default);
    *calls += 1;
    for shape in shapes {
        *map.entry(shape).or_insert(0) += 1;
    }
}

/// The names of the list calls, by the numbers [`ops_done`] is given
/// (`thin::NAMES`).
pub(crate) fn log(frames: f64, names: &[&str]) {
    let frames = frames.max(1e-9);
    let [recorded, repeated, skipped] = [0, 1, 2].map(|i| UAV[i].swap(0, Relaxed) as f64 / frames);
    if recorded > 0.0 || repeated > 0.0 {
        tracing::info!(
            "waits for every earlier shader write that the title's barrier groups and syncs asked for, per frame (VICTORY_UAV_DEDUP={}): {recorded:.0} \
             asked for, {repeated:.0} of them directly after another with no list call between (the call of a state, or a barrier, apart), {skipped:.0} left out",
            u8::from(uav_dedup()),
        );
    }
    let [seen, left_out] = [0, 1].map(|i| STATE[i].swap(0, Relaxed) as f64 / frames);
    if seen > 0.0 {
        tracing::info!(
            "calls that set the topology, stencil reference, depth bounds, viewports, scissors or blend factor, per frame (VICTORY_STATE_DEDUP={}): {seen:.0} seen, {left_out:.0} repeating what was set and left out",
            u8::from(state_dedup()),
        );
    }
    let [n, alloc, list] = [2, 0, 1].map(|i| RESET[i].swap(0, Relaxed) as f64);
    if n > 0.0 {
        tracing::info!(
            "host list resets per frame: {:.0}, the allocator's {:.1} ms and the list's {:.1} ms of the {:.1} ms (all threads)",
            n / frames,
            alloc / 1e6 / frames,
            list / 1e6 / frames,
            (alloc + list) / 1e6 / frames,
        );
    }
    let [lists, sum, late, longest] = [0, 1, 2, 3].map(|i| LAG[i].swap(0, Relaxed) as f64);
    if lists > 0.0 {
        tracing::info!(
            "lists finished translating (VICTORY_THIN) per frame: {:.0}, on average {:.2} ms after the title closed them, {:.1} of them more than 1 ms after, the longest {:.1} ms",
            lists / frames,
            sum / 1e3 / lists,
            late / frames,
            longest / 1e3,
        );
    }
    if thin_ops() {
        let mut rows: Vec<(usize, f64, f64)> = (0..OPS)
            .filter_map(|op| {
                let [n, ns] = [0, 1].map(|i| OP[op][i].swap(0, Relaxed) as f64);
                (n > 0.0).then_some((op, n / frames, ns / 1e6 / frames))
            })
            .collect();
        rows.sort_by(|a, b| b.2.total_cmp(&a.2));
        let total: f64 = rows.iter().map(|r| r.2).sum();
        let text: Vec<String> = rows
            .iter()
            .take(12)
            .map(|&(op, n, ms)| {
                format!("{} {n:.0}x {ms:.1} ms ({:.1} us each)", names.get(op).copied().unwrap_or("?"), ms * 1e3 / n.max(1e-9))
            })
            .collect();
        tracing::info!(
            "list calls translated by threads of ours, per frame and kind (VICTORY_THIN_OPS): {total:.1} ms in all; the most: {}",
            text.join("; ")
        );
    }
    crate::loop6::log(frames, names);
    crate::loop7g::log(frames);
    crate::loop8a::log(frames);
    crate::loop8c::log(frames);
    crate::loop8e::log(frames);
    crate::loop8b::log(frames);
    crate::loop8d::log(frames);
    crate::loop8f::log(frames);
    crate::loop8g::log(frames);
    crate::loop9a::log(frames);
    crate::loop9b::log(frames);
    crate::loop9c::log(frames);
    crate::loop9d::log(frames);
    crate::loop9e::log(frames);
    crate::loop9f::log(frames);
    crate::loop9j::log(frames);
    #[cfg(windows)]
    crate::loop9g::log(frames);
    crate::loop9i::log(frames);
    if barrier_log() {
        let taken = GROUPS.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((calls, map)) = taken {
            let mut rows: Vec<(Shape, u64)> = map.into_iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let kinds = ["global", "texture", "buffer"];
            let text: Vec<String> = rows
                .iter()
                .take(14)
                .map(|(s, n)| {
                    format!(
                        "{:.1}x {} sync {:#x}>{:#x} access {:#x}>{:#x}{}",
                        *n as f64 / frames,
                        kinds.get(s.kind as usize).copied().unwrap_or("unreadable"),
                        s.sync[0],
                        s.sync[1],
                        s.access[0],
                        s.access[1],
                        if s.kind == 1 { format!(" layout {:#x}>{:#x}", s.layout[0], s.layout[1]) } else { String::new() }
                    )
                })
                .collect();
            tracing::info!(
                "the title's barrier group calls per frame (VICTORY_BARRIER_LOG): {:.0} calls; barriers by shape ({} shapes): {}",
                calls as f64 / frames,
                rows.len(),
                text.join("; ")
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A title's memory of bytes at addresses: `read` copies what is there.
    fn memory(parts: Vec<(usize, Vec<u8>)>) -> impl Fn(*const u8, &mut [u8]) -> bool {
        move |at, into| {
            let at = at as usize;
            parts
                .iter()
                .find(|(base, bytes)| at >= *base && at + into.len() <= base + bytes.len())
                .map(|(base, bytes)| into.copy_from_slice(&bytes[at - base..at - base + into.len()]))
                .is_some()
        }
    }

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    fn group(kind: u32, n: u32, at: u64) -> Vec<u8> {
        let mut g = words(&[kind, n]);
        g.extend(at.to_le_bytes());
        g
    }

    #[test]
    fn global_texture_and_buffer_barriers_are_told_apart() {
        let mut groups = group(0, 1, 0x2000);
        groups.extend(group(1, 2, 0x3000));
        groups.extend(group(2, 1, 0x4000));
        let global = words(&[0x80, 0x80, 0x10, 0x10]);
        let mut textures = words(&[0x40, 0x10, 0x8, 0x80, 2, 3]);
        textures.resize(64, 0);
        let mut second = words(&[0x20, 0x10, 0x20, 0x40, 4, 5]);
        second.resize(64, 0);
        textures.extend(second);
        let buffer = words(&[0x80, 0x2000, 0x10, 0x200]);
        let mut buffer40 = buffer;
        buffer40.resize(40, 0);
        let read = memory(vec![(0x1000, groups), (0x2000, global), (0x3000, textures), (0x4000, buffer40)]);
        let shapes = shapes_of(3, 0x1000 as *const u8, &read);
        assert_eq!(shapes.len(), 4);
        assert_eq!(shapes[0], Shape { kind: 0, sync: [0x80, 0x80], access: [0x10, 0x10], layout: [0, 0] });
        assert_eq!(shapes[1], Shape { kind: 1, sync: [0x40, 0x10], access: [0x8, 0x80], layout: [2, 3] });
        assert_eq!(shapes[2], Shape { kind: 1, sync: [0x20, 0x10], access: [0x20, 0x40], layout: [4, 5] });
        assert_eq!(shapes[3], Shape { kind: 2, sync: [0x80, 0x2000], access: [0x10, 0x200], layout: [0, 0] });
    }

    #[test]
    fn a_priority_is_between_lowest_and_highest_or_the_default() {
        assert_eq!(parse_priority(None, 1), 1);
        assert_eq!(parse_priority(Some("-2"), 1), -2);
        assert_eq!(parse_priority(Some(" 2 "), 0), 2);
        assert_eq!(parse_priority(Some("15"), 1), 1);
        assert_eq!(parse_priority(Some("high"), 0), 0);
        assert_eq!(parse_priority(Some(""), -1), -1);
    }

    #[test]
    fn what_cannot_be_read_is_one_unreadable_shape() {
        let nothing = memory(Vec::new());
        assert_eq!(shapes_of(2, 0x1000 as *const u8, &nothing)[0].kind, u32::MAX);
        // A kind that is none of the three, and a group with no barriers.
        let mut groups = group(7, 1, 0x2000);
        groups.extend(group(0, 0, 0x2000));
        let read = memory(vec![(0x1000, groups)]);
        let shapes = shapes_of(2, 0x1000 as *const u8, &read);
        assert_eq!(shapes.len(), 2);
        assert!(shapes.iter().all(|s| s.kind == u32::MAX));
        assert!(shapes_of(0, 0x1000 as *const u8, &read).is_empty());
        assert!(shapes_of(1, std::ptr::null(), &read).is_empty());
    }

    #[test]
    fn a_list_closed_just_now_is_counted_when_it_ends_translating() {
        // (A list never closed has no time.)
        translated(0);
        let closed = now_us();
        translated(closed);
        assert!(LAG[0].load(Relaxed) >= 1);
    }
}
