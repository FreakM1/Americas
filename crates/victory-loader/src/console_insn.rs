//! Instructions the console's CPU (Zen 2) has and an Intel PC's lacks, emulated: the title's
//! code raises STATUS_ILLEGAL_INSTRUCTION on them (the title zeroes memory with a `clzero` loop at
//! its first frames), and the vectored handler steps over them here.
//!
//! Ported from XCL (github.com/ivall/xcl, GPL-2.0-only): `insn.rs` (decoder, as
//! `console_insn_decode.rs`, unchanged) and `eh.rs` `emulate_console_only`.

#[path = "console_insn_decode.rs"]
mod decode;

use decode::ConsoleOnly;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

const CONTINUE_EXECUTION: i32 = -1;

/// Whether what Windows said about memory is remembered per thread (the regions it found
/// writable, the code bytes it found readable) and not asked again at every emulated
/// instruction. A query walks the pages of the region it answers for: asked from outside, it
/// took 2-9 ms in the title's heaps of 0.6-2.2 GB and 89 ms in its 6.2 GB page pool (run 30),
/// and the title zeroes blocks of them with `clzero` loops all through a frame: six of its
/// threads spent 25-78 % of their time inside that query (runs 29 and 30), about 27 s of
/// processor time in Windows per 9 s frame. On by default; `VICTORY_CLZERO_ASK=1` asks every
/// time, as before.
fn remembers() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CLZERO_ASK").is_none_or(|v| v != "1"))
}

/// Answers a remembered region gives before Windows is asked about it again: one freed or
/// protected meanwhile is forgotten then.
const ANSWERS: u32 = 4096;

thread_local! {
    /// The regions Windows last said are committed and writable (start, end), newest first,
    /// and the answers they gave since they were emptied.
    static WRITABLE: Cell<([(usize, usize); 4], u32)> = const { Cell::new(([(0, 0); 4], 0)) };
    /// Faulting addresses and the code bytes found readable there, newest first.
    static CODE: Cell<[(usize, usize); 8]> = const { Cell::new([(0, 0); 8]) };
}

/// Instructions emulated, the times Windows was asked about memory for them, and the bytes
/// `clzero` loops zeroed, since the start.
static EMULATED: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);
static ZEROED: AtomicU64 = AtomicU64::new(0);

/// Whether `monitorx` and `mwaitx` are replaced in the title's code the first time they fault
/// (`monitorx` by a 3-byte no-op, `mwaitx` by `pause` and a no-op), so that they never fault
/// again. Emulated, each pass of such a wait loop is two trips into Windows and back, through
/// every vectored handler, and no lighter a wait for it: the emulation does no more than
/// `pause` either, and the loop looks at its value again after it. On by default;
/// `VICTORY_PATCH_WAITS=0` emulates each time, as before.
fn patches_waits() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_WAITS").is_none_or(|v| v != "0"))
}

/// `VICTORY_WAIT_BACKOFF` (off by default): how the title's `mwaitx` wait loops wait on a PC.
/// The patch above turns each `mwaitx` into a bare `pause`, so a title thread that waits for
/// work (a lock, a job queue; the title was written for eight cores of the console, where
/// `mwaitx` sleeps the core) spins at full speed, and on six cores such threads take the
/// cores of the ones that have work. With `1` the `mwaitx` is not patched but emulated
/// each time, and a thread that goes on waiting gives its core up: `pause`, then
/// `SwitchToThread` (a ready thread of ours or the title's runs meanwhile). With `2`, after
/// about two milliseconds of waiting in a row, it also sleeps 100 us at a time. A wait
/// loop looks at its value again after each, so a wake-up is late by the sleep at most.
/// 0: the patch (the default).
fn wait_backoff() -> u32 {
    static LEVEL: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| std::env::var("VICTORY_WAIT_BACKOFF").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

thread_local! {
    /// When this thread last waited (nanoseconds since [`back_off`]'s first call) and how
    /// many waits in a row it has made.
    static WAITED: Cell<(u64, u32)> = const { Cell::new((0, 0)) };
}

/// One wait of an `mwaitx` loop, as [`wait_backoff`] says.
fn back_off() {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64;
    let (last, n) = WAITED.with(Cell::get);
    // Another wait within 100 us of the last is the same loop going on.
    let n = if now.saturating_sub(last) > 100_000 { 0 } else { n.saturating_add(1) };
    WAITED.with(|w| w.set((now, n)));
    if n < 16 {
        std::hint::spin_loop();
    } else if n < 4000 || wait_backoff() < 2 {
        std::thread::yield_now();
    } else {
        std::thread::sleep(std::time::Duration::from_micros(100));
    }
}

/// `VICTORY_MWAITX_SLEEP=1` (off by default; from the soldsawn 8GB fork): a `mwaitx` whose wait
/// has spun past [`spin_us`] sleeps in `WaitOnAddress` on the 8 bytes the last `monitorx` named,
/// until they move, a wake comes or 1 ms goes by. The title's fence waits loop on the pair
/// about 140,000 times a second a thread, every pass an exception and a whole core kept
/// busy: with the loops asleep, the six cores go to the threads that have work. The fence side
/// wakes the address when it sets a value (`victory_gpu::fence::set` calls `WakeByAddressAll`
/// always); a writer that wakes nobody (a job queue) is seen within 1 ms at the latest. With
/// it, neither `monitorx` nor `mwaitx` is patched (they must fault to be seen); it goes before
/// `VICTORY_WAIT_BACKOFF` for the waits it sleeps.
fn sleeps() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_MWAITX_SLEEP").is_some_and(|v| v == "1"))
}

/// Microseconds a wait spins as before until it sleeps (`VICTORY_MWAITX_SPIN_US`, 50).
fn spin_us() -> u64 {
    static US: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *US.get_or_init(|| std::env::var("VICTORY_MWAITX_SPIN_US").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(50))
}

thread_local! {
    /// The address this thread's last `monitorx` named.
    static MONITOR: Cell<usize> = const { Cell::new(0) };
    /// The address this thread last found readable for [`sleep_on_monitor`].
    static WATCHED: Cell<usize> = const { Cell::new(0) };
    /// When the wait going on began and when its last `mwaitx` was (nanoseconds since the
    /// first call).
    static SPAN: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// `VICTORY_MWAITX_PATIENT=1` (off by default; needs `VICTORY_MWAITX_SLEEP=1`): three changes
/// to how a sleeping `mwaitx` loop goes on. (1) A wait that slept goes on as the same wait
/// when the loop comes back (without it, the 1 ms asleep is more than the 100 us that tell a
/// new wait from the old one, so every wake started a new 50 us of spinning: about 5 percent
/// of a core a loop even when nothing moves). (2) Sleeps that end with the 8 bytes unmoved
/// double, from 1 ms up to [`max_ms`]; a move or a wake starts again at 1 ms. (3) A monitored
/// address that is not 8-aligned sleeps on the aligned 8 bytes around it (the title's flags
/// are 1, 2, 4 or 8 bytes, naturally aligned; without it, such a wait spins as before).
/// Risk: a writer that wakes nobody is seen up to [`max_ms`] late.
fn patient() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_MWAITX_PATIENT").is_some_and(|v| v == "1"))
}

/// Longest sleep of a patient wait, in milliseconds (`VICTORY_MWAITX_MAX_MS`, 4; 1..=16).
fn max_ms() -> u32 {
    static MS: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MS.get_or_init(|| std::env::var("VICTORY_MWAITX_MAX_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(4).clamp(1, 16))
}

/// The sleep after one that took `ms` and found the 8 bytes `moved` or not.
fn next_timeout(ms: u32, moved: bool, max: u32) -> u32 {
    if moved { 1 } else { ms.saturating_mul(2).clamp(1, max.max(1)) }
}

/// The 8 bytes to sleep on for a monitored `address`: itself when aligned, the aligned
/// quadword around it when `align` (a monitor names a line; the flag is inside it).
fn watched_word(address: usize, align: bool) -> Option<usize> {
    if address == 0 {
        None
    } else if address.is_multiple_of(8) {
        Some(address)
    } else {
        align.then_some(address & !7)
    }
}

thread_local! {
    /// The sleep the next `mwaitx` of the wait going on makes, in milliseconds.
    static TIMEOUT: Cell<u32> = const { Cell::new(1) };
}

/// Sleeps on the 8 bytes at `word` for at most `ms` milliseconds, unless they differ from
/// what they are now; whether they moved (or a wake came) by the time it returns. The caller
/// has found them readable.
fn sleep_on(word: usize, ms: u32) -> bool {
    use windows_sys::Win32::System::Threading::WaitOnAddress;
    let word = word as *const u64;
    // SAFETY: 8 readable, aligned bytes (the caller).
    let seen = unsafe { std::ptr::read_volatile(word) };
    // SAFETY: both pointers are to 8 readable bytes; Windows compares and sleeps.
    unsafe { WaitOnAddress(word.cast(), (&raw const seen).cast(), 8, ms) };
    // SAFETY: as above.
    unsafe { std::ptr::read_volatile(word) != seen }
}

/// The rest of a `mwaitx` whose wait has spun past [`spin_us`]: asleep until the 8 bytes at
/// the monitored address move, a wake comes or 1 ms goes by (more with [`patient`]). False: not
/// slept (the wait is young, or the address is not one to sleep on), the caller waits as before.
/// shortcut: an address found readable once is not asked about again for this thread: the
/// title reads it itself around every `mwaitx` of its loop, so one freed meanwhile faults in
/// the title's own read first.
fn sleep_on_monitor() -> bool {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64;
    let (begin, last) = SPAN.with(Cell::get);
    // Another wait within 100 us of the last is the same loop going on.
    let fresh = now.saturating_sub(last) > 100_000;
    let begin = if fresh { now } else { begin };
    SPAN.with(|s| s.set((begin, now)));
    if fresh {
        TIMEOUT.with(|t| t.set(1));
    }
    let monitored = MONITOR.with(Cell::get);
    if now.saturating_sub(begin) < spin_us() * 1000 {
        stats::not_slept(stats::YOUNG);
        return false;
    }
    let Some(address) = watched_word(monitored, patient()) else {
        stats::not_slept(if monitored == 0 { stats::NO_MONITOR } else { stats::UNALIGNED });
        return false;
    };
    if WATCHED.with(Cell::get) != address {
        if !readable(address, 8) {
            stats::not_slept(stats::UNREADABLE);
            return false;
        }
        WATCHED.with(|w| w.set(address));
    }
    let ms = if patient() { TIMEOUT.with(Cell::get) } else { 1 };
    let began = std::time::Instant::now();
    let moved = sleep_on(address, ms);
    stats::slept(began.elapsed().as_nanos() as u64);
    if patient() {
        TIMEOUT.with(|t| t.set(next_timeout(ms, moved, max_ms())));
        // The wait goes on after the sleep: the loop's next pass is not a new wait.
        let after = START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64;
        SPAN.with(|s| s.set((begin, after)));
    }
    true
}

/// What replaces the 3 bytes of a wait instruction.
fn wait_patch(what: ConsoleOnly) -> Option<[u8; 3]> {
    if sleeps() {
        // (Left as instructions that fault: [`sleep_on_monitor`] needs to see them.)
        return None;
    }
    match what {
        ConsoleOnly::Monitorx => Some([0x0f, 0x1f, 0x00]),
        // (With the back-off the wait stays an instruction that faults.)
        ConsoleOnly::Mwaitx if wait_backoff() > 0 => None,
        ConsoleOnly::Mwaitx => Some([0xf3, 0x90, 0x90]),
        _ => None,
    }
}

/// The three bytes that take the place of `rdpru` (`0f 01 fd`): `rdtsc` and a nop.
const RDTSC_PATCH: [u8; 3] = [0x0f, 0x31, 0x90];

/// `VICTORY_RDPRU_INLINE=1` (off by default; loop 8c): `rdpru` (MPERF, APERF) is answered with
/// the time-stamp counter instead of the performance counter, and the instruction is replaced
/// in place by `rdtsc` the first time it faults with `ecx` 0 or 1, so a site that reads it in a
/// loop stops taking an exception each time. Experimental: a site that later runs with another
/// `ecx` reads the counter where the real instruction gave 0, and the counter's rate is the
/// processor's, not the 10 MHz of the performance counter.
fn rdpru_inline() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_RDPRU_INLINE").is_some_and(|v| v == "1"))
}

/// Whether `code` begins with exactly `rdpru`.
fn rdpru_patch(code: &[u8]) -> bool {
    code.get(..3) == Some(&[0x0f, 0x01, 0xfd])
}

/// Whether a `clzero` loop ([`ConsoleOnly::ClzeroLoop`]) is replaced the first time it faults
/// by a jump to the same loop with plain stores ([`clzero_stub`]). Run cpu-5 (the dorm): 25,000
/// exceptions a second, 2,100 a frame, at five such loops of one function of the title, for
/// some kilobytes each; ten times what the wait instructions raised. On by default;
/// `VICTORY_PATCH_CLZERO=0` emulates each time, as before.
fn patches_clzero() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_CLZERO").is_none_or(|v| v != "0"))
}

/// `jmp rel32` at `at` to `to`, if it reaches.
pub(crate) fn jump(at: usize, to: usize) -> Option<[u8; 5]> {
    let rel = i32::try_from(to as i64 - (at as i64 + 5)).ok()?;
    let [a, b, c, d] = rel.to_le_bytes();
    Some([0xe9, a, b, c, d])
}

/// The `clzero` loop of 12 bytes at `at` with plain stores, as code at `stub`: every register
/// and the flags come out as the loop leaves them. `cmp` is its `cmp rax, reg` (3 bytes, the
/// register not `rax`), `None` for another form. (The scratch register is saved on the stack
/// and back before the compare, whose register it may be.)
fn clzero_stub(at: usize, stub: usize, cmp: [u8; 3]) -> Option<Vec<u8>> {
    if !matches!(cmp[0], 0x48 | 0x4c) || cmp[1] != 0x39 || cmp[2] & 0xc7 != 0xc0 || (cmp[0] == 0x48 && cmp[2] == 0xc0) {
        return None;
    }
    let mut code = vec![
        0x51, // push rcx
        0x48, 0x89, 0xc1, // mov rcx, rax
        0x48, 0x83, 0xe1, 0xc0, // and rcx, -64
    ];
    for k in 0..8 {
        code.extend([0x48, 0xc7, 0x41, k * 8, 0, 0, 0, 0]); // mov qword [rcx + 8k], 0
    }
    code.push(0x59); // pop rcx
    code.extend([0x48, 0x83, 0xc0, 0x40]); // add rax, 0x40
    code.extend(cmp);
    let back = -(code.len() as i64 + 2);
    code.extend([0x72, i8::try_from(back).ok()? as u8]); // jb the start
    let end = stub + code.len();
    code.extend(jump(end, at + 12)?);
    Some(code)
}

/// Room for [`clzero_stub`]s near the title's code: where it is and the bytes used.
static STUBS: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);
pub(crate) const STUBS_LEN: usize = 64 << 10;

/// Memory for code within reach of a `jmp rel32` at `at`.
pub(crate) fn near(at: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
    let at = at & !0xffff;
    (0x10_0000..0x7000_0000).step_by(0x10_0000).flat_map(|d| [at.checked_sub(d), at.checked_add(d)]).flatten().find_map(|place| {
        // SAFETY: reserves free memory at that address or fails.
        let got = unsafe { VirtualAlloc(place as *const _, STUBS_LEN, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as usize;
        (got != 0).then_some(got)
    })
}

/// Replaces the `clzero` loop at `at`, whose 12 bytes are `code`: whether it did.
///
/// No thread is ever inside the loop's other instructions (the emulation does the whole loop
/// in one), so the five bytes of the jump may take the place of two of them.
///
/// # Safety
/// `at` is in the title's code, which stays mapped.
unsafe fn patch_clzero(at: usize, code: &[u8]) -> bool {
    let &[a, b, c, d, e, _, _, x, y, z, 0x72, 0xf4] = code else {
        return false;
    };
    let mut stubs = STUBS.lock().unwrap_or_else(|e| e.into_inner());
    if stubs.is_none() {
        *stubs = near(at).map(|place| (place, 0));
    }
    let Some((place, used)) = stubs.as_mut() else {
        return false;
    };
    let stub = *place + *used;
    let (Some(body), Some(jump)) = (clzero_stub(at, stub, [x, y, z]), jump(at, stub)) else {
        return false;
    };
    if *used + body.len() > STUBS_LEN || (at & 15) + 5 > 16 {
        return false;
    }
    // SAFETY: inside the memory made for it, which nothing runs yet; then the title's code.
    unsafe {
        std::ptr::copy_nonoverlapping(body.as_ptr(), stub as *mut u8, body.len());
        *used += body.len().next_multiple_of(16);
        patch(at, [a, b, c, d, e], jump)
    }
}

/// [`patch`] for 4 to 8 bytes.
///
/// # Safety
/// As [`patch`].
unsafe fn patch_long(at: usize, was: &[u8], new: &[u8]) -> bool {
    macro_rules! n {
        ($($n:literal)*) => {
            match was.len() {
                $($n => match (<[u8; $n]>::try_from(was), <[u8; $n]>::try_from(new)) {
                    // SAFETY: from this function's own.
                    (Ok(w), Ok(p)) => unsafe { patch(at, w, p) },
                    _ => false,
                },)*
                _ => false,
            }
        };
    }
    n!(4 5 6 7 8)
}

/// The aligned 16 bytes `word` around address `at` with the bytes at `at` replaced; `None`
/// where they do not all lie in those 16. (16 and not 8: the title's busiest one lies over the
/// end of its 8 and took 28,000 exceptions a second, run cpu-6.)
fn with_patch(word: u128, at: usize, patch: &[u8]) -> Option<u128> {
    let offset = at & 15;
    if offset + patch.len() > 16 {
        return None;
    }
    let mut bytes = word.to_le_bytes();
    bytes[offset..offset + patch.len()].copy_from_slice(patch);
    Some(u128::from_le_bytes(bytes))
}

/// One thread at a time changes code: a second one would take the first one's loosened
/// protection for the page's own.
static PATCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Replaces the bytes at `at`, which are `was`, by `patch`, in one store that other threads
/// see whole: whether they are replaced now (not where they cross 16 aligned bytes, or the page
/// cannot be written).
///
/// # Safety
/// `at` is in code that stays mapped, and `patch` does for it what `was` does.
unsafe fn patch<const N: usize>(at: usize, was: [u8; N], patch: [u8; N]) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if (at & 15) + N > 16 || !std::is_x86_feature_detected!("cmpxchg16b") {
        return false;
    }
    let _one = PATCHING.lock().unwrap_or_else(|e| e.into_inner());
    let word = (at & !15) as *mut u128;
    let here = (at & 15)..(at & 15) + N;
    let mut old = 0u32;
    // SAFETY: the aligned 16 bytes around the instruction lie in one page of mapped code, made
    // writable for the store and put back; the processor has the instruction (asked above).
    unsafe {
        if VirtualProtect(word.cast(), 16, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        // What is there (zeros are replaced by zeros).
        let mut now = std::arch::x86_64::cmpxchg16b(word, 0, 0, SeqCst, SeqCst);
        let done = loop {
            let bytes = &now.to_le_bytes()[here.clone()];
            if bytes == patch {
                // (Another thread's fault at the same place: done already.)
                break true;
            }
            let Some(new) = (bytes == was).then(|| with_patch(now, at, &patch)).flatten() else {
                break false;
            };
            let there = std::arch::x86_64::cmpxchg16b(word, now, new, SeqCst, SeqCst);
            if there == now {
                break true;
            }
            now = there;
        };
        VirtualProtect(word.cast(), 16, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), word.cast(), 16);
        done
    }
}

/// Diagnostics: how often each place in the title's code raises one of these exceptions, the
/// busiest logged every five seconds.
#[cfg(feature = "diagnostics")]
mod sites {
    use super::{AtomicU64, Relaxed};
    use std::sync::atomic::AtomicUsize;

    /// Address, what is there (an index into [`NAMES`]), exceptions since the last line.
    static SITES: [(AtomicUsize, AtomicUsize, AtomicU64); 512] =
        [const { (AtomicUsize::new(0), AtomicUsize::new(0), AtomicU64::new(0)) }; 512];
    const NAMES: [&str; 8] = ["other", "clwb", "monitorx", "mwaitx", "clzero", "clzero loop", "rdpru", "extrq/insertq"];
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    static PATCHED: AtomicU64 = AtomicU64::new(0);

    pub(super) fn patched() {
        PATCHED.fetch_add(1, Relaxed);
    }

    pub(super) fn count(at: usize, what: super::ConsoleOnly) {
        use super::ConsoleOnly as C;
        let kind = match what {
            C::Clwb => 1,
            C::Monitorx => 2,
            C::Mwaitx => 3,
            C::Clzero => 4,
            C::ClzeroLoop { .. } => 5,
            C::Rdpru => 6,
            C::Extrq { .. } | C::Insertq { .. } => 7,
            _ => 0,
        };
        let mut i = (at ^ at >> 9) % SITES.len();
        for _ in 0..8 {
            let s = &SITES[i];
            let there = s.0.compare_exchange(0, at, Relaxed, Relaxed).unwrap_or_else(|there| there);
            if there == 0 || there == at {
                s.1.store(kind, Relaxed);
                s.2.fetch_add(1, Relaxed);
                break;
            }
            i = (i + 1) % SITES.len();
        }
        // Now and then: is a line due? Never waited for.
        if let Ok(mut last) = LAST.try_lock() {
            let since = *last.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_secs() >= 5 {
                let s = since.elapsed().as_secs_f64();
                *last = Some(std::time::Instant::now());
                drop(last);
                line(s);
            }
        }
    }

    fn line(seconds: f64) {
        let mut all: Vec<(u64, usize, usize)> =
            SITES.iter().map(|s| (s.2.swap(0, Relaxed), s.0.load(Relaxed), s.1.load(Relaxed))).filter(|s| s.0 > 0).collect();
        all.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
        let mut kinds = [0u64; NAMES.len()];
        for s in &all {
            kinds[s.2] += s.0;
        }
        let kinds: Vec<String> = NAMES
            .iter()
            .zip(kinds)
            .filter(|(_, n)| *n > 0)
            .map(|(name, n)| format!("{name} {:.0}", n as f64 / seconds))
            .collect();
        let top: Vec<String> =
            all.iter().take(8).map(|s| format!("{:#x} {} {:.0}", s.1, NAMES[s.2], s.0 as f64 / seconds)).collect();
        tracing::info!(
            "console CPU instructions that fault, a second: {}; places replaced so far: {}; the busiest places: {}",
            kinds.join(", "),
            PATCHED.load(Relaxed),
            top.join(", ")
        );
    }
}

/// Always-on cost counters of the emulated instructions (a few relaxed atomic adds and one clock
/// read per emulation, about 50 ns against the microseconds the exception itself takes): a
/// line every [`stats::EVERY_SECS`] seconds while anything is emulated, with, for each kind, the
/// calls a second, the processor time the handler took a second (the exception dispatch
/// before and after it is not in it: add about 2-5 us a call, from the loop 2 notes), the
/// microseconds a call took, and for `mwaitx` the part of that asleep in `WaitOnAddress`.
/// A wait that was replaced by the patch ([`patches_waits`]) never faults again and is not
/// counted here: for the title's spin, turn the patch off (`VICTORY_WAIT_BACKOFF=1` emulates
/// each wait, with a yield) and read the `mwaitx` rate, which is then the passes a second.
mod stats {
    use super::{AtomicU64, ConsoleOnly, Relaxed};
    use std::cell::Cell;

    pub(super) const EVERY_SECS: u64 = 2;
    const NAMES: [&str; 9] = ["clwb", "monitorx", "mwaitx", "clzero", "clzero loop", "rdpru", "rdpid", "extrq", "insertq"];
    const N: usize = NAMES.len();
    /// Reasons a `mwaitx` was not slept (`VICTORY_MWAITX_SLEEP=1`).
    pub(super) const YOUNG: usize = 0;
    pub(super) const NO_MONITOR: usize = 1;
    pub(super) const UNALIGNED: usize = 2;
    pub(super) const UNREADABLE: usize = 3;
    const REASONS: [&str; 4] = ["still spinning", "no monitorx before", "address not 8-aligned", "address unreadable"];

    static CALLS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
    static NS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
    static SLEEPS: AtomicU64 = AtomicU64::new(0);
    static SLEPT_NS: AtomicU64 = AtomicU64::new(0);
    static NOT_SLEPT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    static PATCHED_WAITS: AtomicU64 = AtomicU64::new(0);
    /// When the next line is due (nanoseconds since the first call), and the totals at the last.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static LAST: std::sync::Mutex<Option<Totals>> = std::sync::Mutex::new(None);
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

    #[derive(Clone, Copy)]
    struct Totals {
        calls: [u64; N],
        ns: [u64; N],
        sleeps: u64,
        slept: u64,
        not_slept: [u64; 4],
        at: u64,
    }

    thread_local! {
        /// The kind of the instruction this thread is emulating (`usize::MAX`: none yet).
        pub(super) static KIND: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    pub(super) fn kind_of(what: ConsoleOnly) -> usize {
        use ConsoleOnly as C;
        match what {
            C::Clwb => 0,
            C::Monitorx => 1,
            C::Mwaitx => 2,
            C::Clzero => 3,
            C::ClzeroLoop { .. } => 4,
            C::Rdpru => 5,
            C::Rdpid(_) => 6,
            C::Extrq { .. } => 7,
            C::Insertq { .. } => 8,
            C::Ud2 => usize::MAX,
        }
    }

    pub(super) fn not_slept(reason: usize) {
        NOT_SLEPT[reason].fetch_add(1, Relaxed);
    }

    pub(super) fn slept(ns: u64) {
        SLEEPS.fetch_add(1, Relaxed);
        SLEPT_NS.fetch_add(ns, Relaxed);
    }

    /// A wait instruction replaced in the title's code (it never faults again).
    pub(super) fn waits_patched() {
        PATCHED_WAITS.fetch_add(1, Relaxed);
    }

    fn totals(at: u64) -> Totals {
        let load = |a: &[AtomicU64; N]| std::array::from_fn(|i| a[i].load(Relaxed));
        Totals {
            calls: load(&CALLS),
            ns: load(&NS),
            sleeps: SLEEPS.load(Relaxed),
            slept: SLEPT_NS.load(Relaxed),
            not_slept: std::array::from_fn(|i| NOT_SLEPT[i].load(Relaxed)),
            at,
        }
    }

    pub(super) fn record(kind: usize, ns: u64) {
        CALLS[kind].fetch_add(1, Relaxed);
        NS[kind].fetch_add(ns, Relaxed);
        let now = START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64;
        let due = NEXT.load(Relaxed);
        if now >= due && NEXT.compare_exchange(due, now + EVERY_SECS * 1_000_000_000, Relaxed, Relaxed).is_ok() {
            // Only the one that won the due time prints; never waits for the lock.
            let Ok(mut last) = LAST.try_lock() else { return };
            let here = totals(now);
            if let Some(before) = *last {
                line(&before, &here);
            }
            *last = Some(here);
        }
    }

    fn line(a: &Totals, b: &Totals) {
        let secs = b.at.saturating_sub(a.at) as f64 / 1e9;
        if secs <= 0.0 {
            return;
        }
        let parts: Vec<String> = (0..N)
            .filter_map(|i| {
                let calls = b.calls[i] - a.calls[i];
                (calls > 0).then(|| {
                    let ns = b.ns[i] - a.ns[i];
                    format!("{} {:.0}/s {:.1} ms/s {:.2} us each", NAMES[i], calls as f64 / secs, ns as f64 / 1e6 / secs, ns as f64 / 1e3 / calls as f64)
                })
            })
            .collect();
        if parts.is_empty() {
            return;
        }
        let why: Vec<String> = (0..4)
            .filter(|&i| b.not_slept[i] > a.not_slept[i])
            .map(|i| format!("{} {:.0}/s", REASONS[i], (b.not_slept[i] - a.not_slept[i]) as f64 / secs))
            .collect();
        tracing::info!(
            "console CPU instructions emulated (handler time only, exception dispatch not included), per second over {secs:.1} s: {}; mwaitx slept {:.0}/s for {:.1} ms/s{}{}; waits patched so far {}",
            parts.join(", "),
            (b.sleeps - a.sleeps) as f64 / secs,
            (b.slept - a.slept) as f64 / 1e6 / secs,
            if why.is_empty() { "" } else { "; not slept: " },
            why.join(", "),
            PATCHED_WAITS.load(Relaxed)
        );
    }
}

fn readable(va: usize, bytes: usize) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let found = unsafe { VirtualQuery(va as *const _, &mut m, size_of_val(&m)) } != 0;
    ASKED.fetch_add(1, Relaxed);
    found && m.State == MEM_COMMIT && m.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 && m.BaseAddress as usize + m.RegionSize >= va + bytes
}

fn writable(va: usize, bytes: usize) -> bool {
    writable_to(va, va + bytes) == Some(va + bytes)
}

/// Where the committed, writable memory that `va` lies in ends, at most `end`; None if `va`
/// is not in such memory. A region found is remembered ([`remembers`]).
/// shortcut: a remembered region that was freed or protected since is written all the same
/// for up to [`ANSWERS`] answers: the write then faults inside the handler, which the guard
/// on view memory opens as it does any write, and which is a crash otherwise (as the
/// unchecked single-line emulation behind this one already is).
fn writable_to(va: usize, end: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualQuery};
    let remember = remembers();
    if remember {
        let (regions, answers) = WRITABLE.with(Cell::get);
        if let Some(&(_, to)) = regions.iter().find(|&&(from, to)| from <= va && va < to) {
            let next = if answers >= ANSWERS { ([(0, 0); 4], 0) } else { (regions, answers + 1) };
            WRITABLE.with(|w| w.set(next));
            return Some(to.min(end));
        }
    }
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let found = unsafe { VirtualQuery(va as *const _, &mut m, size_of_val(&m)) } != 0;
    ASKED.fetch_add(1, Relaxed);
    if !found || m.State != MEM_COMMIT || m.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE) == 0 {
        return None;
    }
    let (from, to) = (m.BaseAddress as usize, m.BaseAddress as usize + m.RegionSize);
    if remember {
        WRITABLE.with(|w| {
            let (mut regions, answers) = w.get();
            regions.rotate_right(1);
            regions[0] = (from, to);
            w.set((regions, answers));
        });
    }
    Some(to.min(end))
}

/// An illegal instruction at `ctx.Rip`: a console-only one is emulated and stepped over
/// (`CONTINUE_EXECUTION`); anything else returns 0 (the crash report and the title's handlers
/// see it).
///
/// # Safety
/// `ctx` is the faulting thread's context, from the exception being dispatched.
pub(crate) unsafe fn emulate(ctx: &mut CONTEXT) -> i32 {
    let began = std::time::Instant::now();
    stats::KIND.with(|k| k.set(usize::MAX));
    // SAFETY: as this function's own.
    let r = unsafe { emulate_one(ctx) };
    let kind = stats::KIND.with(Cell::get);
    if r != 0 && kind != usize::MAX {
        stats::record(kind, began.elapsed().as_nanos() as u64);
    }
    r
}

/// [`emulate`] without the counting.
///
/// # Safety
/// As [`emulate`].
unsafe fn emulate_one(ctx: &mut CONTEXT) -> i32 {
    let rip = ctx.Rip as usize;
    // The same few instructions fault again and again: their bytes are asked about once.
    let known = if remembers() { CODE.with(Cell::get) } else { [(0, 0); 8] };
    let n = match known.iter().find(|&&(at, n)| at == rip && n > 0) {
        Some(&(_, n)) => n,
        None => {
            if !readable(rip, 1) {
                return 0;
            }
            let n = (1..=16).rev().find(|&n| readable(rip, n)).unwrap_or(0);
            if remembers() {
                let mut known = known;
                known.rotate_right(1);
                known[0] = (rip, n);
                CODE.with(|c| c.set(known));
            }
            n
        }
    };
    // SAFETY: `n` bytes at `rip` are readable.
    let code = unsafe { std::slice::from_raw_parts(rip as *const u8, n) };
    let Some((what, len)) = decode::decode(code) else { return 0 };
    // Once for each kind (loop 8h: one atomic bit, no global lock on this path).
    if what != ConsoleOnly::Ud2 && crate::loop8h::first_of_kind(stats::kind_of(what)) {
        tracing::warn!(instruction = ?what, at = format_args!("{rip:#x}"), "a console CPU instruction this CPU lacks: emulated (logged once)");
    }
    stats::KIND.with(|k| k.set(stats::kind_of(what)));
    #[cfg(feature = "diagnostics")]
    if what != ConsoleOnly::Ud2 {
        sites::count(rip, what);
    }
    match what {
        ConsoleOnly::Ud2 => return 0,
        ConsoleOnly::Clwb => {
            // nothing to write back on the PC: patched to NOPs, no exception next time
            use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
            let mut old = 0u32;
            let _one = PATCHING.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: the instruction's own bytes, made writable for the patch and restored.
            unsafe {
                if VirtualProtect(rip as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
                    std::slice::from_raw_parts_mut(rip as *mut u8, len).fill(0x90);
                    VirtualProtect(rip as *const _, len, old, &mut old);
                }
            }
        }
        ConsoleOnly::Monitorx | ConsoleOnly::Mwaitx => {
            // Without a prefix, so 3 bytes: replaced, the next pass does not fault.
            if len == 3
                && patches_waits()
                && let Some(new) = wait_patch(what)
                // SAFETY: the title's code, where the instruction just faulted; both
                // replacements are waits that wait for nothing, as the emulation is.
                && unsafe { patch(rip, [code[0], code[1], code[2]], new) }
            {
                stats::waits_patched();
                #[cfg(feature = "diagnostics")]
                sites::patched();
            } else if len > 3
                && crate::loop8h::long_waits()
                && patches_waits()
                && wait_patch(what).is_some()
            {
                // Prefixed forms (loop 8h, VICTORY_PATCH_WAITS_LONG=1).
                let kind = if what == ConsoleOnly::Monitorx { crate::loop8h::Kind::Monitorx } else { crate::loop8h::Kind::Mwaitx };
                // SAFETY: as the three-byte patch above: waits that wait for nothing.
                let done = crate::loop8h::long_wait_patch(kind, len).is_some_and(|new| unsafe { patch_long(rip, &code[..len], &new) });
                crate::loop8h::note_long(done);
                if done {
                    stats::waits_patched();
                }
            }
            if what == ConsoleOnly::Monitorx {
                if sleeps() {
                    MONITOR.with(|m| m.set(ctx.Rax as usize));
                }
                std::hint::spin_loop();
            } else if what == ConsoleOnly::Mwaitx && sleeps() && sleep_on_monitor() {
                // slept on the monitored address
            } else if what == ConsoleOnly::Mwaitx && wait_backoff() > 0 {
                back_off();
            } else {
                std::hint::spin_loop();
            }
        }
        ConsoleOnly::Clzero => {
            // with an address-size prefix (0x67) the line is at EAX, zero-extended
            let a32 = code[..len - 3].contains(&0x67);
            let line = (if a32 { ctx.Rax & 0xFFFF_FFFF } else { ctx.Rax } as usize) & !63;
            if !writable(line, 64) {
                return 0; // the real instruction faults there too
            }
            // SAFETY: the 64-byte line is committed and writable.
            unsafe { std::ptr::write_bytes(line as *mut u8, 0, 64) };
        }
        ConsoleOnly::ClzeroLoop { end_reg } => {
            // the whole `clzero; add rax,40h; cmp rax,end; jb` loop at once
            // (and not again: the next time it is plain stores)
            if len == 12
                && patches_clzero()
                // SAFETY: the title's code, where the loop's first instruction just faulted.
                && unsafe { patch_clzero(rip, &code[..12]) }
            {
                #[cfg(feature = "diagnostics")]
                sites::patched();
            }
            let regs: [u64; 16] = [
                ctx.Rax, ctx.Rcx, ctx.Rdx, ctx.Rbx, ctx.Rsp, ctx.Rbp, ctx.Rsi, ctx.Rdi, ctx.R8, ctx.R9, ctx.R10, ctx.R11, ctx.R12, ctx.R13, ctx.R14, ctx.R15,
            ];
            let end = regs[end_reg as usize & 15] as usize;
            let start = ctx.Rax as usize;
            // A pass zeroes the whole line `rax` is in, wherever in it, and the test comes
            // after it: lines are zeroed past an `end` inside one, and one is for an `end`
            // not above the start. (The bytes from `start` to `end` were, `rax` came out as
            // `end`, and the flags stayed what they were.)
            const MOST: usize = (2 << 30) / 64;
            let wanted = if end > start { (end - start).div_ceil(64) } else { 1 };
            let passes = wanted.min(MOST);
            let first = start & !63;
            let Some(stop) = first.checked_add(passes * 64) else { return 0 };
            // Region by region: a block may lie across several (the title's pages are
            // mapped one view each), and one answer for all of it was a refusal, after
            // which every 64-byte line took an exception of its own.
            let mut at = first;
            while at < stop {
                let Some(to) = writable_to(at, stop) else { break };
                // SAFETY: committed and writable from `at` to `to`.
                unsafe { std::ptr::write_bytes(at as *mut u8, 0, to - at) };
                at = to;
            }
            let done = (at - first) / 64;
            if done == 0 {
                return 0;
            }
            ZEROED.fetch_add((done * 64) as u64, Relaxed);
            ctx.Rax = ctx.Rax.wrapping_add((done * 64) as u64);
            if done < wanted {
                // What follows is not writable (or the block is huge): the loop goes on
                // there (the same instruction again), where the real one faults too.
                return CONTINUE_EXECUTION;
            }
            ctx.EFlags = ctx.EFlags & !crate::crash::CMP_FLAGS | crate::crash::cmp_flags(ctx.Rax, end as u64);
        }
        ConsoleOnly::Rdpru => {
            let known = ctx.Rcx as u32 <= 1;
            let v = if rdpru_inline() {
                // The time-stamp counter, as the patched `rdtsc` gives it.
                // SAFETY: no preconditions.
                if known { unsafe { std::arch::x86_64::_rdtsc() } } else { 0 }
            } else {
                let mut v = 0i64;
                // SAFETY: a valid out pointer.
                unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut v) };
                if known { v as u64 } else { 0 }
            };
            if len == 3 && known && rdpru_inline() && rdpru_patch(code) {
                // SAFETY: the title's code, where the instruction just faulted; for counters 0
                // and 1 (`ecx`, as now) `rdtsc` leaves what `rdpru` does: edx:eax, the rest
                // of rax and rdx cleared, no flag changed, rcx kept.
                if unsafe { patch(rip, [code[0], code[1], code[2]], RDTSC_PATCH) } {
                    stats::waits_patched();
                }
            }
            ctx.Rax = v & 0xFFFF_FFFF;
            ctx.Rdx = v >> 32;
        }
        ConsoleOnly::Rdpid(r) => {
            // SAFETY: no preconditions.
            let cpu = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessorNumber() } as u64;
            let regs: [&mut u64; 16] = [
                &mut ctx.Rax, &mut ctx.Rcx, &mut ctx.Rdx, &mut ctx.Rbx, &mut ctx.Rsp, &mut ctx.Rbp, &mut ctx.Rsi, &mut ctx.Rdi, &mut ctx.R8, &mut ctx.R9, &mut ctx.R10, &mut ctx.R11, &mut ctx.R12, &mut ctx.R13,
                &mut ctx.R14, &mut ctx.R15,
            ];
            *regs[r as usize & 15] = cpu;
        }
        // the low quadword changes; the high one is zeroed, as a Zen 5 does
        ConsoleOnly::Extrq { dst, src, len, idx } => {
            // SAFETY: the context's XMM registers (CONTEXT_FLOATING_POINT is captured for exceptions).
            let x = unsafe { &mut ctx.Anonymous.FltSave.XmmRegisters };
            let (len, idx) = match src {
                Some(s) => {
                    let c = x[s as usize & 15].Low;
                    (c as u8, (c >> 8) as u8)
                }
                None => (len, idx),
            };
            let d = &mut x[dst as usize & 15];
            d.Low = decode::extrq(d.Low, len, idx);
            d.High = 0;
        }
        ConsoleOnly::Insertq { dst, src, reg, len, idx } => {
            // SAFETY: as above.
            let x = unsafe { &mut ctx.Anonymous.FltSave.XmmRegisters };
            let s = x[src as usize & 15];
            let (len, idx) = if reg { (s.High as u8, (s.High >> 8) as u8) } else { (len, idx) };
            let d = &mut x[dst as usize & 15];
            d.Low = decode::insertq(d.Low, s.Low, len, idx);
            d.High = 0;
        }
    }
    ctx.Rip += len as u64;
    // How often this runs at all (each one is an exception: a trip into Windows and back).
    let emulated = EMULATED.fetch_add(1, Relaxed) + 1;
    if emulated >= 1 << 16 && emulated.is_power_of_two() {
        tracing::info!(
            emulated,
            asked = ASKED.load(Relaxed),
            zeroed_mb = ZEROED.load(Relaxed) >> 20,
            "console CPU instructions emulated so far, the times Windows was asked about memory for them, and what clzero loops zeroed"
        );
    }
    CONTINUE_EXECUTION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdpru_is_replaced_by_rdtsc_and_a_nop_of_the_same_length() {
        assert!(rdpru_patch(&[0x0f, 0x01, 0xfd, 0x48]));
        assert!(!rdpru_patch(&[0x0f, 0x01, 0xfc]));
        assert!(!rdpru_patch(&[0x0f, 0x01]));
        assert_eq!(RDTSC_PATCH.len(), 3);
        assert!(!rdpru_inline());
    }

    #[test]
    fn wait_instructions_are_replaced_inside_sixteen_aligned_bytes() {
        let word = u128::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 0x0f, 0x01, 0xfb, 11, 12, 13, 14, 15, 16]);
        let new = with_patch(word, 0x1007, &[0xf3, 0x90, 0x90]).unwrap();
        assert_eq!(new.to_le_bytes(), [1, 2, 3, 4, 5, 6, 7, 0xf3, 0x90, 0x90, 11, 12, 13, 14, 15, 16]);
        assert!(with_patch(word, 0x100d, &[0; 3]).is_some());
        assert!(with_patch(word, 0x100e, &[0; 3]).is_none(), "crosses into the next sixteen");
    }

    #[test]
    fn patient_sleeps_double_up_to_the_cap_and_start_again_on_a_move() {
        let mut ms = 1;
        let mut seen = vec![];
        for _ in 0..6 {
            ms = next_timeout(ms, false, 4);
            seen.push(ms);
        }
        assert_eq!(seen, [2, 4, 4, 4, 4, 4]);
        assert_eq!(next_timeout(4, true, 4), 1);
        assert_eq!(next_timeout(1, false, 1), 1, "a cap of 1 is the old fixed sleep");
        assert_eq!(next_timeout(u32::MAX, false, 8), 8);
    }

    #[test]
    fn a_monitored_address_is_slept_on_aligned_only_if_asked() {
        assert_eq!(watched_word(0x1000, false), Some(0x1000));
        assert_eq!(watched_word(0x1004, false), None);
        assert_eq!(watched_word(0x1004, true), Some(0x1000));
        assert_eq!(watched_word(0x1007, true), Some(0x1000));
        assert_eq!(watched_word(0, true), None);
    }

    /// A sleep with nothing moving ends at its timeout and says unmoved; one whose word is
    /// written and woken ends at once and says moved.
    #[test]
    fn a_sleep_on_a_word_ends_when_it_moves() {
        use windows_sys::Win32::System::Threading::WakeByAddressAll;
        #[repr(align(8))]
        struct W(AtomicU64);
        let word = std::sync::Arc::new(W(AtomicU64::new(0)));
        let address = &word.0 as *const AtomicU64 as usize;
        let began = std::time::Instant::now();
        assert!(!sleep_on(address, 20), "nothing moved: the timeout ends it");
        assert!(began.elapsed().as_millis() >= 10);
        let writer = word.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            writer.0.store(1, Relaxed);
            // SAFETY: the word is alive for the call.
            unsafe { WakeByAddressAll((&raw const writer.0).cast()) };
        });
        let began = std::time::Instant::now();
        let moved = sleep_on(address, 5000);
        assert!(moved && began.elapsed().as_millis() < 3000, "woken by the write");
        t.join().unwrap();
    }

    /// `monitorx; mwaitx; ret` in a page of its own: each is replaced at its first fault,
    /// and the page is protected as before.
    #[test]
    fn a_wait_faults_once_and_the_page_keeps_its_protection() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualFree,
            VirtualProtect, VirtualQuery,
        };
        // SAFETY: memory of our own, read, written and run within its page.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).cast::<u8>();
            assert!(!page.is_null());
            let code = [0x0f, 0x01, 0xfa, 0x0f, 0x01, 0xfb, 0xc3];
            // The first over the end of its aligned eight bytes, as the title's is; and one
            // over the end of its sixteen (at 46), which is left alone.
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(6), code.len());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(46), code.len());
            let mut old = 0;
            assert_ne!(VirtualProtect(page.cast(), 4096, PAGE_EXECUTE_READ, &mut old), 0);
            let at = page as usize;
            let mut context: CONTEXT = std::mem::zeroed();
            for rip in [at + 6, at + 9, at + 46] {
                context.Rip = rip as u64;
                assert_eq!(emulate(&mut context), CONTINUE_EXECUTION);
                assert_eq!(context.Rip, rip as u64 + 3);
            }
            if patches_waits() {
                let now = std::slice::from_raw_parts(page.add(6), 7);
                assert_eq!(now, [0x0f, 0x1f, 0x00, 0xf3, 0x90, 0x90, 0xc3]);
                // They run now.
                let run: extern "system" fn() = std::mem::transmute(page.add(6));
                run();
                // A second thread that faulted at the same place meanwhile.
                assert!(patch(at + 6, [0x0f, 0x01, 0xfa], [0x0f, 0x1f, 0x00]));
                assert!(!patch(at + 46, [0x0f, 0x01, 0xfa], [0x0f, 0x1f, 0x00]), "crosses its sixteen bytes");
            }
            assert_eq!(std::slice::from_raw_parts(page.add(46), 3), [0x0f, 0x01, 0xfa]);
            let mut m: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            VirtualQuery(page.cast(), &mut m, size_of_val(&m));
            assert_eq!(m.Protect, PAGE_EXECUTE_READ);
            VirtualFree(page.cast(), 0, MEM_RELEASE);
        }
    }

    /// `clzero` loops run as plain stores: the lines they name are zero and no other byte,
    /// and the pointer, the scratch register and the flags come out as from the loop.
    #[test]
    fn a_clzero_loop_becomes_plain_stores() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};
        // Against rdx (rm rax, reg rdx) and against rcx, the scratch register.
        for (cmp, by) in [([0x48, 0x39, 0xd0], 2), ([0x48, 0x39, 0xc8], 1), ([0x4c, 0x39, 0xc0], 8)] {
            // SAFETY: memory of our own, written and run inside it.
            unsafe {
                let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
                assert_ne!(page, 0);
                // A function of (start, end): the start in rax, the end in its register, the
                // loop at 16, and what rax became.
                let mut head = vec![0x48, 0x89, 0xc8]; // mov rax, rcx
                match by {
                    1 => head.extend([0x48, 0x89, 0xd1]),  // mov rcx, rdx
                    8 => head.extend([0x49, 0x89, 0xd0]),  // mov r8, rdx
                    _ => {}
                }
                head.resize(16, 0x90);
                let mut code = head;
                code.extend([0x0f, 0x01, 0xfc, 0x48, 0x83, 0xc0, 0x40]);
                code.extend(cmp);
                code.extend([0x72, 0xf4]);
                code.push(0xc3);
                std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
                let mut context: CONTEXT = std::mem::zeroed();
                let mut block = vec![0xaau8; 64 * 8 + 64];
                let base = block.as_mut_ptr() as usize;
                let first = base.next_multiple_of(64);
                // The fault itself: emulated whole, and replaced.
                context.Rip = page as u64 + 16;
                context.Rax = first as u64;
                context.Rdx = first as u64 + 128;
                context.Rcx = context.Rdx;
                context.R8 = context.Rdx;
                assert_eq!(emulate(&mut context), CONTINUE_EXECUTION);
                assert_eq!((context.Rip, context.Rax), (page as u64 + 28, first as u64 + 128));
                if patches_clzero() {
                    assert_eq!(*((page + 16) as *const u8), 0xe9, "a jump");
                    block.fill(0xaa);
                    let run: extern "system" fn(usize, usize) -> usize = std::mem::transmute(page);
                    // From inside a line to inside the third: whole lines, one past the end.
                    assert_eq!(run(first + 8, first + 130), first + 8 + 128);
                    let at = first - base;
                    assert!(block[at..at + 128].iter().all(|&b| b == 0));
                    assert!(block[..at].iter().chain(&block[at + 128..]).all(|&b| b == 0xaa));
                    // An end at the start: one line.
                    block.fill(0xaa);
                    assert_eq!(run(first, first), first + 64);
                    assert!(block[at..at + 64].iter().all(|&b| b == 0) && block[at + 64] == 0xaa);
                }
                VirtualFree(page as *mut _, 0, MEM_RELEASE);
            }
        }
        assert!(clzero_stub(0x1000, 0x2000, [0x48, 0x39, 0xc0]).is_none(), "against rax itself");
        assert!(jump(0x1000, 0x9000_0000_0000).is_none(), "out of reach");
    }
}
