//! Switches and counters of loop 9d (`docs/notes-loop9d.md`): cheaper descriptor tables.
//! Everything here is off unless its variable is set. Nothing was run in the game.
//!
//! A frame of the open world makes 17,000 to 20,000 fresh tables of 115,000 to 130,000 entries.
//! Each entry that a list made before is one `CopyDescriptorsSimple` call (two with a raw twin),
//! and each slot that replaced a resource retires it through one shared lock.
//!
//! - `VICTORY_COPY_BATCH=1`: while `State::tables` makes a table, the descriptor copies of
//!   `make_listed` are collected in a list of the thread and sent with ONE `CopyDescriptors`
//!   call (ranges of one descriptor) at the end of the call, or at 256. The same copies, the
//!   same destinations and sources (the sources are the thread's own slots of this recording,
//!   which cannot change before the end of the call); only the number of driver calls changes.
//! - `VICTORY_RETIRE_BATCH=1`: inside `State::tables`, a resource a slot let go of is not
//!   pushed to the shared retired queue one by one but collected, with the submission number it
//!   would have been given at that moment, and pushed under ONE lock at the end of the call.
//!   The drop-at-once fast path is unchanged. The number is read when the slot let go, so no
//!   object is dropped earlier than before.
//!
//! Not done: tables shared across lists by their contents. A table's slots are held per list
//! and released with it (the ring is cut from per-list blocks, loop 9a), constant buffer
//! entries are filled per submission, and a view's slot may be made again by a later list; a
//! shared table would need its own lifetime (in-flight count per frame) and a version of every
//! view it names. That is a redesign, not a switch.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::{D3D12_CPU_DESCRIPTOR_HANDLE, ID3D12Resource};

/// `VICTORY_COPY_BATCH=1`.
pub(crate) fn copy_batch_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_COPY_BATCH") || crate::loop9j::span_on())
}

/// `VICTORY_RETIRE_BATCH=1`.
pub(crate) fn retire_batch_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_RETIRE_BATCH"))
}

/// Most copies held before they are sent.
const MOST: usize = 256;

// Counters: [0] batches sent, [1] descriptors in them (the calls that were not made are
// descriptors - batches), [2] retired resources batched, [3] retire locks taken.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COPIES: RefCell<(Vec<D3D12_CPU_DESCRIPTOR_HANDLE>, Vec<D3D12_CPU_DESCRIPTOR_HANDLE>)> =
        const { RefCell::new((Vec::new(), Vec::new())) };
    static RETIRED: RefCell<Vec<(u64, ID3D12Resource)>> = const { RefCell::new(Vec::new()) };
}

/// A table is about to be made on this thread.
pub(crate) fn begin() {
    if copy_batch_on() || retire_batch_on() {
        let _ = ACTIVE.try_with(|a| a.set(true));
    }
}

fn active() -> bool {
    ACTIVE.try_with(Cell::get).unwrap_or(false)
}

/// Holds one copy of a descriptor (`from` to `to`, CBV/SRV/UAV) for [`take_copies`]. `false`:
/// not batching, the caller copies. A full batch is `Some(true)`: the caller must send it.
pub(crate) fn push_copy(to: D3D12_CPU_DESCRIPTOR_HANDLE, from: D3D12_CPU_DESCRIPTOR_HANDLE) -> Option<bool> {
    if !copy_batch_on() || !(active() || crate::loop9j::in_span()) {
        return None;
    }
    COPIES
        .try_with(|c| {
            let mut c = c.borrow_mut();
            c.0.push(to);
            c.1.push(from);
            c.0.len() >= MOST
        })
        .ok()
}

/// The copies held, destinations and sources, emptied.
pub(crate) fn take_copies() -> Option<(Vec<D3D12_CPU_DESCRIPTOR_HANDLE>, Vec<D3D12_CPU_DESCRIPTOR_HANDLE>)> {
    let taken = COPIES
        .try_with(|c| {
            let mut c = c.borrow_mut();
            (!c.0.is_empty()).then(|| (std::mem::take(&mut c.0), std::mem::take(&mut c.1)))
        })
        .ok()
        .flatten()?;
    COUNT[0].fetch_add(1, Relaxed);
    COUNT[1].fetch_add(taken.0.len() as u64, Relaxed);
    Some(taken)
}

/// Whether this thread holds copies not sent yet.
pub(crate) fn has_copies() -> bool {
    COPIES.try_with(|c| !c.borrow().0.is_empty()).unwrap_or(false)
}

/// Throws away the copies this thread holds without sending them (loop 9j: the list they were
/// for is gone). `true` if there were any.
pub(crate) fn drop_copies() -> bool {
    COPIES
        .try_with(|c| {
            let mut c = c.borrow_mut();
            let any = !c.0.is_empty();
            c.0.clear();
            c.1.clear();
            any
        })
        .unwrap_or(false)
}

/// Holds a resource a slot let go of, numbered `started`, for [`flush_retired`]. `false`: not
/// batching, the caller retires it itself.
pub(crate) fn push_retired(started: u64, object: &ID3D12Resource) -> bool {
    if !retire_batch_on() || !active() {
        return false;
    }
    RETIRED
        .try_with(|r| r.borrow_mut().push((started, object.clone())))
        .is_ok()
}

/// What was held by [`push_retired`], emptied.
pub(crate) fn take_retired() -> Vec<(u64, ID3D12Resource)> {
    let taken = RETIRED.try_with(|r| std::mem::take(&mut *r.borrow_mut())).unwrap_or_default();
    if !taken.is_empty() {
        COUNT[2].fetch_add(taken.len() as u64, Relaxed);
        COUNT[3].fetch_add(1, Relaxed);
    }
    taken
}

/// The table is made: nothing is held any more (the caller sent both).
pub(crate) fn end() {
    let _ = ACTIVE.try_with(|a| a.set(false));
}

/// For the frame-rate line (`crate::loop2::log`).
pub(crate) fn log(frames: f64) {
    if !copy_batch_on() && !retire_batch_on() {
        return;
    }
    let frames = frames.max(1e-9);
    let c: Vec<f64> = COUNT.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    if c.iter().all(|&n| n == 0.0) {
        return;
    }
    tracing::info!(
        target: "victory_gpu::loop2",
        "TABLE BATCH per frame (VICTORY_COPY_BATCH={}, VICTORY_RETIRE_BATCH={}): {:.0} copy batches (misses: none) of {:.0} descriptors, {:.1} per batch, {:.0} KB copied; {:.0} retired resources in {:.0} lock takes",
        u8::from(copy_batch_on()),
        u8::from(retire_batch_on()),
        c[0] / frames,
        c[1] / frames,
        c[1] / c[0].max(1.0),
        c[1] * 32.0 / 1024.0 / frames,
        c[2] / frames,
        c[3] / frames,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_held_without_the_switches() {
        if !copy_batch_on() {
            begin();
            let h = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: 8 };
            assert_eq!(push_copy(h, h), None);
            assert!(take_copies().is_none());
            end();
        }
        if !retire_batch_on() {
            assert!(take_retired().is_empty());
        }
    }

    #[test]
    fn begin_and_end_toggle_the_scope() {
        end();
        assert!(!active());
        assert!(take_copies().is_none());
    }
}
