//! List calls that only write down their arguments (`VICTORY_THIN=1`); what
//! they mean is worked out by threads of ours, beside the title's.
//!
//! Why: the title makes 45,000 to 60,000 list calls a frame. Each was
//! translated inside the call, 3.5 us of it, 160 to 190 ms of processor time a
//! frame on the title's five recording threads; its own code between the calls
//! is a tenth of that. Nothing else of the title's frame could go on
//! meanwhile: recording took 55 of 65 ms, and behind it the card stood idle
//! for half the frame (timeline waits-3). On the console such a call writes a
//! few words into the list's memory and the card reads them when the list
//! runs. So it is here now: a call appends its arguments (and copies of what
//! they point at) to a stream of words; threads of ours run the stream, call
//! by call and in order, through the list methods there were before, on a list
//! of ours ([`Recording::back`]) that the title never sees. They begin while
//! the title still records (every [`CHUNK`] words are handed over), several
//! lists at a time. A submission goes into the line of submissions
//! (`crate::queue::behind`) as it was made, by the recordings' names; the
//! thread that serves the line goes on with it when they are translated.
//!
//! What may be looked at later than before, and why that is all right: all
//! that the card of the console looks at when the list runs (descriptor heaps,
//! constants, upload memory, indirect arguments): it must stay as it is until
//! the list has run, and no fence behind the list is set before. What D3D12
//! reads at the call is copied at the call: the arrays and structures passed,
//! and the render target and depth views, whose slots may be written again
//! right after. Objects named (pipelines, resources) must live until the list
//! has run; a recording the title resets or releases without submitting it is
//! not run any further.

use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use crate::descriptor::RtvRecord;
use crate::draw::{IndexView, VertexView};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

/// Words after which a stream is handed to the translating threads.
const CHUNK: usize = 1024;

/// Whether list calls are only written down (`VICTORY_THIN=1`; needs the line
/// of submissions, which it turns on).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        wanted() && crate::host::host().is_some() && crate::queue::line_on() && {
            start();
            true
        }
    })
}

/// Whether it is asked for.
pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_THIN").is_some_and(|v| v == "1"))
}

/// What a title list keeps: the recording being written and the words of it
/// not handed over yet.
#[derive(Default)]
pub(super) struct Front {
    recording: Option<Arc<Recording>>,
    words: Vec<u64>,
    closed: bool,
    submitted: bool,
}

impl Drop for Front {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Front {
    /// Lets go of the recording there is: one never submitted is not run any
    /// further.
    fn leave(&mut self) {
        if let Some(recording) = self.recording.take()
            && !self.submitted
        {
            recording.abandoned.store(true, Release);
        }
        self.words.clear();
    }

    /// Begins a recording, with `pipeline` bound.
    pub(super) fn begin(&mut self, kind: u32, pipeline: This) {
        self.leave();
        self.recording = Some(Arc::new(Recording::new(kind)));
        self.closed = false;
        self.submitted = false;
        self.put(RESET, &[pipeline as u64]);
    }

    #[inline]
    fn put(&mut self, op: u64, args: &[u64]) {
        if self.closed || self.recording.is_none() {
            return;
        }
        self.words.push(op | (args.len() as u64) << 16);
        self.words.extend_from_slice(args);
        if self.words.len() >= CHUNK {
            self.hand_over();
        }
    }

    /// [`Self::put`] of some words and then the bytes of some things.
    fn put_with(&mut self, op: u64, args: &[u64], blobs: &[&[u8]]) {
        if self.closed || self.recording.is_none() {
            return;
        }
        let at = self.words.len();
        self.words.push(0);
        self.words.extend_from_slice(args);
        for blob in blobs {
            let from = self.words.len();
            self.words.resize(from + blob.len().div_ceil(8), 0);
            // SAFETY: the words just made hold the bytes; plain data.
            unsafe {
                std::ptr::copy_nonoverlapping(blob.as_ptr(), self.words.as_mut_ptr().add(from).cast(), blob.len())
            };
        }
        let len = (self.words.len() - at - 1) as u64;
        self.words[at] = op | len << 16;
        if self.words.len() >= CHUNK {
            self.hand_over();
        }
    }

    fn hand_over(&mut self) {
        let Some(recording) = &self.recording else { return };
        if self.words.is_empty() {
            return;
        }
        let fresh = crate::loop9c::lock(crate::loop9c::Lock::Words, &WORDS)
            .pop()
            .unwrap_or_else(|| Vec::with_capacity(CHUNK + 256));
        let words = std::mem::replace(&mut self.words, fresh);
        CHUNKS.fetch_add(1, Relaxed);
        let schedule = {
            let mut inner = crate::loop9c::lock(crate::loop9c::Lock::Inner, &recording.inner);
            inner.chunks.push_back(words);
            !std::mem::replace(&mut inner.scheduled, true)
        };
        if schedule {
            // (`VICTORY_LOCK_LOG`: when it was handed over, for the delay before a thread takes it.)
            recording.queued_at.store(crate::loop9c::queued_now(), Relaxed);
            crate::loop9c::lock(crate::loop9c::Lock::Ready, &READY).push_back(recording.clone());
            WORK.notify_one();
        }
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        if let Some(recording) = &self.recording {
            recording.closed_at.store(crate::loop2::now_us(), Relaxed);
        }
        self.put(CLOSE, &[]);
        self.closed = true;
        self.hand_over();
    }
}

/// Streams' memory to use again.
static WORDS: Mutex<Vec<Vec<u64>>> = Mutex::new(Vec::new());
/// Recordings with words to translate.
static READY: Mutex<VecDeque<Arc<Recording>>> = Mutex::new(VecDeque::new());
static WORK: Condvar = Condvar::new();
/// Lists of ours nobody uses, closed.
static BACKS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// Since the last line of the log: streams handed over; calls translated and
/// the microseconds that took (all threads), recordings translated, and
/// recordings let go of in the middle.
static CHUNKS: AtomicU64 = AtomicU64::new(0);
static STATS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One recording of a title list: what was written of it and not translated
/// yet, and the list of ours it goes to.
pub(crate) struct Recording {
    kind: u32,
    inner: Mutex<Inner>,
    /// Translated to its end.
    done: AtomicBool,
    moved: Condvar,
    abandoned: AtomicBool,
    /// When the title closed the list (`crate::loop2::now_us`; 0: not yet).
    closed_at: AtomicU64,
    /// When it was put among [`READY`] (`VICTORY_LOCK_LOG`; 0: not noted).
    queued_at: AtomicU64,
    /// The last call translated asked for a wait for every earlier shader
    /// write, and only calls of a state came since (`VICTORY_UAV_DEDUP`).
    uav_open: AtomicBool,
    /// The translation's memory between streams (`VICTORY_CARRY_CACHES`, loop 8b).
    carry: Mutex<Option<Box<Carry>>>,
}

#[derive(Default)]
struct Inner {
    chunks: VecDeque<Vec<u64>>,
    /// Streams translated (commands may name places in them until the end).
    kept: Vec<Vec<u64>>,
    /// It is among [`READY`] or being translated.
    scheduled: bool,
    /// The list of ours (0: none yet).
    back: usize,
    /// That list was closed by the stream.
    closed: bool,
}

impl Recording {
    fn new(kind: u32) -> Self {
        Recording {
            kind,
            inner: Mutex::default(),
            done: AtomicBool::new(false),
            moved: Condvar::new(),
            abandoned: AtomicBool::new(false),
            closed_at: AtomicU64::new(0),
            queued_at: AtomicU64::new(0),
            uav_open: AtomicBool::new(false),
            carry: Mutex::new(None),
        }
    }

    pub(crate) fn done(&self) -> bool {
        self.done.load(Acquire)
    }

    /// Translated to its end or let go of (it will not be translated any more).
    pub(crate) fn finished(&self) -> bool {
        self.done() || self.abandoned.load(Acquire)
    }

    /// Waits until it is translated.
    pub(crate) fn wait(&self) {
        let mut inner = held(&self.inner);
        while !self.done() {
            inner = self.moved.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The list of ours it went to (null: it was never begun).
    pub(crate) fn back(&self) -> This {
        held(&self.inner).back as This
    }

    /// Translates what there is.
    fn run(&self) {
        loop {
            let (chunk, back) = {
                let mut inner = crate::loop9c::lock(crate::loop9c::Lock::Inner, &self.inner);
                let Some(chunk) = inner.chunks.pop_front() else {
                    inner.scheduled = false;
                    return;
                };
                if inner.back == 0 {
                    inner.back = back_list(self.kind) as usize;
                }
                (chunk, inner.back as This)
            };
            let began = std::time::Instant::now();
            // (`VICTORY_COPY_SPAN`, loop 9j: the descriptor copies of the stream's tables are sent
            // once, here, before the recording can be called translated.)
            crate::loop9j::span_begin();
            let (calls, closed) = translate(back, &chunk, &self.uav_open, &self.carry, || self.abandoned.load(Acquire));
            crate::loop9j::span_end(self.abandoned.load(Acquire));
            STATS[0].fetch_add(calls, Relaxed);
            STATS[1].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
            let mut inner = crate::loop9c::lock(crate::loop9c::Lock::Inner, &self.inner);
            inner.kept.push(chunk);
            if closed {
                inner.closed = true;
                crate::loop2::translated(self.closed_at.load(Relaxed));
                let kept = std::mem::take(&mut inner.kept);
                self.done.store(true, Release);
                self.moved.notify_all();
                drop(inner);
                give_back(kept);
                STATS[2].fetch_add(1, Relaxed);
                crate::queue::line_moved();
                crate::loop9g::translated();
            }
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let inner = self.inner.get_mut().unwrap_or_else(|e| e.into_inner());
        give_back(inner.chunks.drain(..).chain(std::mem::take(&mut inner.kept)).collect());
        if inner.back != 0 {
            if !inner.closed {
                // Left in the middle.
                STATS[3].fetch_add(1, Relaxed);
                super::close(inner.back as This);
            }
            held(&BACKS).push(inner.back);
        }
    }
}

fn give_back(streams: Vec<Vec<u64>>) {
    let mut words = held(&WORDS);
    for mut s in streams {
        if words.len() < 1024 && s.capacity() <= 16 * CHUNK {
            s.clear();
            words.push(s);
        }
    }
}

/// A list of ours, closed.
fn back_list(kind: u32) -> This {
    if let Some(back) = held(&BACKS).pop() {
        // SAFETY: a list of ours nobody uses.
        unsafe { (*(back as *mut List)).kind = kind };
        return back as This;
    }
    let list: This = Box::into_raw(super::boxed(kind, std::ptr::null(), false)).cast_const().cast();
    super::close(list);
    list
}

fn start() {
    let threads = crate::loop8d::thin_threads();
    for i in 0..threads {
        let worker = move || {
            crate::cores::keep_many_on_fast_cores("victory-list");
            // `VICTORY_THIN_PRIORITY` (-2..2; unset: the thread's own, as before).
            crate::loop2::set_priority("VICTORY_THIN_PRIORITY", 0, 0);
            crate::queue::no_drain_here();
            loop {
                // `VICTORY_THIN_ACTIVE=<n>`: no more than n of the threads run a stream at once
                // (the gate lets all in unless it is set). A place is taken under the lock of the
                // line and given back under it, so a thread that finds the line full and goes to
                // sleep is woken by the one that leaves.
                let gate = crate::loop6::gate();
                let idle = crate::loop9c::begin();
                let recording = {
                    let mut ready = crate::loop9c::lock(crate::loop9c::Lock::Ready, &READY);
                    loop {
                        if !ready.is_empty() && gate.enter() {
                            break ready.pop_front().expect("not empty");
                        }
                        ready = WORK.wait(ready).unwrap_or_else(|e| e.into_inner());
                    }
                };
                crate::loop9c::end_idle(idle);
                crate::loop9c::picked_up(recording.queued_at.load(Relaxed));
                let busy = crate::loop9c::begin();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| recording.run())).is_err() {
                    crate::host::fail(format_args!("a thread that translates lists panicked"));
                }
                crate::loop9c::end_busy(busy);
                if gate.limited() {
                    gate.leave();
                    let ready = held(&READY);
                    if !ready.is_empty() {
                        WORK.notify_one();
                    }
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name(format!("victory-list-{i}")).spawn(worker) {
            tracing::warn!(error = %e, "a thread less to translate lists");
        }
    }
    tracing::info!(threads, "list calls are written down and translated by threads of ours (VICTORY_THIN=1)");
}

/// The recordings of submitted lists, in order (one that was not begun is left
/// out).
pub(crate) fn submitted(lists: &[This]) -> Arc<[Arc<Recording>]> {
    lists
        .iter()
        .filter(|l| !l.is_null())
        .filter_map(|&l| {
            // SAFETY: the title passes its lists, which nobody records into now.
            let front = unsafe { &mut (*l.cast_mut().cast::<List>()).thin };
            front.close();
            front.submitted = true;
            front.recording.clone()
        })
        .collect()
}

/// For the frame-rate line.
pub(crate) fn line(frames: f64) {
    if !wanted() || !on() {
        return;
    }
    let s: Vec<f64> = STATS.iter().map(|s| s.swap(0, Relaxed) as f64 / frames).collect();
    tracing::info!(
        "list calls translated by threads of ours per frame (VICTORY_THIN): {:.0} in {:.1} ms (all threads), {:.1} lists, {:.1} pieces; left in the middle {:.2}",
        s[0],
        s[1] / 1000.0,
        s[2],
        CHUNKS.swap(0, Relaxed) as f64 / frames,
        s[3]
    );
}

#[inline]
fn front<'a>(this: This) -> &'a mut Front {
    // SAFETY: the title passes one of our lists; a list is recorded by one
    // thread at a time.
    unsafe { &mut (*this.cast_mut().cast::<List>()).thin }
}

/// An argument as a word.
trait Word: Copy {
    fn word(self) -> u64;
    fn unword(w: u64) -> Self;
}
macro_rules! words {
    ($($t:ty),*) => { $(impl Word for $t {
        #[inline]
        fn word(self) -> u64 { self as u64 }
        #[inline]
        fn unword(w: u64) -> Self { w as $t }
    })* };
}
words!(u8, u32, i32, u64, This);
impl Word for f32 {
    #[inline]
    fn word(self) -> u64 {
        u64::from(self.to_bits())
    }
    #[inline]
    fn unword(w: u64) -> Self {
        f32::from_bits(w as u32)
    }
}

/// The methods whose arguments are all plain values: the one the title calls,
/// and the call made of it later.
macro_rules! plain {
    ($($op:ident $name:ident = $was:path, ($($a:ident: $t:ty),*);)*) => {
        #[allow(clippy::upper_case_acronyms, non_camel_case_types)]
        #[repr(u64)]
        enum Plain { $($op),* , END }
        $(extern "system" fn $name(this: This $(, $a: $t)*) {
            front(this).put(Plain::$op as u64, &[$(Word::word($a)),*]);
        })*
        /// Whether `op` was one of them; done on `list`.
        #[inline]
        fn run_plain(op: u64, list: This, w: &[u64]) -> bool {
            match op {
                $(n if n == Plain::$op as u64 => {
                    let mut words = w.iter();
                    $(let $a: $t = Word::unword(words.next().copied().unwrap_or(0));)*
                    let _ = words;
                    $was(list $(, $a)*);
                })*
                _ => return false,
            }
            true
        }
    };
}

plain! {
    TOPOLOGY topology = state::topology, (v: u32);
    STENCIL_REF stencil_ref = state::stencil_ref, (v: u32);
    DEPTH_BOUNDS depth_bounds = state::depth_bounds, (min: f32, max: f32);
    COMPUTE_TABLE compute_table = state::compute_table, (slot: u32, handle: u64);
    GRAPHICS_TABLE graphics_table = state::graphics_table, (slot: u32, handle: u64);
    COMPUTE_CONSTANT compute_constant = state::compute_constant, (slot: u32, value: u32, offset: u32);
    GRAPHICS_CONSTANT graphics_constant = state::graphics_constant, (slot: u32, value: u32, offset: u32);
    COMPUTE_VIEW compute_view = state::compute_view, (slot: u32, address: u64);
    GRAPHICS_VIEW graphics_view = state::graphics_view, (slot: u32, address: u64);
    SET_PIPELINE set_pipeline = super::set_pipeline, (pipeline: This);
    DRAW draw = state::draw, (vertices: u32, instances: u32, first: u32, first_instance: u32);
    DRAW_INDEXED draw_indexed = state::draw_indexed, (indices: u32, instances: u32, first: u32, base: i32, first_instance: u32);
    DISPATCH dispatch = state::dispatch, (x: u32, y: u32, z: u32);
    DISPATCH_X dispatch_x = super::dispatch_x, (x: u32, y: u32, z: u32, flags: u32);
    DISPATCH_MESH dispatch_mesh = state::dispatch_mesh, (x: u32, y: u32, z: u32);
    DISPATCH_MESH_X dispatch_mesh_x = state::dispatch_mesh_x, (x: u32, flags: u64, indirect: u64, payload: u64);
    COPY_BUFFER copy_buffer_region = super::copy_buffer_region, (dst: This, dst_offset: u64, src: This, src_offset: u64, len: u64);
    COPY_RESOURCE copy_resource = super::copy_resource, (dst: This, src: This);
    COPY_RESOURCE_X copy_resource_x = super::copy_resource_x, (dst: This, src: This, flags: u32);
    COPY_MEMORY copy_memory = super::copy_memory, (dst: u64, src: u64, len: u64, flags: u32);
    RESOLVE resolve = super::resolve, (dst: This, dst_sub: u32, src: This, src_sub: u32, format: u32);
    RESOLVE_QUERIES resolve_queries = super::resolve_queries, (heap: This, kind: u32, first: u32, count: u32, buffer: This, offset: u64);
    EXECUTE_INDIRECT execute_indirect = super::execute_indirect, (signature: This, max: u32, arguments: This, offset: u64, count: This, count_offset: u64);
    WRITE32 write32 = super::write32, (address: u64, value: u32, flush: u32, flags: u32);
    WRITE64 write64 = super::write64, (address: u64, value: u64, flush: u32, flags: u32);
    WAIT_VALUE wait_value = super::wait_value, (address: u64, comparison: u32, reference: u64);
    WAIT_VALUE64 wait_value64 = super::wait_value64, (address: u64, comparison: u32, reference: u64);
    SYNC sync = super::sync, (flags: u32, control: u32, address: u64, size: u64);
}

const fn after(n: u64) -> u64 {
    Plain::END as u64 + n
}
const RESET: u64 = after(0);
const CLOSE: u64 = after(1);
const UPLOAD: u64 = after(2);
const BARRIER: u64 = after(3);
const BARRIER_GROUPS: u64 = after(4);
const VIEWPORTS: u64 = after(5);
const SCISSORS: u64 = after(6);
const BLEND_FACTOR: u64 = after(7);
const HEAPS: u64 = after(8);
const COMPUTE_CONSTANTS: u64 = after(9);
const GRAPHICS_CONSTANTS: u64 = after(10);
const INDEX_BUFFER: u64 = after(11);
const VERTEX_BUFFERS: u64 = after(12);
const TARGETS: u64 = after(13);
const CLEAR_RTV: u64 = after(14);
const CLEAR_DSV: u64 = after(15);
const COPY_TEXTURE: u64 = after(16);

/// The bytes of `count` things at `items` (none if null).
fn bytes_of<'a, T>(items: *const T, count: usize) -> &'a [u8] {
    if items.is_null() || count == 0 {
        return &[];
    }
    // SAFETY: the title passes `count` items.
    unsafe { std::slice::from_raw_parts(items.cast(), count * size_of::<T>()) }
}

/// Where the things are in a stream (null for none).
fn at<T>(w: &[u64], from: usize, count: usize) -> *const T {
    if count == 0 || from >= w.len() { std::ptr::null() } else { w[from..].as_ptr().cast() }
}

/// [`at`] where an empty array is not null.
fn at_or<T>(w: &[u64], from: usize) -> *const T {
    // SAFETY: at most one past the end.
    unsafe { w.as_ptr().add(from.min(w.len())).cast() }
}

/// A view's record as it is now (zeros for no view), so that its slot may be
/// written again: the copy stands for the handle.
fn record(handle: u64) -> [u64; RECORD] {
    let mut words = [0u64; RECORD];
    if handle != 0 {
        // SAFETY: a descriptor slot the title passes (they are larger).
        unsafe {
            std::ptr::copy_nonoverlapping(handle as *const u8, words.as_mut_ptr().cast(), size_of::<RtvRecord>())
        };
    }
    words
}
const RECORD: usize = size_of::<RtvRecord>().div_ceil(8);

extern "system" fn list_close(this: This) -> HRESULT {
    front(this).close();
    S_OK
}
extern "system" fn list_reset(this: This, allocator: This, pipeline: This) -> HRESULT {
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: the title passes one of our lists.
    let kind = unsafe { (*this.cast::<List>()).kind };
    front(this).begin(kind, pipeline);
    S_OK
}
extern "system" fn list_reset_x(this: This, allocator: This, pipeline: This, _flags: u32) -> HRESULT {
    list_reset(this, allocator, pipeline)
}
extern "system" fn allocate_upload(this: This, size: u64, alignment: u64) -> *mut u8 {
    let align = usize::try_from(alignment).unwrap_or(0).max(16);
    let Some(len) = usize::try_from(size).ok().and_then(|s| s.checked_add(align)) else {
        return std::ptr::null_mut();
    };
    if this.is_null() || !align.is_power_of_two() {
        return std::ptr::null_mut();
    }
    let front = front(this);
    if front.closed || front.recording.is_none() {
        return std::ptr::null_mut();
    }
    let Some(mut block) = Upload::new(len) else {
        return std::ptr::null_mut();
    };
    let start = block.start();
    // SAFETY: the offset is below `align`, so `size` bytes fit after it.
    let place = unsafe { start.add(start.align_offset(align)) };
    front.put(UPLOAD, &[Box::into_raw(Box::new(block)) as u64]);
    place
}
extern "system" fn barrier(this: This, count: u32, barriers: *const Barrier) -> u32 {
    if !barriers.is_null() {
        front(this).put_with(BARRIER, &[u64::from(count)], &[bytes_of(barriers, count as usize)]);
    }
    0
}
extern "system" fn barrier_groups(this: This, count: u32, groups: *const u8) {
    if crate::loop2::barrier_log() {
        crate::loop2::note_groups(count, groups);
    }
    front(this).put(BARRIER_GROUPS, &[u64::from(count)]);
}
extern "system" fn viewports(this: This, count: u32, items: *const D3D12_VIEWPORT) {
    let count = if items.is_null() { 0 } else { count };
    front(this).put_with(VIEWPORTS, &[u64::from(count)], &[bytes_of(items, count as usize)]);
}
extern "system" fn scissors(this: This, count: u32, items: *const RECT) {
    let count = if items.is_null() { 0 } else { count };
    front(this).put_with(SCISSORS, &[u64::from(count)], &[bytes_of(items, count as usize)]);
}
extern "system" fn blend_factor(this: This, factor: *const [f32; 4]) {
    let given = !factor.is_null();
    front(this).put_with(BLEND_FACTOR, &[u64::from(given)], &[bytes_of(factor, usize::from(given))]);
}
extern "system" fn heaps(this: This, count: u32, items: *const This) {
    let count = if items.is_null() { 0 } else { count };
    front(this).put_with(HEAPS, &[u64::from(count)], &[bytes_of(items, count as usize)]);
}
fn constants(this: This, op: u64, slot: u32, count: u32, values: *const u32, offset: u32) {
    let count = if values.is_null() { 0 } else { count };
    front(this).put_with(
        op,
        &[u64::from(slot) | u64::from(offset) << 32, u64::from(count)],
        &[bytes_of(values, count as usize)],
    );
}
extern "system" fn compute_constants(this: This, slot: u32, count: u32, values: *const u32, offset: u32) {
    constants(this, COMPUTE_CONSTANTS, slot, count, values, offset);
}
extern "system" fn graphics_constants(this: This, slot: u32, count: u32, values: *const u32, offset: u32) {
    constants(this, GRAPHICS_CONSTANTS, slot, count, values, offset);
}
extern "system" fn index_buffer(this: This, view: *const IndexView) {
    let given = !view.is_null();
    front(this).put_with(INDEX_BUFFER, &[u64::from(given)], &[bytes_of(view, usize::from(given))]);
}
extern "system" fn vertex_buffers(this: This, start: u32, count: u32, views: *const VertexView) {
    let given = !views.is_null();
    front(this).put_with(
        VERTEX_BUFFERS,
        &[u64::from(start) | u64::from(count) << 32, u64::from(given)],
        &[bytes_of(views, count as usize)],
    );
}
extern "system" fn targets(this: This, count: u32, handles: *const u64, one_range: i32, depth: *const u64) {
    let count = if handles.is_null() { 0 } else { (count as usize).min(8) };
    // SAFETY: the title passes a handle or null.
    let depth = unsafe { depth.as_ref() }.copied().unwrap_or(0);
    let mut records = [0u64; RECORD * 9];
    let mut present = 0u64;
    for i in 0..count {
        // SAFETY: the title passes `count` handles, or the first of a range
        // of views of 128 bytes.
        let handle = unsafe { if one_range != 0 { *handles + 128 * i as u64 } else { *handles.add(i) } };
        present |= u64::from(handle != 0) << i;
        records[i * RECORD..(i + 1) * RECORD].copy_from_slice(&record(handle));
    }
    records[count * RECORD..(count + 1) * RECORD].copy_from_slice(&record(depth));
    let records = &records[..(count + 1) * RECORD];
    front(this).put_with(
        TARGETS,
        &[count as u64, present, u64::from(depth != 0)],
        &[bytes_of(records.as_ptr(), records.len())],
    );
}
extern "system" fn clear_rtv(this: This, handle: u64, color: *const [f32; 4], count: u32, rects: *const Rect) {
    if handle == 0 || color.is_null() {
        return;
    }
    let count = if rects.is_null() { 0 } else { count };
    let view = record(handle);
    front(this).put_with(
        CLEAR_RTV,
        &[u64::from(count)],
        &[bytes_of(view.as_ptr(), RECORD), bytes_of(color, 1), bytes_of(rects, count as usize)],
    );
}
extern "system" fn clear_dsv(
    this: This,
    handle: u64,
    flags: u32,
    depth: f32,
    stencil: u8,
    count: u32,
    rects: *const Rect,
) {
    if handle == 0 {
        return;
    }
    let count = if rects.is_null() { 0 } else { count };
    let view = record(handle);
    front(this).put_with(
        CLEAR_DSV,
        &[u64::from(count), u64::from(flags) | u64::from(stencil) << 32, Word::word(depth)],
        &[bytes_of(view.as_ptr(), RECORD), bytes_of(rects, count as usize)],
    );
}
extern "system" fn copy_texture_region(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
) {
    if dst.is_null() || src.is_null() {
        return;
    }
    let boxed = !source_box.is_null();
    front(this).put_with(
        COPY_TEXTURE,
        &[u64::from(x) | u64::from(y) << 32, u64::from(z) | u64::from(boxed) << 32],
        &[bytes_of(dst, 1), bytes_of(src, 1), bytes_of(source_box, usize::from(boxed))],
    );
}
#[allow(clippy::too_many_arguments)] // the method's own arguments
extern "system" fn copy_texture_region_x(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
    _flags: u32,
) {
    copy_texture_region(this, dst, x, y, z, src, source_box);
}

/// Makes the calls of a stream on `list`: how many, and whether the last one
/// closed it. Once `left` says so only what must not be lost is done.
fn translate(list: This, stream: &[u64], uav: &AtomicBool, carry: &Mutex<Option<Box<Carry>>>, left: impl Fn() -> bool) -> (u64, bool) {
    let (mut i, mut calls, mut closed) = (0, 0, false);
    let mut skip = left();
    let (profile, dedup) = (crate::loop2::thin_ops(), crate::loop2::uav_dedup());
    let (state_dedup, mut cache) = (crate::loop2::state_dedup(), StateCache::default());
    let heaps_on = crate::loop8b::heaps_dedup();
    // `VICTORY_ROOT_DEDUP=1`: a call that sets what the call before it on the same place set is
    // left out (counted too with the profile on). The memory of it is the thread's, kept
    // between streams so that it allocates nothing once warm; it starts empty each stream.
    let root_on = crate::loop6::root_dedup();
    let root_count = root_on || crate::loop6::profile();
    let mut roots = if root_count { ROOTS.take() } else { RootCache::default() };
    // `VICTORY_CARRY_CACHES=1` (loop 8b): the memories of the stream before, of this recording, go on.
    let persist = crate::loop8b::carry() && (state_dedup || root_count || heaps_on);
    let mut carried: Option<Box<Carry>> = (persist || heaps_on).then(|| {
        let had = if persist { held(carry).take() } else { None };
        if persist {
            crate::loop8b::stream(had.is_some());
        }
        let mut c = had.unwrap_or_default();
        if persist {
            cache = std::mem::take(&mut c.cache);
            roots = std::mem::take(&mut c.roots);
        }
        c
    });
    if root_count && !persist {
        roots.forget();
    }
    let (mut heaps_seen, mut heaps_left) = (0u64, 0u64);
    // Counted here and added up when the stream ends: an atomic that every translating thread
    // adds to, at every call, is a cache line they fight for.
    let (mut uav_asked, mut uav_again, mut uav_left, mut state_seen, mut state_left, mut root_seen, mut root_left) =
        (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut kinds = [0u32; crate::loop2::OPS];
    // The call being translated and when it began (`VICTORY_THIN_OPS`): each
    // takes the time up to the next one's turn. Counted here, added up when the stream ends.
    let mut began: Option<(u64, std::time::Instant)> = None;
    let mut timed: Option<Box<[[u64; 2]; crate::loop2::OPS]>> = profile.then(|| Box::new([[0; 2]; crate::loop2::OPS]));
    let mut time = |op: u64, ns: u64| {
        if let Some(slot) = timed.as_mut().and_then(|t| t.get_mut(op as usize)) {
            slot[0] += 1;
            slot[1] += ns;
        }
    };
    while i < stream.len() {
        let (op, len) = (stream[i] & 0xffff, (stream[i] >> 16) as usize);
        let w = &stream[i + 1..i + 1 + len];
        i += 1 + len;
        calls += 1;
        if let Some(k) = kinds.get_mut(op as usize) {
            *k += 1;
        }
        if profile {
            let now = std::time::Instant::now();
            if let Some((was, at)) = began.replace((op, now)) {
                time(was, (now - at).as_nanos() as u64);
            }
        }
        if calls % 64 == 0 {
            skip = left();
        }
        if op != UPLOAD && !(skip && op != CLOSE && op != RESET) {
            // A wait for every earlier shader write that directly repeats the
            // one before records nothing (`VICTORY_UAV_DEDUP=1`); its state's
            // part is done as it was.
            let mut open = uav.load(Relaxed);
            let first = w.first().copied().unwrap_or(0);
            let (asked, repeats) = (uav_wait(op, first), uav_repeats(&mut open, op, first));
            uav.store(open, Relaxed);
            uav_asked += u64::from(asked);
            if repeats {
                uav_again += 1;
                if dedup {
                    uav_left += 1;
                    super::wait_repeated(list);
                    continue;
                }
            }
        }
        if state_dedup && !(skip && op != CLOSE && op != RESET) && op != UPLOAD {
            let cached = StateCache::cached(op);
            let repeats = cache.repeats(op, w);
            state_seen += u64::from(cached);
            if repeats {
                state_left += 1;
                continue;
            }
        }
        if heaps_on {
            let memo = carried.as_mut().map(|c| &mut c.heaps);
            match (op, memo) {
                (HEAPS, Some(memo)) if !skip => {
                    heaps_seen += 1;
                    if memo.repeats(w) {
                        heaps_left += 1;
                        continue;
                    }
                }
                (RESET | CLOSE, Some(memo)) => memo.forget(),
                _ => {}
            }
        }
        if root_count && !(skip && op != CLOSE && op != RESET) {
            match roots.step(op, w) {
                Some(repeats) => {
                    root_seen += 1;
                    if repeats {
                        root_left += 1;
                        if root_on {
                            continue;
                        }
                    }
                }
                None if op == RESET || op == CLOSE => roots.forget(),
                None => {}
            }
        }
        if op == UPLOAD {
            // SAFETY: made by `allocate_upload`, named once.
            let block = *unsafe { Box::from_raw(w[0] as *mut Upload) };
            // SAFETY: a list of ours.
            let uploads = unsafe { &(*list.cast::<List>()).uploads };
            held(uploads).push(block);
            continue;
        }
        if skip && op != CLOSE && op != RESET {
            continue;
        }
        if run_plain(op, list, w) {
            continue;
        }
        let n = w.first().map_or(0, |&n| n as usize);
        match op {
            RESET => {
                // (Only whether there is an allocator is looked at.)
                let allocator: This = std::ptr::NonNull::<u64>::dangling().as_ptr().cast_const().cast();
                super::reset(list, allocator, w[0] as This);
            }
            CLOSE => {
                super::close(list);
                closed = true;
            }
            BARRIER => {
                super::barrier(list, n as u32, at_or(w, 1));
            }
            BARRIER_GROUPS => super::barrier_groups(list, n as u32, std::ptr::null()),
            VIEWPORTS => state::viewports(list, n as u32, at(w, 1, n)),
            SCISSORS => state::scissors(list, n as u32, at(w, 1, n)),
            BLEND_FACTOR => state::blend_factor(list, at(w, 1, n)),
            HEAPS => state::heaps(list, n as u32, at(w, 1, n)),
            COMPUTE_CONSTANTS => {
                state::compute_constants(list, w[0] as u32, w[1] as u32, at(w, 2, w[1] as usize), (w[0] >> 32) as u32)
            }
            GRAPHICS_CONSTANTS => {
                state::graphics_constants(list, w[0] as u32, w[1] as u32, at(w, 2, w[1] as usize), (w[0] >> 32) as u32)
            }
            INDEX_BUFFER => state::index_buffer(list, at(w, 1, n)),
            VERTEX_BUFFERS => {
                let views = if w[1] != 0 { at_or(w, 2) } else { std::ptr::null() };
                state::vertex_buffers(list, w[0] as u32, (w[0] >> 32) as u32, views);
            }
            TARGETS => {
                let mut handles = [0u64; 8];
                let place = |k: usize| w[3 + k * RECORD..].as_ptr() as u64;
                for (k, h) in handles.iter_mut().enumerate().take(n) {
                    if w[1] >> k & 1 != 0 {
                        *h = place(k);
                    }
                }
                let depth = if w[2] != 0 { place(n) } else { 0 };
                state::targets(list, n as u32, handles.as_ptr(), 0, &depth);
            }
            CLEAR_RTV => {
                super::clear_rtv(
                    list,
                    w[1..].as_ptr() as u64,
                    at_or(w, 1 + RECORD),
                    n as u32,
                    at(w, 1 + RECORD + 2, n),
                );
            }
            CLEAR_DSV => {
                super::clear_dsv(
                    list,
                    w[3..].as_ptr() as u64,
                    w[1] as u32,
                    Word::unword(w[2]),
                    (w[1] >> 32) as u8,
                    n as u32,
                    at(w, 3 + RECORD, n),
                );
            }
            COPY_TEXTURE => {
                let step = size_of::<CopyLocation>().div_ceil(8);
                let boxed = (w[1] >> 32) as usize;
                super::copy_texture_region(
                    list,
                    at_or(w, 2),
                    w[0] as u32,
                    (w[0] >> 32) as u32,
                    w[1] as u32,
                    at_or(w, 2 + step),
                    at(w, 2 + 2 * step, boxed),
                );
            }
            _ => {}
        }
    }
    if let Some((was, at)) = began {
        time(was, at.elapsed().as_nanos() as u64);
    }
    if let Some(timed) = &timed {
        crate::loop2::ops_done(timed);
    }
    for (total, n) in [
        (&crate::loop2::UAV[0], uav_asked),
        (&crate::loop2::UAV[1], uav_again),
        (&crate::loop2::UAV[2], uav_left),
        (&crate::loop2::STATE[0], state_seen),
        (&crate::loop2::STATE[1], state_left),
        (&crate::loop6::ROOT[0], root_seen),
        (&crate::loop6::ROOT[1], root_left),
    ] {
        if n != 0 {
            total.fetch_add(n, Relaxed);
        }
    }
    crate::loop8b::heaps(heaps_seen, heaps_left);
    crate::loop6::add_calls(&kinds);
    crate::loop6::flush_local();
    crate::draw::flush_tally();
    crate::loop8e::flush();
    if persist && let Some(mut c) = carried.take() {
        c.cache = cache;
        c.roots = roots;
        *held(carry) = Some(c);
    } else if root_count {
        ROOTS.set(roots);
    }
    (calls, closed)
}

/// What a translation remembers from one stream of a recording to the next (`VICTORY_CARRY_CACHES`).
#[derive(Default)]
pub(super) struct Carry {
    roots: RootCache,
    cache: StateCache,
    heaps: crate::loop8b::HeapsMemo,
}

thread_local! {
    /// The root-argument memory of the translating thread, kept between streams.
    static ROOTS: std::cell::Cell<RootCache> = std::cell::Cell::new(RootCache::default());
}

/// Where `VICTORY_ROOT_DEDUP` remembers a call: a root parameter of the graphics or the compute
/// side (64 each), the pipeline, the index buffer, the vertex buffers.
const ROOT_KEYS: usize = 131;

/// What was set last in each place of the draw state a stream's calls write, to leave out a call
/// that sets the same again (`VICTORY_ROOT_DEDUP=1`).
///
/// Why it is the same as making the call: the draw state of a list (`crate::draw::State`) is
/// written by these calls alone (the pipeline, one place per root parameter and side, the index
/// buffer, the vertex slots); a call that sets what the call right before it on the same place
/// set leaves the state as it was. For the vertex buffers the place is all of them (any call
/// replaces the memory, so a repeat is of the call just before), for a root parameter it is the
/// parameter (a table, a constant, constants, a view all replace the memory of their parameter),
/// so a call that is not the very last on its place is never taken for a repeat. A reset or a
/// close forgets it all, and so does the start of every stream. The descriptor heaps are not looked
/// at (the bind may lend one, which a repeat of the call would take back).
#[derive(Default)]
struct RootCache {
    epoch: u64,
    last: Vec<Last>,
}

#[derive(Default)]
struct Last {
    /// The epoch it was written in (it counts only in the cache's own).
    epoch: u64,
    op: u64,
    words: Vec<u64>,
}

impl RootCache {
    /// Everything is unknown from here on.
    fn forget(&mut self) {
        self.epoch += 1;
        if self.last.is_empty() {
            self.last.resize_with(ROOT_KEYS, Last::default);
        }
    }

    /// The place `op` with `w` writes, if it is one of these.
    fn key(op: u64, w: &[u64]) -> Option<usize> {
        let side = |compute: bool, slot: u64| (slot < 64).then(|| usize::from(compute) * 64 + slot as usize);
        let first = w.first().copied().unwrap_or(0);
        let is = |p: Plain| op == p as u64;
        if is(Plain::COMPUTE_TABLE) || is(Plain::COMPUTE_CONSTANT) || is(Plain::COMPUTE_VIEW) {
            side(true, first)
        } else if is(Plain::GRAPHICS_TABLE) || is(Plain::GRAPHICS_CONSTANT) || is(Plain::GRAPHICS_VIEW) {
            side(false, first)
        } else if op == COMPUTE_CONSTANTS {
            side(true, first & 0xffff_ffff)
        } else if op == GRAPHICS_CONSTANTS {
            side(false, first & 0xffff_ffff)
        } else if is(Plain::SET_PIPELINE) {
            Some(128)
        } else if op == INDEX_BUFFER {
            Some(129)
        } else if op == VERTEX_BUFFERS {
            Some(130)
        } else {
            None
        }
    }

    /// For a call of one of the kinds: whether it repeats the last on its place (which it is
    /// noted as, then); `None` for any other call.
    fn step(&mut self, op: u64, w: &[u64]) -> Option<bool> {
        let key = Self::key(op, w)?;
        if self.last.is_empty() {
            self.forget();
        }
        let at = &mut self.last[key];
        if at.epoch == self.epoch && at.op == op && at.words == w {
            return Some(true);
        }
        at.epoch = self.epoch;
        at.op = op;
        at.words.clear();
        at.words.extend_from_slice(w);
        Some(false)
    }
}

/// Whether the call of `op` (`first` its first word: a count for barrier
/// groups) asks for a wait for every earlier shader write: the title's barrier
/// groups (some) and its syncs.
fn uav_wait(op: u64, first: u64) -> bool {
    (op == BARRIER_GROUPS && first > 0) || op == Plain::SYNC as u64
}

/// Whether the call of `op` only sets a state of the list: nothing the card
/// runs is recorded by it, so no shader writes come of it that a wait would be
/// for.
fn only_state(op: u64) -> bool {
    op < 64 && ONLY_STATE >> op & 1 != 0
}

/// The kinds of call that only set a state, as bits by number (every number is below 64; a test
/// checks it against the list it was made from).
const ONLY_STATE: u64 = {
    use Plain::*;
    let all = [
        TOPOLOGY as u64, STENCIL_REF as u64, DEPTH_BOUNDS as u64, COMPUTE_TABLE as u64, GRAPHICS_TABLE as u64,
        COMPUTE_CONSTANT as u64, GRAPHICS_CONSTANT as u64, COMPUTE_VIEW as u64, GRAPHICS_VIEW as u64, SET_PIPELINE as u64,
        VIEWPORTS, SCISSORS, BLEND_FACTOR, HEAPS, COMPUTE_CONSTANTS, GRAPHICS_CONSTANTS, INDEX_BUFFER, VERTEX_BUFFERS, UPLOAD,
    ];
    let (mut bits, mut i) = (0u64, 0);
    while i < all.len() {
        bits |= 1 << all[i];
        i += 1;
    }
    bits
};

/// What a stream's translation has set on the host list that a call of the title may set again
/// to the same value (`VICTORY_STATE_DEDUP=1`). A kind of call stays remembered over the calls
/// that set states and over plain draws and dispatches; anything else (a pass of ours that
/// sets the same states itself: an indirect call, a copy through a helper pipeline; a reset; a
/// wait that cuts the list; targets) forgets all of it. It lives for one stream, so the first
/// call of each is always made.
#[derive(Default)]
struct StateCache {
    seen: Vec<(u64, Vec<u64>)>,
}

impl StateCache {
    /// Whether the call of `op` with `w` repeats the last such call; moves the cache on.
    fn repeats(&mut self, op: u64, w: &[u64]) -> bool {
        if !Self::cached(op) {
            if !Self::kept(op) {
                self.seen.clear();
            }
            return false;
        }
        match self.seen.iter_mut().find(|(o, _)| *o == op) {
            Some((_, old)) if old.as_slice() == w => true,
            Some((_, old)) => {
                old.clear();
                old.extend_from_slice(w);
                false
            }
            None => {
                self.seen.push((op, w.to_vec()));
                false
            }
        }
    }

    fn cached(op: u64) -> bool {
        [Plain::TOPOLOGY as u64, Plain::STENCIL_REF as u64, Plain::DEPTH_BOUNDS as u64, VIEWPORTS, SCISSORS, BLEND_FACTOR].contains(&op)
    }

    fn kept(op: u64) -> bool {
        use Plain::*;
        only_state(op) || [DRAW, DRAW_INDEXED, DISPATCH, DISPATCH_X].map(|p| p as u64).contains(&op)
    }
}


/// earlier shader write. Moves it on by `op`; whether `op` is a wait that
/// directly repeats that one (the card has nothing written since the first to
/// wait for: it would run behind it all the same).
fn uav_repeats(open: &mut bool, op: u64, first: u64) -> bool {
    if uav_wait(op, first) {
        return std::mem::replace(open, true);
    }
    if !only_state(op) {
        *open = false;
    }
    false
}

/// The names of the kinds of call, by the numbers of [`translate`]'s ops
/// (`VICTORY_THIN_OPS`).
const NAMES: [&str; 45] = [
    "topology", "stencil_ref", "depth_bounds", "compute_table", "graphics_table", "compute_constant", "graphics_constant",
    "compute_view", "graphics_view", "set_pipeline", "draw", "draw_indexed", "dispatch", "dispatch_x", "dispatch_mesh",
    "dispatch_mesh_x", "copy_buffer", "copy_resource", "copy_resource_x", "copy_memory", "resolve", "resolve_queries",
    "execute_indirect", "write32", "write64", "wait_value", "wait_value64", "sync", "reset", "close", "upload", "barrier",
    "barrier_groups", "viewports", "scissors", "blend_factor", "heaps", "compute_constants", "graphics_constants",
    "index_buffer", "vertex_buffers", "targets", "clear_rtv", "clear_dsv", "copy_texture",
];

/// [`NAMES`], for the log.
pub(crate) fn op_names() -> &'static [&'static str] {
    &NAMES
}

/// The table of a list whose calls are written down: that of the others with
/// the methods that record replaced (slots as in [`super::METHODS`]).
pub(super) const fn table(newer: bool) -> [*const (); 160] {
    let mut f = super::list_table(newer);
    let mut i = 0;
    while i < MINE.len() {
        let (slot, method) = MINE[i];
        f[if newer { newer_slot(slot) } else { slot }] = method;
        i += 1;
    }
    if newer {
        f[146] = barrier_groups as *const ();
        f[148] = allocate_upload as *const ();
    }
    f
}

const MINE: [(usize, *const ()); 50] = [
    (9, list_close as *const ()),
    (10, list_reset as *const ()),
    (12, draw as *const ()),
    (13, draw_indexed as *const ()),
    (14, dispatch as *const ()),
    (15, copy_buffer_region as *const ()),
    (16, copy_texture_region as *const ()),
    (17, copy_resource as *const ()),
    (19, resolve as *const ()),
    (20, topology as *const ()),
    (21, viewports as *const ()),
    (22, scissors as *const ()),
    (23, blend_factor as *const ()),
    (24, stencil_ref as *const ()),
    (25, set_pipeline as *const ()),
    (26, barrier as *const ()),
    (30, resolve_queries as *const ()),
    (32, heaps as *const ()),
    (35, compute_table as *const ()),
    (36, graphics_table as *const ()),
    (37, compute_constant as *const ()),
    (38, graphics_constant as *const ()),
    (39, compute_constants as *const ()),
    (40, graphics_constants as *const ()),
    (41, compute_view as *const ()),
    (42, graphics_view as *const ()),
    (43, compute_view as *const ()),
    (44, graphics_view as *const ()),
    (45, compute_view as *const ()),
    (46, graphics_view as *const ()),
    (47, index_buffer as *const ()),
    (48, vertex_buffers as *const ()),
    (50, targets as *const ()),
    (51, clear_dsv as *const ()),
    (52, clear_rtv as *const ()),
    (59, execute_indirect as *const ()),
    (60, copy_memory as *const ()),
    (68, depth_bounds as *const ()),
    (69, write32 as *const ()),
    (70, write64 as *const ()),
    (71, wait_value as *const ()),
    (72, wait_value64 as *const ()),
    (78, dispatch_x as *const ()),
    (83, copy_texture_region_x as *const ()),
    (84, copy_resource_x as *const ()),
    (98, dispatch_mesh_x as *const ()),
    (127, dispatch_mesh as *const ()),
    (129, sync as *const ()),
    (130, sync as *const ()),
    (137, list_reset_x as *const ()),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every method of the tables that records is written down too: what is
    /// left in both tables alike records nothing.
    #[test]
    fn every_recording_method_is_written_down() {
        const NOTHING: [usize; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 28, 29, 33, 34, 73, 99, 124];
        let mine: Vec<usize> = MINE.iter().map(|m| m.0).collect();
        for (slot, _) in METHODS.iter().chain(MORE_METHODS.iter()) {
            assert!(mine.contains(slot) != NOTHING.contains(slot), "slot {slot}");
        }
        for &slot in &mine {
            assert!(
                METHODS.iter().chain(MORE_METHODS.iter()).any(|m| m.0 == slot),
                "slot {slot} is written down and not there"
            );
        }
    }

    /// Arguments come out of a stream as they went in.
    #[test]
    fn a_stream_gives_back_what_was_written() {
        let mut f = Front::default();
        f.recording = Some(Arc::new(Recording::new(0)));
        f.put(Plain::DRAW_INDEXED as u64, &[3, 1, 0, Word::word(-7i32), 5]);
        let viewport = [1.0f32, 2.0, 3.0, 4.0, 0.0, 1.0];
        f.put_with(VIEWPORTS, &[1], &[bytes_of(viewport.as_ptr(), 6)]);
        f.put_with(COMPUTE_CONSTANTS, &[4 | 2 << 32, 3], &[bytes_of([7u32, 8, 9].as_ptr(), 3)]);
        let s = std::mem::take(&mut f.words);
        assert_eq!((s[0] & 0xffff, s[0] >> 16), (Plain::DRAW_INDEXED as u64, 5));
        assert_eq!(<i32 as Word>::unword(s[4]), -7);
        let w = &s[6..];
        assert_eq!((w[0] & 0xffff, w[0] >> 16, w[1]), (VIEWPORTS, 4, 1));
        // SAFETY: what was written just now.
        assert_eq!(unsafe { *at::<[f32; 6]>(&w[1..], 1, 1) }, viewport);
        let w = &w[5..];
        assert_eq!((w[0] & 0xffff, w[0] >> 16), (COMPUTE_CONSTANTS, 4));
        // SAFETY: as above.
        assert_eq!(unsafe { *at::<[u32; 3]>(&w[1..], 2, 3) }, [7, 8, 9]);
        assert!(at::<u32>(&w[1..], 2, 0).is_null());
    }

    /// The names of the kinds of call stand at their numbers.
    #[test]
    fn the_names_stand_at_the_numbers_of_the_calls() {
        assert_eq!(NAMES.len() as u64, COPY_TEXTURE + 1);
        assert_eq!(NAMES[Plain::TOPOLOGY as usize], "topology");
        assert_eq!(NAMES[Plain::DRAW_INDEXED as usize], "draw_indexed");
        assert_eq!(NAMES[Plain::EXECUTE_INDIRECT as usize], "execute_indirect");
        assert_eq!(NAMES[Plain::SYNC as usize], "sync");
        assert_eq!(NAMES[RESET as usize], "reset");
        assert_eq!(NAMES[UPLOAD as usize], "upload");
        assert_eq!(NAMES[BARRIER_GROUPS as usize], "barrier_groups");
        assert_eq!(NAMES[VIEWPORTS as usize], "viewports");
        assert_eq!(NAMES[TARGETS as usize], "targets");
        assert_eq!(NAMES[COPY_TEXTURE as usize], "copy_texture");
    }

    /// A wait for every earlier shader write repeats the one before only if
    /// no call but those of a state came between.
    #[test]
    fn a_wait_repeats_only_over_calls_of_a_state() {
        let mut open = false;
        // The first is asked for; a state; the second repeats it.
        assert!(!uav_repeats(&mut open, BARRIER_GROUPS, 2));
        assert!(!uav_repeats(&mut open, Plain::GRAPHICS_TABLE as u64, 7));
        assert!(!uav_repeats(&mut open, VIEWPORTS, 1));
        assert!(uav_repeats(&mut open, Plain::SYNC as u64, 0));
        assert!(uav_repeats(&mut open, BARRIER_GROUPS, 1));
        // A draw (or anything that is not a state) ends it.
        assert!(!uav_repeats(&mut open, Plain::DRAW_INDEXED as u64, 3));
        assert!(!uav_repeats(&mut open, BARRIER_GROUPS, 1));
        assert!(!uav_repeats(&mut open, Plain::DISPATCH as u64, 1));
        assert!(!uav_repeats(&mut open, Plain::SYNC as u64, 0));
        // A barrier group of no barriers is no wait, and ends it too.
        assert!(!uav_repeats(&mut open, BARRIER_GROUPS, 0));
        assert!(!uav_repeats(&mut open, BARRIER_GROUPS, 1));
        // Targets, copies and clears are work (or may record some).
        for op in [TARGETS, CLEAR_RTV, CLEAR_DSV, COPY_TEXTURE, BARRIER, RESET, CLOSE, Plain::COPY_BUFFER as u64, Plain::EXECUTE_INDIRECT as u64, Plain::WRITE32 as u64] {
            uav_repeats(&mut open, Plain::SYNC as u64, 0);
            assert!(open, "{op}");
            assert!(!uav_repeats(&mut open, op, 0), "{op}");
            assert!(!open, "{op}");
        }
    }

    /// A view's record is the one at the call, also if its slot is written
    /// again right after.
    #[test]
    fn a_target_is_the_one_at_the_call() {
        let mut slot = [0x5256_5476u64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let kept = record(slot.as_ptr() as u64);
        slot[1] = 99;
        assert_eq!(kept[1], 2);
        assert_eq!(record(0), [0; RECORD]);
    }

    /// What `crate::draw::State` keeps of the calls `VICTORY_ROOT_DEDUP` looks at (the same
    /// rules, written again here: `set`, `set_constants`, `set_vertex_buffers`...).
    #[derive(Clone, PartialEq, Debug, Default)]
    enum Root {
        #[default]
        None,
        Table(u64),
        View(u64),
        Constants(Vec<u32>),
    }

    #[derive(Clone, PartialEq, Debug)]
    struct Model {
        roots: [Vec<Root>; 2],
        pipeline: u64,
        index: [u64; 3],
        vertex: [[u64; 2]; 32],
    }

    impl Model {
        fn new(pipeline: u64) -> Self {
            Model { roots: Default::default(), pipeline, index: [0; 3], vertex: [[0; 2]; 32] }
        }

        fn root(&mut self, compute: bool, slot: usize, root: Root) {
            let roots = &mut self.roots[usize::from(compute)];
            if roots.len() <= slot {
                roots.resize(slot + 1, Root::None);
            }
            roots[slot] = root;
        }

        fn constants(&mut self, compute: bool, slot: usize, values: &[u32], offset: usize) {
            if !matches!(self.roots[usize::from(compute)].get(slot), Some(Root::Constants(_))) {
                self.root(compute, slot, Root::Constants(Vec::new()));
            }
            if let Root::Constants(c) = &mut self.roots[usize::from(compute)][slot] {
                let end = offset + values.len();
                if c.len() < end {
                    c.resize(end, 0);
                }
                c[offset..end].copy_from_slice(values);
            }
        }

        fn apply(&mut self, op: u64, w: &[u64]) {
            use Plain::*;
            let is = |p: Plain| op == p as u64;
            if is(COMPUTE_TABLE) || is(GRAPHICS_TABLE) {
                self.root(is(COMPUTE_TABLE), w[0] as usize, Root::Table(w[1]));
            } else if is(COMPUTE_VIEW) || is(GRAPHICS_VIEW) {
                self.root(is(COMPUTE_VIEW), w[0] as usize, Root::View(w[1]));
            } else if is(COMPUTE_CONSTANT) || is(GRAPHICS_CONSTANT) {
                self.constants(is(COMPUTE_CONSTANT), w[0] as usize, &[w[1] as u32], w[2] as usize);
            } else if op == COMPUTE_CONSTANTS || op == GRAPHICS_CONSTANTS {
                let (slot, offset, count) = ((w[0] & 0xffff_ffff) as usize, (w[0] >> 32) as usize, w[1] as usize);
                let values: Vec<u32> = (0..count).map(|i| (w[2 + i / 2] >> (32 * (i % 2))) as u32).collect();
                self.constants(op == COMPUTE_CONSTANTS, slot, &values, offset);
            } else if is(SET_PIPELINE) {
                self.pipeline = w[0];
            } else if op == INDEX_BUFFER {
                self.index = if w[0] != 0 { [w[1], w[2], 1] } else { [0; 3] };
            } else if op == VERTEX_BUFFERS {
                let (start, count) = ((w[0] & 0xffff_ffff) as usize, (w[0] >> 32) as usize);
                for i in 0..count {
                    if let Some(v) = self.vertex.get_mut(start + i) {
                        *v = if w[1] != 0 { [w[2 + 2 * i], w[3 + 2 * i]] } else { [0; 2] };
                    }
                }
            }
        }
    }

    fn pack(values: &[u32]) -> Vec<u64> {
        values.chunks(2).map(|c| u64::from(c[0]) | u64::from(c.get(1).copied().unwrap_or(0)) << 32).collect()
    }

    /// A stream of calls (of every kind the cache looks at, and some it does not), made from a
    /// small set of values so that repeats are common.
    fn calls(seed: u64, n: usize) -> Vec<(u64, Vec<u64>)> {
        let mut x = seed | 1;
        let mut next = move |m: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % m
        };
        let mut out = Vec::new();
        for _ in 0..n {
            let slot = [0u64, 1, 2, 3, 70][next(5) as usize];
            let call = match next(14) {
                0 => (Plain::COMPUTE_TABLE as u64, vec![slot, next(3)]),
                1 => (Plain::GRAPHICS_TABLE as u64, vec![slot, next(3)]),
                2 => (Plain::GRAPHICS_VIEW as u64, vec![slot, next(3)]),
                3 => (Plain::COMPUTE_VIEW as u64, vec![slot, next(3)]),
                4 => (Plain::GRAPHICS_CONSTANT as u64, vec![slot, next(3), next(3)]),
                5 => (Plain::COMPUTE_CONSTANT as u64, vec![slot, next(3), next(2)]),
                6 | 7 => {
                    let count = next(5);
                    let values: Vec<u32> = (0..count).map(|_| next(2) as u32).collect();
                    let mut w = vec![slot | next(3) << 32, count];
                    w.extend(pack(&values));
                    (if next(2) == 0 { GRAPHICS_CONSTANTS } else { COMPUTE_CONSTANTS }, w)
                }
                8 => (Plain::SET_PIPELINE as u64, vec![next(3)]),
                9 => {
                    let given = next(2);
                    (INDEX_BUFFER, vec![given, next(2), next(2)])
                }
                10 => {
                    let (start, count, given) = (next(3), next(3), next(3).min(1));
                    let mut w = vec![start | count << 32, given];
                    if given != 0 {
                        w.extend((0..2 * count).map(|_| next(2)));
                    }
                    (VERTEX_BUFFERS, w)
                }
                11 => (VIEWPORTS, vec![1, next(2), 0, 0]),
                12 => (Plain::DRAW as u64, vec![3, 1, 0, 0]),
                _ => (RESET, vec![next(3)]),
            };
            out.push(call);
        }
        out
    }

    /// The draw state at every draw is the same with the calls that repeat the one before left
    /// out as with all of them made, for streams of every shape.
    #[test]
    fn leaving_out_repeats_leaves_the_draw_state_as_it_was() {
        let (mut left_out, mut made) = (0, 0);
        for seed in 1..400u64 {
            let (mut full, mut thin) = (Model::new(0), Model::new(0));
            let mut cache = RootCache::default();
            cache.forget();
            for (op, w) in calls(seed * 0x9E37_79B9, 300) {
                let repeats = cache.step(op, &w);
                if op == RESET || op == CLOSE {
                    cache.forget();
                    (full, thin) = (Model::new(w[0]), Model::new(w[0]));
                    continue;
                }
                full.apply(op, &w);
                if repeats == Some(true) {
                    left_out += 1;
                } else {
                    made += 1;
                    thin.apply(op, &w);
                }
                if op == Plain::DRAW as u64 {
                    assert_eq!(full, thin, "seed {seed}");
                }
            }
            assert_eq!(full, thin, "seed {seed}, at the end");
        }
        assert!(left_out > 1000 && made > 1000, "the streams repeat a good deal and also differ ({left_out} {made})");
    }

    /// `VICTORY_CARRY_CACHES`: a recording cut into streams and translated with the memory carried
    /// leaves out exactly what one long stream leaves out; without it, fewer.
    #[test]
    fn carried_memory_leaves_out_what_one_stream_does() {
        for seed in 1..60u64 {
            let all = calls(seed * 0x9E37_79B9, 600);
            let run = |cut: usize, carried: bool| {
                let (mut roots, mut state) = (RootCache::default(), StateCache::default());
                let mut left = Vec::new();
                for (i, (op, w)) in all.iter().enumerate() {
                    if i % cut == 0 && !carried {
                        roots.forget();
                        state = StateCache::default();
                    }
                    let was = (roots.step(*op, w) == Some(true), state.repeats(*op, w));
                    if *op == RESET || *op == CLOSE {
                        roots.forget();
                    }
                    left.push(was);
                }
                left
            };
            let whole = run(usize::MAX, true);
            assert_eq!(run(37, true), whole, "seed {seed}");
            let count = |v: &[(bool, bool)]| v.iter().filter(|x| x.0 || x.1).count();
            assert!(count(&run(37, false)) <= count(&whole));
        }
    }

    #[test]
    fn a_call_is_a_repeat_only_of_the_last_on_its_place() {
        let mut c = RootCache::default();
        let (table, constants, view) = (Plain::GRAPHICS_TABLE as u64, GRAPHICS_CONSTANTS, Plain::GRAPHICS_VIEW as u64);
        assert_eq!(c.step(table, &[1, 7]), Some(false));
        assert_eq!(c.step(table, &[1, 7]), Some(true));
        assert_eq!(c.step(table, &[2, 7]), Some(false), "another parameter");
        assert_eq!(c.step(table, &[1, 7]), Some(true), "(the parameter 2 is another place)");
        assert_eq!(c.step(constants, &[1, 1, 5]), Some(false), "constants replace the table of the parameter");
        assert_eq!(c.step(table, &[1, 7]), Some(false), "so the table is set again");
        assert_eq!(c.step(view, &[1, 7]), Some(false), "as is a view with the same number");
        assert_eq!(c.step(Plain::COMPUTE_TABLE as u64, &[1, 7]), Some(false), "the compute side is another");
        // The vertex buffers are one place: A, B, A is not a repeat.
        let a = [0 | 2 << 32, 1, 1, 2, 3, 4];
        let b = [1 | 1 << 32, 1, 9, 9];
        assert_eq!(c.step(VERTEX_BUFFERS, &a), Some(false));
        assert_eq!(c.step(VERTEX_BUFFERS, &b), Some(false));
        assert_eq!(c.step(VERTEX_BUFFERS, &a), Some(false));
        assert_eq!(c.step(VERTEX_BUFFERS, &a), Some(true));
        // Parameters beyond 63, draws, viewports and the heaps are no places of its.
        assert_eq!(c.step(table, &[64, 7]), None);
        assert_eq!(c.step(Plain::DRAW as u64, &[3, 1, 0, 0]), None);
        assert_eq!(c.step(HEAPS, &[0]), None);
        assert_eq!(c.step(VIEWPORTS, &[1]), None);
        // Forgotten, what was set is set again.
        c.forget();
        assert_eq!(c.step(VERTEX_BUFFERS, &a), Some(false));
    }

    /// The calls of every kind are counted by kind, in the numbers of the names.
    #[test]
    fn the_counts_by_kind_have_room_for_every_kind() {
        assert!(NAMES.len() <= crate::loop2::OPS);
    }

    /// The bit set of the kinds that only set a state is the list it was made from.
    #[test]
    fn the_states_by_bits_are_the_states_by_list() {
        use Plain::*;
        let list: Vec<u64> = [TOPOLOGY as u64, STENCIL_REF as u64, DEPTH_BOUNDS as u64, COMPUTE_TABLE as u64, GRAPHICS_TABLE as u64, COMPUTE_CONSTANT as u64, GRAPHICS_CONSTANT as u64, COMPUTE_VIEW as u64, GRAPHICS_VIEW as u64, SET_PIPELINE as u64]
            .into_iter()
            .chain([VIEWPORTS, SCISSORS, BLEND_FACTOR, HEAPS, COMPUTE_CONSTANTS, GRAPHICS_CONSTANTS, INDEX_BUFFER, VERTEX_BUFFERS, UPLOAD])
            .collect();
        assert!(list.iter().all(|&op| op < 64));
        for op in 0..200u64 {
            assert_eq!(only_state(op), list.contains(&op), "{op}");
        }
        assert!(COPY_TEXTURE < 64, "the counts by kind and the bits have room for every kind");
    }

    /// `cargo test --release -p victory-gpu --features diagnostics --lib thin::tests::bench -- --ignored --nocapture`:
    /// the cost per call of what loop 6 added to the translation of a stream, and the list it
    /// replaced. (A relative measure; the title's streams are not these.)
    #[test]
    #[ignore]
    fn bench_the_filters_of_a_stream() {
        let stream = calls(7, 200_000);
        let slow = |op: u64| {
            use Plain::*;
            [TOPOLOGY as u64, STENCIL_REF as u64, DEPTH_BOUNDS as u64, COMPUTE_TABLE as u64, GRAPHICS_TABLE as u64, COMPUTE_CONSTANT as u64, GRAPHICS_CONSTANT as u64, COMPUTE_VIEW as u64, GRAPHICS_VIEW as u64, SET_PIPELINE as u64]
                .contains(&op)
                || [VIEWPORTS, SCISSORS, BLEND_FACTOR, HEAPS, COMPUTE_CONSTANTS, GRAPHICS_CONSTANTS, INDEX_BUFFER, VERTEX_BUFFERS, UPLOAD].contains(&op)
        };
        let t = std::time::Instant::now();
        let a = stream.iter().filter(|(op, _)| slow(std::hint::black_box(*op))).count();
        let list = t.elapsed();
        let t = std::time::Instant::now();
        let b = stream.iter().filter(|(op, _)| only_state(std::hint::black_box(*op))).count();
        let bits = t.elapsed();
        assert_eq!(a, b);
        let mut cache = RootCache::default();
        cache.forget();
        let t = std::time::Instant::now();
        let repeats = stream.iter().filter(|(op, w)| cache.step(*op, w) == Some(true)).count();
        let step = t.elapsed();
        let n = stream.len() as f64;
        println!(
            "only_state: {:.1} ns a call as a list, {:.1} ns by bits; RootCache::step {:.1} ns a call ({repeats} of {} repeats)",
            list.as_nanos() as f64 / n,
            bits.as_nanos() as f64 / n,
            step.as_nanos() as f64 / n,
            stream.len()
        );
    }

    #[test]
    fn a_state_set_again_over_states_and_draws_is_left_out_and_nothing_else_is() {
        let mut cache = StateCache::default();
        let (topology, viewports, draw) = (Plain::TOPOLOGY as u64, VIEWPORTS, Plain::DRAW as u64);
        assert!(!cache.repeats(topology, &[4]), "the first is made");
        assert!(cache.repeats(topology, &[4]), "the same again is not");
        assert!(!cache.repeats(topology, &[1]), "another value is made");
        assert!(!cache.repeats(viewports, &[1, 2, 3]));
        assert!(!cache.repeats(draw, &[3, 1, 0, 0]), "a draw is never left out");
        assert!(cache.repeats(topology, &[1]), "over a draw the state stands");
        assert!(cache.repeats(viewports, &[1, 2, 3]));
        assert!(!cache.repeats(viewports, &[1, 2, 4]), "one word of a viewport differs");
        assert!(!cache.repeats(viewports, &[1, 2]), "so does a count");
        for forgetting in [Plain::EXECUTE_INDIRECT as u64, Plain::COPY_RESOURCE as u64, TARGETS, RESET, CLOSE, Plain::WAIT_VALUE as u64, Plain::DISPATCH_MESH as u64] {
            let mut cache = StateCache::default();
            assert!(!cache.repeats(topology, &[4]));
            assert!(!cache.repeats(forgetting, &[0]));
            assert!(!cache.repeats(topology, &[4]), "{forgetting}: forgotten, made again");
            assert!(cache.repeats(topology, &[4]));
        }
        // the other states are not told apart by their number alone
        let mut cache = StateCache::default();
        assert!(!cache.repeats(Plain::STENCIL_REF as u64, &[4]));
        assert!(!cache.repeats(topology, &[4]));
    }
}
