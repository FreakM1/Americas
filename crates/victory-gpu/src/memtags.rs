//! `VICTORY_MEM_TAGS=1` (off by default): what the process's committed memory is made of, by
//! kind of region, read from the address space (`VirtualQuery`), once a minute beside the
//! `memory:` lines of the frame-rate log. It does not touch an allocation: it answers "how much
//! of the commit is write-combined (the host's upload heaps and the title's `0x400` memory),
//! how much is mapped views, how much is plain private heap, and which regions are the largest",
//! so that a cut can be aimed (`docs-loop3-gpu.md`). The largest regions come with their base
//! address and size: the sizes of the pools in the log (`VICTORY_CARD_BUFFERS_MB`, 64 MiB upload
//! blocks, the title's 21 GB of memory) tell them apart.

#![cfg_attr(not(feature = "diagnostics"), allow(dead_code))]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, PAGE_WRITECOMBINE,
    VirtualQuery,
};

/// `VICTORY_MEM_TAGS=1`.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MEM_TAGS"))
}

/// What a region is, for the totals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Committed private memory (heaps, our own allocations, the title's memory).
    Private,
    /// Committed private memory with the write-combine protection.
    PrivateWriteCombined,
    /// A mapped view of a file or section (the host's views of the title's memory too).
    Mapped,
    /// A mapped view with the write-combine protection.
    MappedWriteCombined,
    /// An image (the executable and DLLs).
    Image,
}

/// The kind of a committed region by its `Type` and `Protect`; none for what is not committed
/// or cannot be read.
pub(crate) fn kind_of(state: u32, kind: u32, protect: u32) -> Option<Kind> {
    if state & MEM_COMMIT == 0 || protect & (PAGE_NOACCESS | PAGE_GUARD) != 0 || protect == 0 {
        return None;
    }
    let wc = protect & PAGE_WRITECOMBINE != 0;
    Some(match (kind, wc) {
        (k, false) if k == MEM_PRIVATE => Kind::Private,
        (k, true) if k == MEM_PRIVATE => Kind::PrivateWriteCombined,
        (k, false) if k == MEM_MAPPED => Kind::Mapped,
        (k, true) if k == MEM_MAPPED => Kind::MappedWriteCombined,
        (k, _) if k == MEM_IMAGE => Kind::Image,
        _ => return None,
    })
}

/// Bytes by [`Kind`] and the largest runs of one kind.
#[derive(Default, Debug)]
pub(crate) struct Census {
    pub bytes: [u64; 5],
    pub regions: [u64; 5],
    /// (bytes, base, kind), largest first, at most [`TOP`].
    pub top: Vec<(u64, usize, Kind)>,
}

const TOP: usize = 12;

impl Census {
    fn add(&mut self, base: usize, bytes: u64, kind: Kind) {
        let i = kind as usize;
        self.bytes[i] += bytes;
        self.regions[i] += 1;
        let at = self.top.partition_point(|t| t.0 >= bytes);
        if at < TOP {
            self.top.insert(at, (bytes, base, kind));
            self.top.truncate(TOP);
        }
    }
}

/// Walks the address space of this process.
pub(crate) fn census() -> Census {
    let mut c = Census::default();
    let mut at = 0usize;
    loop {
        // SAFETY: a plain query of this process's own address space.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let got = unsafe { VirtualQuery(at as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
        if got == 0 {
            break;
        }
        let (base, size) = (info.BaseAddress as usize, info.RegionSize);
        if let Some(kind) = kind_of(info.State, info.Type, info.Protect) {
            c.add(base, size as u64, kind);
        }
        match base.checked_add(size.max(1)) {
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    c
}

static LAST: AtomicU64 = AtomicU64::new(0);

/// With the switch on, at most once a minute: the census as a log line.
pub(crate) fn log() {
    if !on() {
        return;
    }
    let now = crate::host::coarse_ms();
    let last = LAST.load(Relaxed);
    if last != 0 && now.saturating_sub(last) < 60_000 {
        return;
    }
    LAST.store(now, Relaxed);
    let c = census();
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let names = ["private", "private write-combined", "mapped views", "mapped write-combined", "images"];
    let totals: Vec<String> =
        (0..5).map(|i| format!("{} {:.0} MB in {} runs", names[i], mb(c.bytes[i]), c.regions[i])).collect();
    let top: Vec<String> =
        c.top.iter().map(|(b, at, k)| format!("{:#x} {:.0} MB {}", at, mb(*b), names[*k as usize])).collect();
    tracing::info!("memory by kind of region (VICTORY_MEM_TAGS): {}; the largest runs: {}", totals.join("; "), top.join("; "));
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, PAGE_READONLY};

    #[test]
    fn a_region_is_told_by_its_type_and_the_write_combine_bit() {
        assert_eq!(kind_of(MEM_COMMIT, MEM_PRIVATE, PAGE_READWRITE), Some(Kind::Private));
        assert_eq!(kind_of(MEM_COMMIT, MEM_PRIVATE, PAGE_READWRITE | PAGE_WRITECOMBINE), Some(Kind::PrivateWriteCombined));
        assert_eq!(kind_of(MEM_COMMIT, MEM_MAPPED, PAGE_READONLY), Some(Kind::Mapped));
        assert_eq!(kind_of(MEM_COMMIT, MEM_MAPPED, PAGE_READWRITE | PAGE_WRITECOMBINE), Some(Kind::MappedWriteCombined));
        assert_eq!(kind_of(MEM_COMMIT, MEM_IMAGE, PAGE_READONLY), Some(Kind::Image));
        assert_eq!(kind_of(0x2000, MEM_PRIVATE, PAGE_READWRITE), None, "reserved only");
        assert_eq!(kind_of(MEM_COMMIT, MEM_PRIVATE, PAGE_NOACCESS), None);
    }

    #[test]
    fn the_census_finds_a_block_this_test_allocates() {
        let block = vec![1u8; 48 << 20];
        let c = census();
        assert!(c.bytes[Kind::Private as usize] >= 48 << 20);
        assert!(c.top.windows(2).all(|w| w[0].0 >= w[1].0), "largest first");
        assert!(c.top.len() <= TOP);
        drop(block);
    }

    #[test]
    fn the_top_keeps_the_largest() {
        let mut c = Census::default();
        for (i, b) in [5u64, 9, 1, 7].iter().enumerate() {
            c.add(i, *b, Kind::Private);
        }
        assert_eq!(c.top.iter().map(|t| t.0).collect::<Vec<_>>(), vec![9, 7, 5, 1]);
        assert_eq!(c.bytes[0], 22);
    }
}
