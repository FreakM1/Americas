//! Loop 8h: per-call cost of the loader-facing kernel exports (see `docs/notes-loop8h.md`).
//!
//! 1. [`host_policy`]: `find_module` (behind `GetModuleHandle*` and `LoadLibrary*`) built
//!    `HostPolicy::default()` (about thirty `String`s) on every call. Now built once; the list
//!    never changes. Always on.
//! 2. `VICTORY_GETPROC_CACHE=1` (off): `GetProcAddress` on a host module read the module's file
//!    name from Windows, built `String`s, and searched every export of every module of ours,
//!    at each call. With the switch the answer is remembered per (module, name); only found
//!    names of modules that are not the title's images are kept, and `FreeLibrary` of a host
//!    module forgets all of them.
//!
//! Counters are logged (target of this module) at powers of two.

use crate::HostPolicy;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// The default host policy, built once.
pub(crate) fn host_policy() -> &'static HostPolicy {
    static P: OnceLock<HostPolicy> = OnceLock::new();
    P.get_or_init(HostPolicy::default)
}

/// `VICTORY_GETPROC_CACHE=1`.
pub(crate) fn getproc_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_GETPROC_CACHE").is_some_and(|v| v == "1"))
}

/// FNV-1a: the keys are our own hashes already, short names; no SipHash.
#[derive(Default)]
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

struct Entry {
    module: usize,
    /// The name's bytes; an ordinal as its eight bytes behind a 0 marker.
    name: Box<[u8]>,
    address: usize,
}

type Map = HashMap<u64, Entry, BuildHasherDefault<Fnv>>;
static CACHE: Mutex<Option<Map>> = Mutex::new(None);
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

fn key(module: usize, name: &[u8]) -> u64 {
    let mut h = Fnv::default();
    h.write(&module.to_le_bytes());
    h.write(name);
    h.finish()
}

/// What was remembered for `name` in `module`.
pub(crate) fn cached(module: usize, name: &[u8]) -> Option<usize> {
    let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let hit = guard.as_ref()?.get(&key(module, name)).filter(|e| e.module == module && *e.name == *name).map(|e| e.address);
    drop(guard);
    let n = if hit.is_some() { &HITS } else { &MISSES };
    let v = n.fetch_add(1, Relaxed) + 1;
    if v.is_power_of_two() && v >= 1024 {
        tracing::info!(hits = HITS.load(Relaxed), misses = MISSES.load(Relaxed), "loop 8h: GetProcAddress answers remembered (VICTORY_GETPROC_CACHE)");
    }
    hit
}

/// Remembers an answer (not a null one).
pub(crate) fn remember(module: usize, name: &[u8], address: usize) {
    if address == 0 {
        return;
    }
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(Map::default).insert(key(module, name), Entry { module, name: name.into(), address });
}

/// Forgets everything (a module was freed: its address may be another one's later).
pub(crate) fn forget_all() {
    if let Some(m) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.clear();
    }
}

/// The cache key bytes of a name pointer: the name, or the ordinal.
pub(crate) fn name_bytes(name: *const u8) -> Vec<u8> {
    if (name as usize) < 0x1_0000 {
        let mut v = vec![0u8];
        v.extend_from_slice(&(name as usize).to_le_bytes());
        v
    } else {
        // SAFETY: not an ordinal, so the title passes a NUL-terminated name.
        unsafe { std::ffi::CStr::from_ptr(name.cast()) }.to_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_by_module_and_name_and_forgets() {
        assert_eq!(cached(0x10, b"Foo"), None);
        remember(0x10, b"Foo", 0x99);
        remember(0x10, b"Null", 0);
        assert_eq!(cached(0x10, b"Foo"), Some(0x99));
        assert_eq!(cached(0x20, b"Foo"), None);
        assert_eq!(cached(0x10, b"Null"), None);
        forget_all();
        assert_eq!(cached(0x10, b"Foo"), None);
    }

    #[test]
    fn host_policy_equals_default() {
        assert_eq!(host_policy().allow, HostPolicy::default().allow);
    }
}
