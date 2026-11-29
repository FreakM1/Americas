//! Host-memory admission for speculative texture work and reusable upload storage.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
static PRESSURED: AtomicBool = AtomicBool::new(false);
static HEADROOM: AtomicU64 = AtomicU64::new(u64::MAX);

fn memory_status() -> Option<MEMORYSTATUSEX> {
    // SAFETY: the API initializes the fields of a correctly sized structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

// The texture sweep may run for seconds inside a single submitted frame.
static NEXT_COMMIT_SAMPLE: AtomicU64 = AtomicU64::new(0);
static AVAILABLE_COMMIT: AtomicU64 = AtomicU64::new(u64::MAX);
static RETRY_UPLOAD_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn allocation_error(error: &windows::core::Error) {
    if error.code() == windows::Win32::Foundation::E_OUTOFMEMORY {
        RETRY_UPLOAD_AT.fetch_max(crate::host::coarse_ms().saturating_add(500), Ordering::Relaxed);
    }
}

thread_local! {
    static STAGING_DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn note_staging_deferred() {
    STAGING_DEFERRED.set(true);
}

pub(crate) fn take_staging_deferred() -> bool {
    STAGING_DEFERRED.replace(false)
}

pub(crate) fn upload_refused() -> bool {
    crate::host::coarse_ms() < RETRY_UPLOAD_AT.load(Ordering::Relaxed)
}

fn sample_commit(now: u64) -> u64 {
    let next = NEXT_COMMIT_SAMPLE.load(Ordering::Relaxed);
    if now >= next
        && NEXT_COMMIT_SAMPLE
            .compare_exchange(next, now.saturating_add(32), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Some(status) = memory_status()
    {
        AVAILABLE_COMMIT.store(status.ullAvailPageFile, Ordering::Relaxed);
    }
    AVAILABLE_COMMIT.load(Ordering::Relaxed)
}

fn has_upload_reserve(commit: u64, bake: bool) -> bool {
    // Keep a protective floor against Rust/game OOM aborts without starving
    // bindless world textures or one-shot ped decoration bakes when steady-state
    // commit headroom sits in the 1-4 GiB range on 32 GiB hosts.
    commit >= if bake { 256 * MIB } else { 512 * MIB }
}

fn has_growth_reserve(commit: u64, bake: bool) -> bool {
    // Growing a fresh 64 MiB upload block for speculative bindless prefetch
    // requires more headroom than reusing slices already committed inside the
    // staging pool.
    commit >= if bake { 256 * MIB } else { 1024 * MIB }
}

/// Leave commit for game allocations and submissions already in flight while
/// still letting bindless textures and one-shot material bakes upload.
pub(crate) fn admit_texture_pass(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_upload_reserve(sample_commit(now), bake)
}

/// Whether the staging allocator may commit a brand-new OS upload buffer
/// (reusing existing free ranges in already-committed pool blocks stays open
/// whenever `admit_texture_pass` is true).
pub(crate) fn allow_staging_growth(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_growth_reserve(sample_commit(now), bake)
}

pub(crate) fn limited_host_ram() -> bool {
    static LIMITED: OnceLock<bool> = OnceLock::new();
    *LIMITED.get_or_init(|| memory_status().is_some_and(|s| s.ullTotalPhys <= 32 * GIB))
}

fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    if was {
        physical < 5 * GIB || commit < 6 * GIB
    } else {
        physical <= 3 * GIB || commit <= 4 * GIB
    }
}

/// Called by the once-per-second submission sweep. A failed sample keeps the last good state.
pub(crate) fn refresh() {
    let Some(status) = memory_status() else { return };
    let (physical, commit) = (status.ullAvailPhys, status.ullAvailPageFile);
    HEADROOM.store(physical.min(commit), Ordering::Relaxed);
    let was = pressured();
    let pressure = next_pressure(was, physical, commit);
    if pressure != was {
        PRESSURED.store(pressure, Ordering::Relaxed);
        if pressure {
            tracing::warn!(
                pid = std::process::id(),
                frame = crate::frame::current(),
                physical_free_mib = physical >> 20,
                available_commit_mib = commit >> 20,
                buffer_mirror_span_mib = crate::shadow::live_span_bytes() >> 20,
                texture_staging_mib = crate::texture::live_staging_bytes() >> 20,
                spare_scratch_mib = crate::host::ALIVE[4].load(Ordering::Relaxed) >> 20,
                game_filled_gpu_texture_mib = crate::resource::KINDS[1].load(Ordering::Relaxed) >> 20,
                "host memory pressure: limiting texture prefetch and idle upload storage"
            );
        } else {
            tracing::info!(physical_free_mib = physical >> 20, available_commit_mib = commit >> 20, "host memory pressure cleared");
        }
    }
}

pub(crate) fn headroom() -> Option<u64> {
    let bytes = HEADROOM.load(Ordering::Relaxed);
    (bytes != u64::MAX).then_some(bytes)
}

pub(crate) fn pressured() -> bool {
    PRESSURED.load(Ordering::Relaxed)
}

/// True when OS commit headroom is critically low (< 1.5 GiB) or an allocation
/// just failed with `E_OUTOFMEMORY`, requiring emergency throttling.
pub(crate) fn critical_commit() -> bool {
    let now = crate::host::coarse_ms();
    now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) || sample_commit(now) < critical_commit_floor()
}

/// The OS commit headroom under which the prefetch of textures is throttled hard
/// ([`critical_commit`]): 1536 MiB, or `VICTORY_COMMIT_CRITICAL_MB` (0: never from headroom;
/// only an allocation that failed does). Loop 3: on a 32 GiB host whose commit limit sits at
/// 18-19 GiB the headroom stays at 0.5-1.8 GiB in the boat scene and every frame was held to
/// [`prefetch_limit`]'s smallest budget, while the title's surfaces (clothes) waited black.
fn critical_commit_floor() -> u64 {
    static FLOOR: OnceLock<u64> = OnceLock::new();
    *FLOOR.get_or_init(|| {
        let mib = parse_mib(std::env::var("VICTORY_COMMIT_CRITICAL_MB").ok().as_deref(), 1536);
        if mib != 1536 {
            tracing::info!(mib, "VICTORY_COMMIT_CRITICAL_MB: commit headroom that throttles texture prefetch hard");
        }
        mib * MIB
    })
}

/// A size in MiB from a switch; `default` when it is unset or unreadable. Pure, for testing.
fn parse_mib(value: Option<&str>, default: u64) -> u64 {
    value.map(str::trim).and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// The per-frame prefetch caps (critical, pressured) in bytes: 16 and 64 MiB, or
/// `VICTORY_PREFETCH_CRITICAL_MB` and `VICTORY_PREFETCH_PRESSURE_MB`.
fn prefetch_caps() -> (u64, u64) {
    static CAPS: OnceLock<(u64, u64)> = OnceLock::new();
    *CAPS.get_or_init(|| {
        let critical = parse_mib(std::env::var("VICTORY_PREFETCH_CRITICAL_MB").ok().as_deref(), 16);
        let pressure = parse_mib(std::env::var("VICTORY_PREFETCH_PRESSURE_MB").ok().as_deref(), 64);
        if (critical, pressure) != (16, 64) {
            tracing::info!(critical, pressure, "VICTORY_PREFETCH_*_MB: texture prefetch caps a frame under memory pressure");
        }
        (critical * MIB, pressure * MIB)
    })
}

/// A soft per-frame admission limit. A single texture can cross it. The
/// queue retains unserved slots so they can be retried on later frames.
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64) -> u64 {
    let (mut critical_cap, pressure_cap) = prefetch_caps();
    if critical {
        if let Some(top) = adapt() {
            critical_cap = adaptive_critical_cap(AVAILABLE_COMMIT.load(Ordering::Relaxed), critical_cap, top.max(critical_cap), critical_commit_floor());
        }
    }
    prefetch_limit_with(bytes, pressure, critical, limited, staging, (critical_cap, pressure_cap))
}

/// Loop 4, `VICTORY_COMMIT_ADAPT` (unset or `0`: as before): the commit headroom under the
/// critical line is not one step (16 MB a frame whether 1.4 GiB or 0.3 GiB are left) but a
/// ramp: from the critical cap at the upload reserve (512 MiB) up to `1` = the pressure cap
/// (64 MB), or `<n>` = n MiB, at the critical line. At 7-10 fps and 1.0-1.5 GiB left that
/// is 4 times the textures a second, and the staging pool keeps one block instead of
/// returning every idle one each second (see [`critical_staging_keep`]) so that it is not
/// made again at once. Returns the top of the ramp in bytes.
fn adapt() -> Option<u64> {
    static TOP: OnceLock<Option<u64>> = OnceLock::new();
    *TOP.get_or_init(|| {
        let top = match std::env::var("VICTORY_COMMIT_ADAPT").ok().as_deref().map(str::trim) {
            None | Some("") | Some("0") => return None,
            Some("1") => prefetch_caps().1,
            Some(n) => n.parse::<u64>().ok()? * MIB,
        };
        tracing::info!(top_mib = top >> 20, "VICTORY_COMMIT_ADAPT: the texture prefetch cap under commit pressure grows with the headroom");
        Some(top)
    })
}

/// The ramp of [`adapt`]: `lo` at or under the upload reserve, `hi` at or over `floor`,
/// a straight line between. Pure, for testing.
fn adaptive_critical_cap(headroom: u64, lo: u64, hi: u64, floor: u64) -> u64 {
    const RESERVE: u64 = 512 * MIB;
    if hi <= lo || floor <= RESERVE || headroom <= RESERVE {
        return lo;
    }
    if headroom >= floor {
        return hi;
    }
    lo + (hi - lo) * (headroom - RESERVE) / (floor - RESERVE)
}

/// How many idle staging blocks the pool keeps while the commit headroom is critical: 0 (as
/// before: all returned), or with `VICTORY_COMMIT_ADAPT` one while 768 MiB or more is left.
pub(crate) fn critical_staging_keep() -> usize {
    usize::from(adapt().is_some() && AVAILABLE_COMMIT.load(Ordering::Relaxed) >= 768 * MIB)
}

fn prefetch_limit_with(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64, caps: (u64, u64)) -> u64 {
    if critical {
        bytes.min(caps.0)
    } else if pressure || (limited && staging >= GIB) {
        bytes.min(caps.1)
    } else {
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_and_lookahead_leave_room_for_live_game_allocations() {
        for (commit, bake, lookahead, growth) in [
            (128 * MIB, false, false, false),
            (256 * MIB, true, false, false),
            (512 * MIB, true, true, false),
            (768 * MIB, true, true, false),
            (1024 * MIB, true, true, true),
        ] {
            assert_eq!(has_upload_reserve(commit, true), bake);
            assert_eq!(has_upload_reserve(commit, false), lookahead);
            assert_eq!(has_growth_reserve(commit, false), growth);
        }
    }

    #[test]
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 4 * GIB));
        assert!(next_pressure(false, 3 * GIB, 16 * GIB));
        assert!(next_pressure(true, 4 * GIB, 7 * GIB));
        assert!(next_pressure(true, 6 * GIB, 5 * GIB));
        assert!(!next_pressure(true, 5 * GIB, 6 * GIB));
        assert!(!next_pressure(false, 4 * GIB, 5 * GIB));
    }

    #[test]
    fn the_prefetch_caps_follow_their_switches_and_default_to_the_old_numbers() {
        assert_eq!(parse_mib(None, 16), 16);
        assert_eq!(parse_mib(Some(" 128 "), 16), 128);
        assert_eq!(parse_mib(Some("lots"), 64), 64);
        let old = (16 << 20, 64 << 20);
        let raised = (192 << 20, 192 << 20);
        for (pressure, critical, limited, staging) in
            [(false, false, false, 0), (true, false, false, 0), (false, true, true, 2 * GIB), (true, true, false, 0)]
        {
            let bytes = 512 << 20;
            assert!(prefetch_limit_with(bytes, pressure, critical, limited, staging, raised) >= prefetch_limit_with(bytes, pressure, critical, limited, staging, old));
        }
        assert_eq!(prefetch_limit_with(512 << 20, false, true, false, 0, raised), 192 << 20);
        assert_eq!(prefetch_limit_with(512 << 20, false, true, false, 0, old), 16 << 20);
        assert_eq!(prefetch_limit_with(512 << 20, false, false, false, 0, raised), 512 << 20);
    }

    #[test]
    fn the_adaptive_cap_is_a_ramp_between_the_reserve_and_the_critical_line() {
        let (lo, hi, floor) = (16 * MIB, 64 * MIB, 1536 * MIB);
        assert_eq!(adaptive_critical_cap(300 * MIB, lo, hi, floor), lo);
        assert_eq!(adaptive_critical_cap(512 * MIB, lo, hi, floor), lo);
        assert_eq!(adaptive_critical_cap(1024 * MIB, lo, hi, floor), 40 * MIB);
        assert_eq!(adaptive_critical_cap(1536 * MIB, lo, hi, floor), hi);
        assert_eq!(adaptive_critical_cap(4096 * MIB, lo, hi, floor), hi);
        // A top under the old cap, or a floor under the reserve, changes nothing.
        assert_eq!(adaptive_critical_cap(1024 * MIB, lo, lo, floor), lo);
        assert_eq!(adaptive_critical_cap(1024 * MIB, lo, hi, 256 * MIB), lo);
        // Never under the old cap, never over the top.
        for h in (0..2048).step_by(64) {
            let cap = adaptive_critical_cap(h * MIB, lo, hi, floor);
            assert!((lo..=hi).contains(&cap));
        }
    }

    #[test]
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 512 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
}
