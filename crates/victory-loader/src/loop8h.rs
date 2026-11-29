//! Loop 8h: the fault path of the console-only instructions (see `docs/notes-loop8h.md`).
//!
//! 1. [`first_of_kind`]: the "this instruction is emulated" warning is logged once per kind; it
//!    took a global mutex and a vector scan on every emulated instruction. Now one atomic bit
//!    per kind. Same lines, same order; always on.
//! 2. `VICTORY_PATCH_WAITS_LONG=1` (off): `monitorx` / `mwaitx` that carry prefixes (more than
//!    three bytes) were never replaced and faulted on every pass. With the switch they are
//!    replaced like the three-byte ones, by a no-op / `pause` and no-ops of the same length
//!    ([`long_wait_patch`]).
//!
//! Counters go to the log (target of the module, as `console_insn`'s own line) at powers of two.

/// The two waits.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Monitorx,
    Mwaitx,
}
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static SEEN: AtomicU64 = AtomicU64::new(0);
static LONG_PATCHED: AtomicU64 = AtomicU64::new(0);
static LONG_REFUSED: AtomicU64 = AtomicU64::new(0);

/// True once for each `kind` (0..64) over the process's life.
pub(crate) fn first_of_kind(kind: usize) -> bool {
    let bit = 1u64 << (kind & 63);
    SEEN.fetch_or(bit, Relaxed) & bit == 0
}

/// Whether the prefixed waits are replaced (`VICTORY_PATCH_WAITS_LONG=1`).
pub(crate) fn long_waits() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_WAITS_LONG").is_some_and(|v| v == "1"))
}

/// Multi-byte no-ops (Intel's recommended forms), by length 1..=8.
const NOPS: [&[u8]; 8] = [
    &[0x90],
    &[0x66, 0x90],
    &[0x0f, 0x1f, 0x00],
    &[0x0f, 0x1f, 0x40, 0x00],
    &[0x0f, 0x1f, 0x44, 0x00, 0x00],
    &[0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00],
    &[0x0f, 0x1f, 0x80, 0x00, 0x00, 0x00, 0x00],
    &[0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00],
];

/// What replaces a prefixed wait of `len` bytes (4..=8): for `monitorx` ([`Kind::Monitorx`]) a
/// no-op, for `mwaitx` `pause` then a no-op (as the three-byte patches do), same length.
pub(crate) fn long_wait_patch(kind: Kind, len: usize) -> Option<Vec<u8>> {
    if !(4..=8).contains(&len) {
        return None;
    }
    Some(match kind {
        Kind::Monitorx => NOPS[len - 1].to_vec(),
        Kind::Mwaitx => {
            let mut v = vec![0xf3, 0x90];
            v.extend_from_slice(NOPS[len - 3]);
            v
        }
    })
}

/// Counts one attempt and logs at powers of two.
pub(crate) fn note_long(done: bool) {
    let n = if done { &LONG_PATCHED } else { &LONG_REFUSED };
    let v = n.fetch_add(1, Relaxed) + 1;
    if v.is_power_of_two() {
        tracing::info!(
            patched = LONG_PATCHED.load(Relaxed),
            refused = LONG_REFUSED.load(Relaxed),
            "loop 8h: prefixed monitorx/mwaitx replaced in place (VICTORY_PATCH_WAITS_LONG)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_is_first_once() {
        assert!(first_of_kind(50));
        assert!(!first_of_kind(50));
        assert!(first_of_kind(51));
    }

    #[test]
    fn long_patches_keep_the_length() {
        for len in 4..=8 {
            assert_eq!(long_wait_patch(Kind::Monitorx, len).unwrap().len(), len);
            let m = long_wait_patch(Kind::Mwaitx, len).unwrap();
            assert_eq!(m.len(), len);
            assert_eq!(&m[..2], &[0xf3, 0x90]);
        }
        assert!(long_wait_patch(Kind::Monitorx, 3).is_none());
        assert!(long_wait_patch(Kind::Mwaitx, 9).is_none());
    }
}
