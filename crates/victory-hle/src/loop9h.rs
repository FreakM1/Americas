//! Loop 9h: operating-system scheduling effects (see `docs/notes-loop9h.md`).
//!
//! The title was written for eight console cores and pins its threads with
//! `SetThreadAffinityMask` / `SetThreadIdealProcessor`. Those imports went to Windows
//! unchanged, so on a 6-core PC a mask with a core that does not exist (6, 7) made the whole
//! call fail (the thread stays unpinned) and a mask with one or two valid cores pinned hot
//! threads onto the same core. Every switch is off by default; with all off the calls behave
//! as before (only `VICTORY_THREAD_LOG=1` adds log lines).
//!
//! - `VICTORY_THREAD_LOG=1`: logs, on target `victory_gpu::loop2`, each affinity / ideal
//!   processor / priority the title asks (asked and applied) and a per-core summary (how many
//!   threads are pinned to one single core; two or more is the oversubscription).
//! - `VICTORY_AFFINITY=1|2|3`: 1 clip the mask to the cores that exist (an empty result means
//!   all cores), 2 also unpin a thread whose mask covers fewer than half the cores, 3 ignore
//!   all affinity and ideal-processor requests. Ideal processors: 1 and 2 fold `n % cpus`.
//! - `VICTORY_PRIORITY_BOOST=1|2`: 1 refuses the title's `SetThreadPriorityBoost(disable)`,
//!   2 turns the dynamic boost off for the process.
//! - `VICTORY_MMCSS=1|2`: joins the MMCSS task "Games" (1) or "Pro Audio" (2) on the main
//!   thread and on each title thread that calls one of the hooked setters on itself.
//! - `VICTORY_PROCESS_CLASS=high`: `HIGH_PRIORITY_CLASS` (default stays above normal).
//! - `VICTORY_TIMER_NT=1`: `NtSetTimerResolution` to the finest the system allows (usually
//!   0.5 ms) on top of `timeBeginPeriod`.
//! - `VICTORY_MEMORY_PRIORITY=1`: process memory priority 5 (normal).
//! - `VICTORY_WORKING_SET_MB=n`: minimum working set of n MB.
//! - `VICTORY_THREAD_THROTTLE_OFF=1`: the loader's per-thread opt-out of power throttling.

#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const TARGET: &str = "victory_gpu::loop2";

fn number(name: &str) -> u32 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// `VICTORY_AFFINITY`: 0 as asked, 1 clip, 2 clip and unpin narrow masks, 3 ignore.
pub(crate) fn affinity_mode() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| number("VICTORY_AFFINITY").min(3))
}

/// `VICTORY_THREAD_LOG=1`.
pub(crate) fn plan_on() -> bool {
    static M: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *M.get_or_init(|| std::env::var_os("VICTORY_THREAD_LOG").is_some_and(|v| v == "1"))
}

fn boost_mode() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| number("VICTORY_PRIORITY_BOOST").min(2))
}

fn mmcss_mode() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| number("VICTORY_MMCSS").min(2))
}

/// The mask to apply for a title's request `asked`, given the processors the process may use
/// (`system`) and `VICTORY_AFFINITY` (`mode`).
pub(crate) fn remap_mask(asked: usize, system: usize, mode: u32) -> usize {
    match mode {
        0 => asked,
        3 => system,
        _ => {
            let clipped = asked & system;
            if clipped == 0 {
                return system;
            }
            if mode >= 2 && clipped.count_ones() * 2 < system.count_ones() {
                return system;
            }
            clipped
        }
    }
}

/// The ideal processor to ask Windows for, `None` = leave the thread alone.
pub(crate) fn remap_ideal(asked: u32, cpus: u32, mode: u32) -> Option<u32> {
    match mode {
        0 => Some(asked),
        3 => None,
        // 64 is MAXIMUM_PROCESSORS: "no preference" stays one.
        _ if asked >= 64 || cpus == 0 => Some(asked),
        _ => Some(asked % cpus),
    }
}

/// One thread's requests as the title made them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    pub tid: u32,
    /// `(asked, applied)`.
    pub priority: Option<(i32, i32)>,
    pub asked_mask: Option<usize>,
    pub applied_mask: Option<usize>,
    /// The call failed (Windows refused the mask).
    pub mask_failed: bool,
    pub ideal: Option<(u32, Option<u32>)>,
}

/// Per core: threads pinned to that core alone, and threads allowed on it.
pub(crate) fn core_load(entries: &[Entry], cpus: u32, system: usize) -> Vec<(u32, u32)> {
    (0..cpus.min(usize::BITS))
        .map(|c| {
            let bit = 1usize << c;
            let mut pinned = 0;
            let mut allowed = 0;
            for e in entries {
                let mask = match (e.applied_mask, e.mask_failed) {
                    (Some(m), false) => m & system,
                    _ => system,
                };
                if mask & bit != 0 {
                    allowed += 1;
                    if mask == bit {
                        pinned += 1;
                    }
                }
            }
            (pinned, allowed)
        })
        .collect()
}

/// The summary line text.
pub(crate) fn summary(entries: &[Entry], cpus: u32, system: usize) -> String {
    let load = core_load(entries, cpus, system);
    let cores: Vec<String> = load.iter().enumerate().map(|(i, (p, a))| format!("c{i}:pin{p}/ok{a}")).collect();
    let crowded: Vec<String> = load
        .iter()
        .enumerate()
        .filter(|(_, (p, _))| *p >= 2)
        .map(|(i, (p, _))| format!("core {i} has {p} threads pinned to it alone"))
        .collect();
    let failed = entries.iter().filter(|e| e.mask_failed).count();
    let unpinned = entries.iter().filter(|e| e.asked_mask.is_none()).count();
    format!(
        "{} title threads seen, {failed} affinity calls refused by Windows (thread left unpinned), {unpinned} never asked; {}; {}",
        entries.len(),
        cores.join(" "),
        if crowded.is_empty() { "no core is shared by pinned threads".to_string() } else { crowded.join("; ") }
    )
}

static PLAN: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static LOGGED: AtomicU32 = AtomicU32::new(0);

fn plan() -> std::sync::MutexGuard<'static, Vec<Entry>> {
    PLAN.lock().unwrap_or_else(|e| e.into_inner())
}

fn with_entry(tid: u32, f: impl FnOnce(&mut Entry)) {
    let mut p = plan();
    let i = match p.iter().position(|e| e.tid == tid) {
        Some(i) => i,
        None => {
            p.push(Entry { tid, ..Entry::default() });
            p.len() - 1
        }
    };
    f(&mut p[i]);
}

#[cfg(windows)]
fn log_entry(tid: u32, what: &str) {
    if LOGGED.fetch_add(1, Relaxed) >= 400 {
        return;
    }
    let (cpus, system) = system_cpus();
    let line = summary(&plan(), cpus, system);
    tracing::info!(target: TARGET, tid, "thread plan: {what}; {line} (process mask {system:#x}, VICTORY_AFFINITY={})", affinity_mode());
}

#[cfg(windows)]
fn system_cpus() -> (u32, usize) {
    static S: std::sync::OnceLock<(u32, usize)> = std::sync::OnceLock::new();
    *S.get_or_init(|| {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
        let (mut process, mut system) = (0usize, 0usize);
        // SAFETY: two out-parameters of our own.
        let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0;
        let mask = if ok && process != 0 { process } else { 1 };
        (mask.count_ones(), mask)
    })
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    pub(super) fn thread_id(handle: *mut c_void) -> u32 {
        // SAFETY: the title's thread handle (or a pseudo handle); 0 on failure.
        unsafe { windows_sys::Win32::System::Threading::GetThreadId(handle) }
    }

    pub(super) fn current_id() -> u32 {
        // SAFETY: plain query.
        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
    }

    static AV_SET: AtomicUsize = AtomicUsize::new(0);

    /// Resolves `AvSetMmThreadCharacteristicsW` (once; never inside the loader lock).
    fn avrt() -> usize {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
            // SAFETY: a system DLL by name.
            let module = unsafe { LoadLibraryA(c"avrt.dll".as_ptr().cast()) };
            if !module.is_null() {
                // SAFETY: as above.
                if let Some(f) = unsafe { GetProcAddress(module, c"AvSetMmThreadCharacteristicsW".as_ptr().cast()) } {
                    AV_SET.store(f as usize, Relaxed);
                }
            }
        });
        AV_SET.load(Relaxed)
    }

    /// The calling thread joins the MMCSS task of `mode`; true if it did.
    pub(super) fn join_mmcss(mode: u32) -> bool {
        let f = avrt();
        if f == 0 || mode == 0 {
            return false;
        }
        let task: Vec<u16> = if mode == 2 { "Pro Audio" } else { "Games" }.encode_utf16().chain(Some(0)).collect();
        let mut index = 0u32;
        // SAFETY: `f` is the export named above, `task` is NUL-terminated.
        let handle = unsafe {
            let f: unsafe extern "system" fn(*const u16, *mut u32) -> *mut c_void = std::mem::transmute(f);
            f(task.as_ptr(), &mut index)
        };
        !handle.is_null()
    }

    thread_local! {
        static JOINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// MMCSS for a title thread the first time it uses a hooked setter on itself.
    pub(super) fn maybe_join(tid: u32) {
        let mode = mmcss_mode();
        if mode == 0 || tid != current_id() || JOINED.with(|j| j.replace(true)) {
            return;
        }
        let ok = join_mmcss(mode);
        tracing::info!(target: TARGET, tid, ok, mode, "thread plan: MMCSS joined by a title thread");
    }
}

/// `SetThreadAffinityMask` for the title ([`remap_mask`]); returns the previous mask, 0 on failure.
#[cfg(windows)]
pub(crate) extern "system" fn SetThreadAffinityMask(thread: *mut std::ffi::c_void, mask: usize) -> usize {
    let (_, system) = system_cpus();
    let applied = remap_mask(mask, system, affinity_mode());
    // SAFETY: forwarding the title's handle.
    let before = unsafe { windows_sys::Win32::System::Threading::SetThreadAffinityMask(thread, applied) };
    if plan_on() || mmcss_mode() != 0 {
        let tid = win::thread_id(thread);
        win::maybe_join(tid);
        if plan_on() {
            with_entry(tid, |e| {
                e.asked_mask = Some(mask);
                e.applied_mask = Some(if before == 0 { system } else { applied });
                e.mask_failed = before == 0;
            });
            let verdict = if before == 0 { "REFUSED (thread stays on all cores)" } else { "ok" };
            log_entry(tid, &format!("affinity asked {mask:#x} applied {applied:#x} {verdict}"));
        }
    }
    before
}

/// `SetThreadIdealProcessor` for the title ([`remap_ideal`]).
#[cfg(windows)]
pub(crate) extern "system" fn SetThreadIdealProcessor(thread: *mut std::ffi::c_void, ideal: u32) -> u32 {
    let (cpus, _) = system_cpus();
    let applied = remap_ideal(ideal, cpus, affinity_mode());
    let before = match applied {
        // SAFETY: forwarding the title's handle.
        Some(n) => unsafe { windows_sys::Win32::System::Threading::SetThreadIdealProcessor(thread, n) },
        None => 0,
    };
    if plan_on() {
        let tid = win::thread_id(thread);
        with_entry(tid, |e| e.ideal = Some((ideal, applied)));
        log_entry(tid, &format!("ideal processor asked {ideal} applied {applied:?} (cpus {cpus})"));
    }
    before
}

/// `PROCESSOR_NUMBER`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ProcessorNumber {
    pub group: u16,
    pub number: u8,
    pub reserved: u8,
}

/// `SetThreadIdealProcessorEx` for the title.
#[cfg(windows)]
pub(crate) extern "system" fn SetThreadIdealProcessorEx(
    thread: *mut std::ffi::c_void,
    ideal: *const ProcessorNumber,
    previous: *mut ProcessorNumber,
) -> i32 {
    let (cpus, _) = system_cpus();
    // SAFETY: the title's pointer, read once; null falls through to the host.
    let asked = (!ideal.is_null()).then(|| unsafe { *ideal });
    let mut forwarded = asked;
    let mut applied = None;
    if let Some(a) = asked.filter(|a| a.group == 0) {
        applied = remap_ideal(u32::from(a.number), cpus, affinity_mode());
        match applied {
            Some(n) => forwarded = Some(ProcessorNumber { number: n as u8, ..a }),
            None => {
                if plan_on() {
                    log_entry(win::thread_id(thread), &format!("ideal processor (Ex) asked {} ignored", a.number));
                }
                return 1;
            }
        }
    }
    let p = forwarded.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: forwarding the title's handle and out-pointer.
    let done = unsafe { windows_sys::Win32::System::Threading::SetThreadIdealProcessorEx(thread, p.cast(), previous.cast()) };
    if plan_on() {
        if let Some(a) = asked {
            let tid = win::thread_id(thread);
            with_entry(tid, |e| e.ideal = Some((u32::from(a.number), applied)));
            log_entry(tid, &format!("ideal processor (Ex) asked {} applied {applied:?} ok {}", a.number, done != 0));
        }
    }
    done
}

/// `SetProcessAffinityMask` for the title.
#[cfg(windows)]
pub(crate) extern "system" fn SetProcessAffinityMask(process: *mut std::ffi::c_void, mask: usize) -> i32 {
    let (_, system) = system_cpus();
    let applied = remap_mask(mask, system, affinity_mode());
    if affinity_mode() == 3 {
        return 1;
    }
    // SAFETY: forwarding the title's handle.
    let done = unsafe { windows_sys::Win32::System::Threading::SetProcessAffinityMask(process, applied) };
    if plan_on() {
        tracing::info!(target: TARGET, "thread plan: PROCESS affinity asked {mask:#x} applied {applied:#x} ok {}", done != 0);
    }
    done
}

/// `SetThreadPriorityBoost` for the title (`VICTORY_PRIORITY_BOOST=1`: a request to disable is refused).
#[cfg(windows)]
pub(crate) extern "system" fn SetThreadPriorityBoost(thread: *mut std::ffi::c_void, disable: i32) -> i32 {
    let disable = if boost_mode() == 1 { 0 } else { disable };
    // SAFETY: forwarding the title's handle.
    unsafe { windows_sys::Win32::System::Threading::SetThreadPriorityBoost(thread, disable) }
}

/// Called by the kernel `SetThreadPriority` hook: for the thread plan and MMCSS.
#[cfg(windows)]
pub(crate) fn note_priority(thread: *mut std::ffi::c_void, asked: i32, applied: i32) {
    if !plan_on() && mmcss_mode() == 0 {
        return;
    }
    let tid = win::thread_id(thread);
    win::maybe_join(tid);
    if plan_on() {
        with_entry(tid, |e| e.priority = Some((asked, applied)));
        log_entry(tid, &format!("priority asked {asked} applied {applied}"));
    }
}

/// Process-wide settings of this loop, called once at the end of `use_console_timers`.
#[cfg(windows)]
pub fn apply_process() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessWorkingSetSize, HIGH_PRIORITY_CLASS, MEMORY_PRIORITY_INFORMATION, ProcessMemoryPriority,
        SetPriorityClass, SetProcessInformation, SetProcessPriorityBoost, SetProcessWorkingSetSize,
    };
    // SAFETY: pseudo handle.
    let me = unsafe { GetCurrentProcess() };
    let (cpus, system) = system_cpus();
    if std::env::var("VICTORY_PROCESS_CLASS").is_ok_and(|v| v.eq_ignore_ascii_case("high")) {
        // SAFETY: a plain process setting.
        let ok = unsafe { SetPriorityClass(me, HIGH_PRIORITY_CLASS) } != 0;
        tracing::info!(target: TARGET, ok, "thread plan: process priority class HIGH (VICTORY_PROCESS_CLASS=high)");
    }
    if boost_mode() == 2 {
        // SAFETY: a plain process setting.
        let ok = unsafe { SetProcessPriorityBoost(me, 1) } != 0;
        tracing::info!(target: TARGET, ok, "thread plan: dynamic priority boost OFF for the process (VICTORY_PRIORITY_BOOST=2)");
    }
    if std::env::var_os("VICTORY_MEMORY_PRIORITY").is_some_and(|v| v == "1") {
        let info = MEMORY_PRIORITY_INFORMATION { MemoryPriority: 5 };
        // SAFETY: `info` outlives the call.
        let ok = unsafe { SetProcessInformation(me, ProcessMemoryPriority, (&raw const info).cast(), size_of_val(&info) as u32) } != 0;
        tracing::info!(target: TARGET, ok, "thread plan: process memory priority 5 (VICTORY_MEMORY_PRIORITY=1)");
    }
    let ws = number("VICTORY_WORKING_SET_MB") as usize;
    if ws > 0 {
        let (mut min, mut max) = (0usize, 0usize);
        // SAFETY: out-parameters of our own.
        let ok = unsafe {
            GetProcessWorkingSetSize(me, &mut min, &mut max);
            let want = ws << 20;
            SetProcessWorkingSetSize(me, want, max.max(want + (256 << 20))) != 0
        };
        tracing::info!(target: TARGET, ok, before_min_mb = min >> 20, before_max_mb = max >> 20, ws, "thread plan: minimum working set (VICTORY_WORKING_SET_MB)");
    }
    if std::env::var_os("VICTORY_TIMER_NT").is_some_and(|v| v == "1") {
        timer_nt();
    }
    if mmcss_mode() != 0 {
        let ok = win::join_mmcss(mmcss_mode());
        tracing::info!(target: TARGET, ok, mode = mmcss_mode(), "thread plan: MMCSS joined by the main thread (VICTORY_MMCSS)");
    }
    if victory_loader::loop9h::throttle_off() {
        victory_loader::loop9h::opt_out_here();
        let (ok, failed) = victory_loader::loop9h::counts();
        tracing::info!(target: TARGET, ok, failed, "thread plan: per-thread power-throttling opt-out on (VICTORY_THREAD_THROTTLE_OFF)");
    }
    if plan_on() {
        tracing::info!(
            target: TARGET,
            "thread plan: startup: {cpus} processors, process mask {system:#x}; VICTORY_AFFINITY={} VICTORY_PRIORITY_BOOST={} VICTORY_MMCSS={}; the title's threads are listed as they call SetThreadAffinityMask / SetThreadIdealProcessor / SetThreadPriority",
            affinity_mode(),
            boost_mode(),
            mmcss_mode()
        );
    }
}

/// `NtSetTimerResolution` to the finest resolution the system offers.
#[cfg(windows)]
fn timer_nt() {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    // SAFETY: ntdll is always loaded; the signatures are the documented ones.
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        let query = GetProcAddress(ntdll, c"NtQueryTimerResolution".as_ptr().cast());
        let set = GetProcAddress(ntdll, c"NtSetTimerResolution".as_ptr().cast());
        let (Some(query), Some(set)) = (query, set) else {
            tracing::info!(target: TARGET, "thread plan: NtSetTimerResolution not found");
            return;
        };
        let query: unsafe extern "system" fn(*mut u32, *mut u32, *mut u32) -> i32 = std::mem::transmute(query);
        let set: unsafe extern "system" fn(u32, u8, *mut u32) -> i32 = std::mem::transmute(set);
        let (mut coarsest, mut finest, mut current) = (0u32, 0u32, 0u32);
        query(&mut coarsest, &mut finest, &mut current);
        let mut now = 0u32;
        let status = set(finest, 1, &mut now);
        tracing::info!(target: TARGET, status, current_100ns = current, finest_100ns = finest, now_100ns = now, "thread plan: NtSetTimerResolution (VICTORY_TIMER_NT=1)");
    }
}

#[cfg(not(windows))]
pub fn apply_process() {}

#[cfg(test)]
mod tests {
    use super::*;

    const SIX: usize = 0b11_1111;

    #[test]
    fn mode_zero_changes_nothing() {
        assert_eq!(remap_mask(0xC0, SIX, 0), 0xC0);
        assert_eq!(remap_ideal(7, 6, 0), Some(7));
    }

    #[test]
    fn clip_keeps_existing_cores_and_never_empties() {
        assert_eq!(remap_mask(0xC3, SIX, 1), 0b11);
        assert_eq!(remap_mask(0xC0, SIX, 1), SIX);
        assert_eq!(remap_mask(0xFF, SIX, 1), SIX);
        assert_eq!(remap_mask(0b100, SIX, 1), 0b100);
    }

    #[test]
    fn widen_unpins_narrow_masks_only() {
        assert_eq!(remap_mask(0b100, SIX, 2), SIX);
        assert_eq!(remap_mask(0b11, SIX, 2), SIX);
        assert_eq!(remap_mask(0b111, SIX, 2), 0b111);
        assert_eq!(remap_mask(0xE7, SIX, 2), 0b100111);
    }

    #[test]
    fn ignore_gives_all_cores_and_no_ideal() {
        assert_eq!(remap_mask(0b1, SIX, 3), SIX);
        assert_eq!(remap_ideal(3, 6, 3), None);
    }

    #[test]
    fn ideal_folds_missing_cores() {
        assert_eq!(remap_ideal(7, 6, 1), Some(1));
        assert_eq!(remap_ideal(5, 6, 2), Some(5));
        assert_eq!(remap_ideal(64, 6, 1), Some(64));
    }

    fn pinned(tid: u32, mask: usize) -> Entry {
        Entry { tid, asked_mask: Some(mask), applied_mask: Some(mask), ..Entry::default() }
    }

    #[test]
    fn several_threads_on_one_core_are_reported() {
        let entries = [pinned(1, 0b10), pinned(2, 0b10), pinned(3, 0b10), pinned(4, 0b1000)];
        let load = core_load(&entries, 6, SIX);
        assert_eq!(load[1], (3, 3));
        assert_eq!(load[3], (1, 1));
        let text = summary(&entries, 6, SIX);
        assert!(text.contains("core 1 has 3 threads pinned"), "{text}");
        assert!(!summary(&entries[3..], 6, SIX).contains("pinned to it alone"));
    }

    #[test]
    fn a_refused_call_counts_as_all_cores() {
        let refused = Entry { tid: 9, asked_mask: Some(0xC0), applied_mask: Some(SIX), mask_failed: true, ..Entry::default() };
        let load = core_load(&[refused], 6, SIX);
        assert!(load.iter().all(|&(p, a)| p == 0 && a == 1));
        assert!(summary(&[Entry { mask_failed: true, ..pinned(1, 0xC0) }], 6, SIX).contains("1 affinity calls refused"));
    }
}
