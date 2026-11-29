//! Diagnostics: the run's numbers on the picture (`VICTORY_PANEL=1`; off by
//! default; F3 cycles off -> compact -> compact with the detailed page stacked
//! below it -> off while our window has the focus; the detailed page lists
//! where CPU and GPU time go): a sleek
//! dark HUD in the upper left corner with large coloured FPS, live frame-time
//! graph, GPU/VRAM/RAM stats and per-core CPU bars, so that a screenshot
//! carries them. Made again twice a second from the counters of the frame-rate
//! line, memory and textures; a frame itself only copies the box out of a
//! buffer in the card's memory onto the swap chain's buffer.

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F3};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{Host, HostList, transition};

/// How often the overlay redraws its buffer.
const EVERY: Duration = Duration::from_millis(250);

/// Base 5x7 glyph bitmap size.
const GLYPH: (u32, u32) = (5, 7);

/// Logical canvas dimensions (1x at <=1600p, 2x at 4K): the compact box is
/// `BASE_W x BASE_H`; the detailed page is a second box of the same width
/// stacked under it after a `GAP` (never over it).
const BASE_W: u32 = 540;
const BASE_H: u32 = 354;
const GAP: u32 = 6;
/// The detailed box: up to 12 lines at 2x text (20 rows apart) and a hint.
const DETAIL_H: u32 = 278;
/// The same with 1x text (10 rows apart), for a window too short for both
/// boxes (under `FULL_H` rows at 1x): they still fit down to `TIGHT_H` rows.
const DETAIL_H_TIGHT: u32 = 146;
const FULL_H: u32 = BASE_H + GAP + DETAIL_H;
const TIGHT_H: u32 = BASE_H + GAP + DETAIL_H_TIGHT;

/// How many recent frames the live frame-time graph keeps.
const HISTORY: usize = 172;

/// The texts are put into one of these in turn: the card reads the others,
/// at most a second old.
const UPLOADS: usize = 4;

// Palette (sRGB 0..255).
const BG: [u8; 3] = [18, 20, 25];
const BORDER: [u8; 3] = [56, 62, 74];
const GRAPH_BG: [u8; 3] = [11, 13, 17];
const GRAPH_GRID: [u8; 3] = [44, 48, 58];
const GRAPH_FLOOR: [u8; 3] = [112, 62, 34];
const BAR_BG: [u8; 3] = [34, 38, 46];
const BAR_FILL_LO: [u8; 3] = [88, 212, 232];
const BAR_FILL_HI: [u8; 3] = [116, 178, 252];
const LABEL: [u8; 3] = [108, 178, 252];
const WHITE: [u8; 3] = [240, 243, 248];
const MUTED: [u8; 3] = [170, 178, 192];
const SEP: [u8; 3] = [96, 104, 118];
const GREEN: [u8; 3] = [138, 236, 72];
const YELLOW: [u8; 3] = [245, 208, 66];
const ORANGE: [u8; 3] = [246, 134, 54];
const RED: [u8; 3] = [242, 76, 66];

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PANEL"))
}

/// What the panel shows: nothing, the compact box, or the compact box with the
/// detailed page stacked below it.
const OFF: u8 = 0;
const COMPACT: u8 = 1;
const DETAIL: u8 = 2;
/// Only the one line of frame rate at the top (`VICTORY_FPS_LINE=1`): the
/// resting state of F3's cycle in place of off.
const LINE: u8 = 3;

/// The line's box in the canvas's rows and columns: "FPS: 61.2  16.3 MS" at
/// 2x text plus a margin.
const LINE_W: u32 = 236;
const LINE_H: u32 = 24;

/// `VICTORY_FPS_LINE=1` (the VIctory-NVIDIA repository's name; off unless
/// set): a line of frame rate in the upper left corner while the panel is
/// off. Read once at the start; the F1 menu's FPS AT THE TOP row changes it
/// while the game runs ([`set_line`]). Off, nothing of it runs.
fn line_flag() -> &'static AtomicBool {
    static ON: OnceLock<AtomicBool> = OnceLock::new();
    ON.get_or_init(|| AtomicBool::new(crate::switch::on("VICTORY_FPS_LINE")))
}

fn line_asked() -> bool {
    line_flag().load(Ordering::Relaxed)
}

/// No page asked for by the menu.
const NONE: u8 = u8::MAX;

/// The page the F1 menu asked for since the last frame (`NONE`: none); the next frame
/// switches to it as F3 would.
static WANT: AtomicU8 = AtomicU8::new(NONE);

/// The menu's STATS PANEL row: the panel on (compact), or off (the line, if that is on).
pub(super) fn set_panel(on: bool) {
    let off = if line_asked() { LINE } else { OFF };
    WANT.store(if on { COMPACT } else { off }, Ordering::Relaxed);
}

/// The menu's FPS AT THE TOP row: the line of frame rate, which shows while the panel is off.
pub(super) fn set_line(on: bool) {
    line_flag().store(on, Ordering::Relaxed);
    if matches!(mode().load(Ordering::Relaxed), OFF | LINE) {
        WANT.store(if on { LINE } else { OFF }, Ordering::Relaxed);
    }
}

/// Whether the stats panel (not the line) is shown now.
pub(super) fn panel_on() -> bool {
    matches!(mode().load(Ordering::Relaxed), COMPACT | DETAIL)
}

/// Whether the line is wanted.
pub(super) fn line_on() -> bool {
    line_asked()
}

/// The page shown now (F3 goes compact, compact + detailed, off, compact...).
fn mode() -> &'static AtomicU8 {
    static MODE: OnceLock<AtomicU8> = OnceLock::new();
    MODE.get_or_init(|| AtomicU8::new(if asked() { COMPACT } else if line_asked() { LINE } else { OFF }))
}

/// Whether anything is shown now.
fn shown() -> bool {
    mode().load(Ordering::Relaxed) != OFF
}

/// Which switches are on, read once (the environment does not change).
struct Flags {
    port1: bool,
    port5: bool,
    fused: bool,
    sync_in_place: bool,
}

fn flags() -> &'static Flags {
    static FLAGS: OnceLock<Flags> = OnceLock::new();
    FLAGS.get_or_init(|| Flags {
        port1: crate::port::on(),
        port5: crate::port_cbv::on(),
        fused: crate::switch::on("VICTORY_UNDER_FUSED"),
        sync_in_place: std::env::var_os("VICTORY_SYNC_IN_PLACE").is_some_and(|v| v == "1"),
    })
}

/// F3 was pressed since the last call, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F3)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Seven rows of five dots, the leftmost the highest bit.
#[rustfmt::skip]
pub(super) const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        // More punctuation.
        b'>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        b'<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        b'*' => [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0],
        b'_' => [0, 0, 0, 0, 0, 0, 0b11111],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        b'?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

/// The largest the boxes get (both, stacked) in pixels: what the buffers hold.
const fn size(scale: u32) -> (u32, u32) {
    (BASE_W * scale, FULL_H * scale)
}

/// Height of the detailed box in rows.
const fn detail_h(tight: bool) -> u32 {
    if tight { DETAIL_H_TIGHT } else { DETAIL_H }
}

/// Rows of the canvas painted for a snapshot.
fn canvas_h(s: &Snapshot) -> u32 {
    if s.detailed { BASE_H + GAP + detail_h(s.tight) } else { BASE_H }
}

/// Whether the swap chain is too short (rows) for the boxes with large text.
fn is_tight(height: u32) -> bool {
    height < FULL_H * scale(height)
}

/// Integer scale for the swap-chain height: 1x up to 1440p, 2x at 4K.
fn scale(height: u32) -> u32 {
    if height >= 1800 { 2 } else { 1 }
}

/// Bytes per pixel for a supported swap-chain format.
fn bpp(format: DXGI_FORMAT) -> Option<usize> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM => Some(4),
        DXGI_FORMAT_R16G16B16A16_FLOAT => Some(8),
        _ => None,
    }
}

/// IEEE 754 binary16 encoding for a non-negative float in `[0, 1]`.
fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32 - 127;
    let mant = bits & 0x7f_ffff;
    if exp < -14 {
        return 0;
    }
    let h_exp = ((exp + 15).clamp(0, 31) as u16) << 10;
    let h_mant = (mant >> 13) as u16;
    h_exp | h_mant
}

/// Encodes an RGB colour into `dst` (length == `bpp(format)`).
fn encode(format: DXGI_FORMAT, [r, g, b]: [u8; 3], dst: &mut [u8]) {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => dst[..4].copy_from_slice(&[r, g, b, 0xFF]),
        DXGI_FORMAT_B8G8R8A8_UNORM => dst[..4].copy_from_slice(&[b, g, r, 0xFF]),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let r10 = (u32::from(r) * 1023 / 255) & 0x3FF;
            let g10 = (u32::from(g) * 1023 / 255) & 0x3FF;
            let b10 = (u32::from(b) * 1023 / 255) & 0x3FF;
            let word = r10 | (g10 << 10) | (b10 << 20) | (0x3 << 30);
            dst[..4].copy_from_slice(&word.to_le_bytes());
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT => {
            let to_h = |c: u8| {
                let s = f32::from(c) / 255.0;
                // Linearize roughly for HDR/scRGB swap chains.
                f32_to_f16(s * s)
            };
            dst[0..2].copy_from_slice(&to_h(r).to_le_bytes());
            dst[2..4].copy_from_slice(&to_h(g).to_le_bytes());
            dst[4..6].copy_from_slice(&to_h(b).to_le_bytes());
            dst[6..8].copy_from_slice(&0x3C00u16.to_le_bytes());
        }
        _ => {}
    }
}

/// Simple RGB software canvas in logical coordinates (`BASE_W x BASE_H`).
struct Canvas {
    w: usize,
    h: usize,
    rgb: Vec<[u8; 3]>,
}

impl Canvas {
    fn new(w: u32, h: u32, fill: [u8; 3]) -> Canvas {
        Canvas { w: w as usize, h: h as usize, rgb: vec![fill; (w * h) as usize] }
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
        let x1 = (x + w).min(self.w as u32) as usize;
        let y1 = (y + h).min(self.h as u32) as usize;
        for yy in (y as usize).min(y1)..y1 {
            self.rgb[yy * self.w + (x as usize).min(x1)..yy * self.w + x1].fill(color);
        }
    }

    fn border(&mut self, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
        if w == 0 || h == 0 {
            return;
        }
        self.rect(x, y, w, 1, color);
        self.rect(x, y + h - 1, w, 1, color);
        self.rect(x, y, 1, h, color);
        self.rect(x + w - 1, y, 1, h, color);
    }

    /// Draws `text` at `(x, y)` with integer glyph pixel size `px` (`2` => 10x14).
    /// Returns the ending `x` coordinate.
    fn text(&mut self, mut x: u32, y: u32, px: u32, color: [u8; 3], text: &str) -> u32 {
        let step = (GLYPH.0 + 1) * px;
        for ch in text.bytes() {
            let bits = glyph(ch.to_ascii_uppercase());
            for (row, &mask) in bits.iter().enumerate() {
                if mask == 0 {
                    continue;
                }
                for col in 0..GLYPH.0 {
                    if (mask >> (GLYPH.0 - 1 - col)) & 1 != 0 {
                        self.rect(x + col * px, y + row as u32 * px, px, px, color);
                    }
                }
            }
            x += step;
        }
        x
    }

    /// Draws `text` with `|` separators rendered in `SEP`.
    fn text_sep(&mut self, mut x: u32, y: u32, px: u32, color: [u8; 3], text: &str) -> u32 {
        for (i, part) in text.split('|').enumerate() {
            if i > 0 {
                x = self.text(x, y, px, SEP, "|");
            }
            x = self.text(x, y, px, color, part);
        }
        x
    }

    /// Packs the logical canvas scaled by `scale` into swap-chain bytes.
    fn pack(&self, scale: u32, format: DXGI_FORMAT, pitch: usize) -> Vec<u8> {
        let bytes = bpp(format).unwrap_or(4);
        let s = scale as usize;
        let out_h = self.h * s;
        let mut out = vec![0u8; pitch * out_h];
        let mut enc = [0u8; 8];
        for y in 0..self.h {
            let top = (y * s) * pitch;
            for x in 0..self.w {
                encode(format, self.rgb[y * self.w + x], &mut enc[..bytes]);
                for i in 0..s {
                    let at = top + (x * s + i) * bytes;
                    out[at..at + bytes].copy_from_slice(&enc[..bytes]);
                }
            }
            for i in 1..s {
                out.copy_within(top..top + pitch, top + i * pitch);
            }
        }
        out
    }
}

/// Private committed bytes of the current process.
fn process_private_bytes() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    c.PagefileUsage as u64
}

/// CPU brand name from CPUID (`0x80000002..=0x80000004`), trimmed.
fn cpu_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        #[cfg(target_arch = "x86_64")]
        {
            let mut raw = [0u8; 48];
            for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
                let r = std::arch::x86_64::__cpuid(leaf);
                raw[i * 16..i * 16 + 4].copy_from_slice(&r.eax.to_le_bytes());
                raw[i * 16 + 4..i * 16 + 8].copy_from_slice(&r.ebx.to_le_bytes());
                raw[i * 16 + 8..i * 16 + 12].copy_from_slice(&r.ecx.to_le_bytes());
                raw[i * 16 + 12..i * 16 + 16].copy_from_slice(&r.edx.to_le_bytes());
            }
            let s = String::from_utf8_lossy(&raw);
            let clean = s
                .trim_matches(|c: char| c == '\0' || c.is_whitespace())
                .replace("8-Core Processor", "")
                .replace("16-Core Processor", "")
                .replace("12-Core Processor", "")
                .replace("6-Core Processor", "")
                .replace("Processor", "");
            clean.split_whitespace().collect::<Vec<_>>().join(" ")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            "CPU".to_owned()
        }
    })
}

/// Name and dedicated capacity of the adapter used for this sample.
fn gpu_info(host: &Host) -> (String, Option<u64>) {
    let Some(adapter) = host.adapter.as_ref() else {
        return ("GPU".to_owned(), None);
    };
    // SAFETY: plain DXGI descriptor query.
    let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
        return ("GPU".to_owned(), None);
    };
    let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end]).trim().to_owned();
    (if name.is_empty() { "GPU".to_owned() } else { name }, Some(desc.DedicatedVideoMemory as u64))
}

/// System RAM: `(used_phys, total_phys, used_commit, total_commit)` in bytes.
fn system_memory() -> (u64, u64, u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain sized query.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (0, 0, 0, 0);
    }
    (
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
        m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile),
        m.ullTotalPageFile,
    )
}

/// Per-logical-CPU utilization tracker via `NtQuerySystemInformation(8)`.
#[derive(Default)]
struct CpuMeter {
    prev: Vec<(i64, i64)>,
    total_pct: f32,
    cores_pct: Vec<f32>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SysProcPerfInfo {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupt_count: u32,
    _pad: u32,
}

impl CpuMeter {
    fn sample(&mut self) {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        type NtQuery = unsafe extern "system" fn(u32, *mut u8, u32, *mut u32) -> i32;
        static FN: OnceLock<Option<NtQuery>> = OnceLock::new();
        let query = *FN.get_or_init(|| unsafe {
            let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
            if ntdll.is_null() {
                return None;
            }
            let p = GetProcAddress(ntdll, c"NtQuerySystemInformation".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, NtQuery>(p))
        });
        let Some(query) = query else { return };
        let n = std::thread::available_parallelism().map_or(8, |n| n.get()).min(64);
        let mut buf = vec![SysProcPerfInfo::default(); n];
        let mut ret = 0u32;
        // SystemProcessorPerformanceInformation = 8.
        let status = unsafe {
            query(8, buf.as_mut_ptr().cast(), (buf.len() * size_of::<SysProcPerfInfo>()) as u32, &mut ret)
        };
        if status < 0 {
            return;
        }
        let count = (ret as usize / size_of::<SysProcPerfInfo>()).min(buf.len());
        if count == 0 {
            return;
        }
        let now: Vec<(i64, i64)> = buf[..count].iter().map(|p| (p.idle, p.kernel + p.user)).collect();
        if self.prev.len() == count {
            self.cores_pct.clear();
            let mut sum = 0.0f32;
            for (&(pi, pt), &(ni, nt)) in self.prev.iter().zip(&now) {
                let busy = busy_pct((pi, pt), (ni, nt));
                self.cores_pct.push(busy);
                sum += busy;
            }
            self.total_pct = sum / count as f32;
        }
        self.prev = now;
    }
}

/// The counters read for it. They grow, and go back to 0 with the frame-rate
/// line (right behind a look of ours).
#[derive(Clone, Copy)]
struct Counters([u64; COUNTERS]);

impl Default for Counters {
    fn default() -> Counters {
        Counters([0; COUNTERS])
    }
}

// Places in `Counters` (per frame, `since` gives microseconds, bytes or
// counts, as the host counts them).
const I_WORK: usize = 0; // submitting thread worked, us
const I_IDLE: usize = 1; // card with nothing of ours queued, us
const I_BEHIND: usize = 2; // of that, while the thread worked, us
const I_STOOD: usize = 3; // thread stood waiting for the card, us
const I_BACK_US: usize = 5; // copying back, us
const I_BACK_B: usize = 6; // copying back: bytes that differed
const I_UP_B: usize = 7; // bytes sent up to the card's copies
const I_DROP: usize = 8;
const I_REC: usize = 9; // recording, ns
const I_SENT: usize = 11; // submissions sent ahead (flights)
const I_SETTLES: usize = 12;
const I_SETTLE_US: usize = 13; // waited for the card in settles, us
const I_WHY: usize = 14; // `WHYS` places: us waited, by reason (`LATE_WAITED[2..=10]`)
const WHYS: usize = 9;
const I_HEAP_US: usize = 23; // heaps' records synced, us
const I_HEAP_WAIT: usize = 24; // submissions waited for it, us
const I_HEAP_PAGES: usize = 25;
const I_RF_LOCK: usize = 26; // texture refreshes waiting for another thread's, us
const I_RF_ASK: usize = 27; // asking the write watch and guards, us
const I_RF_HOLD: usize = 28; // waiting for title memory to hold still, us
const I_RF_ALL: usize = 29;
const I_PREP_COPY: usize = 30; // preparing: title memory copies, us
const I_PREP_TEX: usize = 31; // preparing: texture refreshes, us
const I_CMP: usize = 32; // pieces compared on the card
const I_FETCH: usize = 33; // pieces fetched from the card

const I_DROP_WHY: usize = 34; // `VICTORY_DROP_WHY`: 5 places, drops by reason (`draw::DROP_WHY`)

const I_READ: usize = 39; // `VICTORY_SETTLE_WHO`: 5 places, us waited for a title read by kind (`READ_US`)
const I_WATCH: usize = 44; // `VICTORY_WATCH_SHADERS`: 5 places, dispatches of the watched shaders (`draw::WATCHED`)

const COUNTERS: usize = 49;

impl Counters {
    fn now() -> Counters {
        use super::{CARD_CLOCK_US, COPY_BACK, LATE_STATS, LATE_WAITED, PREPARING};
        let get = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        let record_ns = crate::copystat::peek(crate::copystat::C::RecordNs);
        #[cfg(not(feature = "diagnostics"))]
        let record_ns = 0;
        let mut a = [0u64; COUNTERS];
        a[..11].copy_from_slice(&[
            super::worked(),
            get(&CARD_CLOCK_US[0]),
            get(&CARD_CLOCK_US[1]),
            get(&CARD_CLOCK_US[2]),
            get(&PREPARING[3]),
            get(&COPY_BACK[0]),
            get(&COPY_BACK[1]),
            get(&crate::shadow::CARD_STATS[0]),
            crate::draw::dropped_now(),
            record_ns,
            crate::draw::drawn(),
        ]);
        a[I_SENT] = get(&LATE_STATS[0]);
        a[I_SETTLES] = get(&LATE_STATS[1]);
        a[I_SETTLE_US] = get(&LATE_STATS[12]);
        for k in 0..WHYS {
            a[I_WHY + k] = get(&LATE_WAITED[2 + k]);
        }
        let synced = &crate::descriptor::SYNCED;
        a[I_HEAP_US] = get(&synced[3]);
        a[I_HEAP_WAIT] = get(&synced[6]);
        a[I_HEAP_PAGES] = get(&synced[0]);
        let waits = &crate::texture::REFRESH_WAITS;
        a[I_RF_LOCK] = get(&waits[0]);
        a[I_RF_ASK] = get(&waits[1]);
        a[I_RF_HOLD] = get(&waits[2]);
        a[I_RF_ALL] = get(&waits[3]);
        for k in 0..5 {
            a[I_DROP_WHY + k] = get(&crate::draw::DROP_WHY[k]);
        }
        for k in 0..5 {
            a[I_READ + k] = get(&super::READ_US[k]);
            a[I_WATCH + k] = get(&crate::draw::WATCHED[k]);
        }
        a[I_PREP_COPY] = get(&PREPARING[0]);
        a[I_PREP_TEX] = get(&PREPARING[2]);
        a[I_CMP] = get(&crate::shadow::CARD_STATS[2]);
        a[I_FETCH] = get(&crate::shadow::CARD_STATS[3]);
        Counters(a)
    }

    /// What came since `before`, per frame.
    fn since(self, before: Counters, frames: f64) -> [f64; COUNTERS] {
        let mut out = [0.0; COUNTERS];
        for (i, out) in out.iter_mut().enumerate() {
            let (was, is) = (before.0[i], self.0[i]);
            *out = if is >= was { is - was } else { is } as f64 / frames;
        }
        out
    }
}

/// Values read as they are (not counted per frame) for the detailed page.
#[derive(Clone, Copy, Default)]
struct Gauges {
    /// Textures picked by index: queued, due, waiting for memory, partly uploaded, oldest (frames).
    queue: [u64; 5],
    /// Pipelines being made.
    making: u64,
    /// Submissions are sent ahead (flights).
    late: bool,
}

impl Gauges {
    fn now() -> Gauges {
        let queue = std::array::from_fn(|i| crate::draw::HEAP_TEXTURES_QUEUE[i].load(Ordering::Relaxed));
        Gauges { queue, making: crate::pipeline::making(), late: super::late() }
    }
}

/// The place of "TITLE READ" in [`WHY_NAMES`].
const WHY_READ_AT: usize = 4;

const WHY_NAMES: [&str; WHYS] = [
    "SYNC SUBMIT",
    "CARD DONE",
    "VALUE WAIT",
    "SHADER WROTE",
    "TITLE READ",
    "OWN STEP",
    "LISTS FULL",
    "BOTTOM PIPE",
    "FENCE WAIT",
];

fn f1(v: f64) -> String {
    format!("{:.1}", v.clamp(0.0, 999.9))
}

fn onoff(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

/// The detailed page's lines (text, colour), from per-frame counters `c`;
/// times in ms per frame. Every line fits 43 characters.
fn detail_lines(c: &[f64; COUNTERS], g: &Gauges, fl: &Flags, ms: f64, gpu_pct: u32) -> Vec<(String, [u8; 3])> {
    let (work, stood) = (c[I_WORK] / 1e3, c[I_STOOD] / 1e3);
    let thr_pct = (work / ms.max(0.001) * 100.0).clamp(0.0, 999.0);
    let stood_pct = (stood / ms.max(0.001) * 100.0).clamp(0.0, 999.0);
    // The card is the limit when it is nearly always busy or the thread mostly
    // waits for it; the processor when the submitting thread works most of the frame.
    let (bound, bound_col) = if gpu_pct >= 88 || stood_pct >= 30.0 {
        ("GPU", YELLOW)
    } else if thr_pct >= 70.0 {
        ("CPU SUBMIT", ORANGE)
    } else {
        ("OTHER/WAITS", WHITE)
    };
    let hot = |v: f64, limit: f64| if v >= limit { ORANGE } else { WHITE };
    let mut out: Vec<(String, [u8; 3])> = Vec::with_capacity(12);
    out.push((format!("BOUND {bound} | CARD {gpu_pct}% | THR {thr_pct:.0}%"), bound_col));
    out.push((format!("THR WORK {} | WAIT CARD {} MS", f1(work), f1(stood)), hot(stood, 4.0)));
    out.push((
        format!("CARD IDLE {} | BEHIND US {} MS", f1(c[I_IDLE] / 1e3), f1(c[I_BEHIND] / 1e3)),
        hot(c[I_BEHIND] / 1e3, 4.0),
    ));
    out.push((
        format!(
            "PREP COPY {} | TEX {} | BACK {} MS",
            f1(c[I_PREP_COPY] / 1e3),
            f1(c[I_PREP_TEX] / 1e3),
            f1(c[I_BACK_US] / 1e3)
        ),
        hot((c[I_PREP_COPY] + c[I_PREP_TEX] + c[I_BACK_US]) / 1e3, 6.0),
    ));
    out.push((
        format!(
            "DIFF {} | UP {} MB | CMP {} | FET {}",
            f1((c[I_BACK_B] / 1e6).min(99.9)),
            f1((c[I_UP_B] / 1e6).min(99.9)),
            (c[I_CMP].round() as u64).min(999),
            (c[I_FETCH].round() as u64).min(999)
        ),
        WHITE,
    ));
    if g.late {
        out.push((
            format!(
                "SENT {} | SETTLE {} | WAIT {} MS",
                f1(c[I_SENT]),
                f1(c[I_SETTLES]),
                f1(c[I_SETTLE_US] / 1e3)
            ),
            hot(c[I_SETTLE_US] / 1e3, 3.0),
        ));
        let (top, us) = (0..WHYS).map(|k| (k, c[I_WHY + k])).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let ms2 = |us: f64| {
            let v = us / 1e3;
            if v >= 10.0 { format!("{:.0}", v.min(999.0)) } else { format!("{v:.1}") }
        };
        out.push(if us < 50.0 {
            ("TOP SETTLE NONE".to_owned(), MUTED)
        } else if top == WHY_READ_AT && super::settle_who() {
            // Loop 5: the title read by what read it (copy, fill, texture, placed copy, card copy).
            let r = |k: usize| ms2(c[I_READ + k]);
            (format!("RD BUF {} FIL {} TEX {} PLC {} CRD {}", r(0), r(1), r(2), r(3), r(4)), ORANGE)
        } else {
            (format!("TOP SETTLE {} {} MS", WHY_NAMES[top], f1(us / 1e3)), hot(us / 1e3, 2.0))
        });
    } else {
        out.push(("FLIGHTS OFF".to_owned(), MUTED));
        out.push(("TOP SETTLE N/A".to_owned(), MUTED));
    }
    out.push((
        format!(
            "HEAP SYNC {} | WAIT {} MS | PG {:.0}",
            f1(c[I_HEAP_US] / 1e3),
            f1(c[I_HEAP_WAIT] / 1e3),
            c[I_HEAP_PAGES].min(999.0)
        ),
        hot(c[I_HEAP_WAIT] / 1e3, 1.0),
    ));
    out.push((
        format!(
            "TEX REF {} | ASK {} | HOLD {} MS",
            f1(c[I_RF_ALL] / 1e3),
            f1(c[I_RF_ASK] / 1e3),
            f1(c[I_RF_HOLD] / 1e3)
        ),
        hot((c[I_RF_LOCK] + c[I_RF_ASK] + c[I_RF_HOLD]) / 1e3, 2.0),
    ));
    out.push((
        format!(
            "TEX QUEUE {} | DUE {} | UNMAPPED {}",
            g.queue[0].min(9999),
            g.queue[1].min(9999),
            g.queue[2].min(9999)
        ),
        hot(g.queue[1] as f64, 50.0),
    ));
    out.push((
        format!("PIPES {} | DROP {} | REC {} MS", g.making.min(999), (c[I_DROP].round() as u64).min(99_999), f1(c[I_REC] / 1e6)),
        hot(g.making as f64, 1.0),
    ));
    if crate::draw::drop_why() {
        // Loop 4: the drops by reason (RT = ray-tracing builder stages while it is off, OUT =
        // left out on purpose, MK = pipeline still being made, NO = does not translate,
        // OT = other), in place of the switches line.
        let d = |k: usize| (c[I_DROP_WHY + k].round() as u64).min(9999);
        out.push((format!("RT {} OUT {} MK {} NO {} OT {}", d(0), d(1), d(2), d(3), d(4)), hot((d(2) + d(3)) as f64, 1.0)));
        return out;
    }
    if let Some(names) = crate::draw::watched_names() {
        // Loop 5: dispatches per frame of the shaders `VICTORY_WATCH_SHADERS` names (the first
        // four hex digits of each hash), in place of the switches line.
        let mut text = String::new();
        for (k, name) in names.iter().take(4).enumerate() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&format!("{} {:.1}", &name[..4.min(name.len())], c[I_WATCH + k].min(99.9)));
        }
        out.push((text, WHITE));
        return out;
    }
    out.push((
        format!(
            "P1 {} | P5 {} | FUSED {} | SYNC {}",
            onoff(fl.port1),
            onoff(fl.port5),
            onoff(fl.fused),
            onoff(fl.sync_in_place)
        ),
        MUTED,
    ));
    out
}

/// Snapshot of data rendered onto the HUD canvas.
struct Snapshot {
    fps: f64,
    frame_ms: f64,
    gpu_ms: f64,
    gpu_pct: u32,
    submit_ms: f64,
    low1_fps: f64,
    max_ms: f64,
    draws: u64,
    dropped: u64,
    width: u32,
    height: u32,
    gpu_name: String,
    // Byte counts. A failed query is distinct from a measured zero.
    vram_local: Option<(u64, u64)>, // process usage, OS budget
    vram_dedicated: Option<u64>,    // adapter capacity
    vram_shared: Option<u64>,       // process non-local usage
    vram_rt_gb: f64,
    vram_tex_gb: f64,
    vram_buf_gb: f64,
    vram_bvh_gb: f64,
    vram_other: Option<u64>,
    cpu_name: String,
    cpu_pct: f32,
    cores_pct: Vec<f32>,
    proc_ram_gb: f64,
    sys_ram_used_gb: f64,
    sys_ram_total_gb: f64,
    sys_commit_gb: f64,
    /// The system's commit limit (RAM + page files), shown with `VICTORY_PANEL_COMMIT=1`.
    sys_commit_limit_gb: f64,
    history_ms: Vec<f32>,
    /// The detailed box is shown below the compact one (F3), with these lines.
    detailed: bool,
    /// ... in its small form (a short window).
    tight: bool,
    detail: Vec<(String, [u8; 3])>,
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

fn display_gib(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "N/A".to_owned(), |n| format!("{:.1}", gib(n)))
}

fn video_memory_lines(
    local: Option<(u64, u64)>,
    dedicated: Option<u64>,
    shared: Option<u64>,
) -> [String; 2] {
    [
        format!(
            "LOCAL {} | BUDGET {} GiB",
            display_gib(local.map(|s| s.0)),
            display_gib(local.map(|s| s.1)),
        ),
        format!("DED CAP {} | SHARED {} GiB", display_gib(dedicated), display_gib(shared)),
    ]
}

fn fps_color(fps: f64) -> [u8; 3] {
    if fps >= 25.0 {
        GREEN
    } else if fps >= 14.0 {
        YELLOW
    } else {
        ORANGE
    }
}

fn frametime_color(ms: f32) -> [u8; 3] {
    if ms <= 38.0 {
        GREEN
    } else if ms <= 72.0 {
        YELLOW
    } else if ms <= 115.0 {
        ORANGE
    } else {
        RED
    }
}

fn trunc(s: &str, max: usize) -> String {
    if s.len() <= max { s.to_owned() } else { s[..max].to_owned() }
}

/// Paints the full colour HUD canvas.
fn paint_hud(s: &Snapshot) -> Canvas {
    let mut c = Canvas::new(BASE_W, canvas_h(s), BG);
    c.border(0, 0, BASE_W, BASE_H, BORDER);
    paint_header(&mut c, s);
    paint_compact(&mut c, s);
    if s.detailed {
        paint_detail(&mut c, s);
    }
    c
}

/// The detailed box: the lines of [`detail_lines`], in a box of its own below
/// the compact one.
fn paint_detail(c: &mut Canvas, s: &Snapshot) {
    let y0 = BASE_H + GAP;
    let h = detail_h(s.tight);
    c.border(0, y0, BASE_W, h, BORDER);
    let (px, step, top) = if s.tight { (1, 10, 6) } else { (2, 20, 10) };
    for (i, (line, color)) in s.detail.iter().enumerate() {
        c.text_sep(14, y0 + top + i as u32 * step, px, *color, &trunc(line, 43));
    }
    c.text(14, y0 + h - 16, 1, MUTED, "F3 CYCLES COMPACT / COMPACT + DETAIL / OFF");
}

/// The three header rows both pages start with.
fn paint_header(c: &mut Canvas, s: &Snapshot) {
    // 1. Large coloured FPS header.
    let fps_str = format!("{:.0} FPS", s.fps.round());
    c.text(14, 12, 4, fps_color(s.fps), &fps_str);
    // Subtle FPS decimal & ms badge on the right of the header.
    let badge = format!("{:.1} FPS", s.fps);
    c.text(BASE_W - 14 - badge.len() as u32 * 12, 24, 2, MUTED, &badge);

    // 2. Resolution | draws | GPU ms.
    let row2 = format!("{}X{} | {} DRAWS | GPU {:.1}MS", s.width, s.height, s.draws, s.gpu_ms);
    c.text_sep(14, 48, 2, WHITE, &trunc(&row2, 43));

    // 3. Frame | submit | 1% low | max.
    let row3 = format!(
        "FRAME {:.1} | SUB {:.1} | 1% {:.0} | MAX {:.0}",
        s.frame_ms, s.submit_ms, s.low1_fps, s.max_ms
    );
    c.text_sep(14, 68, 2, MUTED, &trunc(&row3, 43));
}

/// The compact page: graph, memory and CPU rows.
fn paint_compact(c: &mut Canvas, s: &Snapshot) {
    // 4. Live frame-time sparkline graph.
    let (gx, gy, gw, gh) = (12u32, 90u32, BASE_W - 24, 76u32);
    c.rect(gx, gy, gw, gh, GRAPH_BG);
    c.border(gx, gy, gw, gh, BORDER);

    // Scale graph ceiling dynamically (min 100 ms, up to 200 ms if spikes exist).
    let peak = s.history_ms.iter().copied().fold(100.0f32, f32::max).min(220.0);
    let max_scale = if peak > 140.0 { 200.0 } else if peak > 90.0 { 133.0 } else { 100.0 };

    // Reference lines at 33 ms (30 FPS) and 66 ms (15 FPS).
    for &ref_ms in &[33.3f32, 66.7f32] {
        if ref_ms < max_scale {
            let ly = gy + gh - 2 - ((ref_ms / max_scale) * (gh - 4) as f32) as u32;
            c.rect(gx + 1, ly, gw - 2, 1, GRAPH_GRID);
            c.text(gx + 4, ly.saturating_sub(8), 1, MUTED, &format!("{:.0}", ref_ms));
        }
    }

    // Bars (3 px wide each, right-aligned so newest frame is on the right).
    let bar_w = 3u32;
    let slots = (gw - 4) / bar_w;
    let n = s.history_ms.len().min(slots as usize);
    let start_x = gx + gw - 2 - (n as u32) * bar_w;
    for (i, &ms) in s.history_ms[s.history_ms.len() - n..].iter().enumerate() {
        let frac = (ms / max_scale).clamp(0.02, 1.0);
        let h = ((frac * (gh - 4) as f32) as u32).max(2);
        let bx = start_x + i as u32 * bar_w;
        let by = gy + gh - 2 - h;
        let top_col = frametime_color(ms);
        // Warm base fill + crisp coloured cap/spike (matches reference style).
        let cap = h.min(if ms > 72.0 { h } else { 5 });
        if h > cap {
            c.rect(bx, by + cap, bar_w - 1, h - cap, GRAPH_FLOOR);
        }
        c.rect(bx, by, bar_w - 1, cap, top_col);
    }

    // 5. Hardware & memory rows.
    let val_x = 104u32;
    let max_chars = ((BASE_W - val_x - 10) / 12) as usize;

    // GPU
    c.text(14, 176, 2, LABEL, "GPU");
    let gpu_line = format!("{} {}%", trunc(&s.gpu_name, max_chars.saturating_sub(5)), s.gpu_pct);
    c.text(val_x, 176, 2, WHITE, &trunc(&gpu_line, max_chars));

    // VRAM
    c.text(14, 196, 2, LABEL, "VRAM");
    let near_budget = s.vram_local.is_some_and(|(used, budget)| {
        budget != 0 && used as f64 / budget as f64 >= 0.92
    });
    let [local, capacity] = video_memory_lines(s.vram_local, s.vram_dedicated, s.vram_shared);
    c.text_sep(val_x, 196, 2, if near_budget { ORANGE } else { WHITE }, &local);
    c.text_sep(val_x, 216, 2, WHITE, &capacity);

    // VRAM breakdown (Render Targets | Textures/Pool | Card Buffers | BVH Arenas | Other/Driver)
    let vram_detail = format!(
        "RT {:.1} | TX {:.1} | BF {:.1} | BV {:.1} | O {}",
        s.vram_rt_gb, s.vram_tex_gb, s.vram_buf_gb, s.vram_bvh_gb, display_gib(s.vram_other)
    );
    c.text_sep(14, 236, 2, MUTED, &trunc(&vram_detail, 43));

    // CPU + per-core bars
    c.text(14, 256, 2, LABEL, "CPU");
    let cpu_line = format!("{} {:.0}%", trunc(&s.cpu_name, max_chars.saturating_sub(5)), s.cpu_pct);
    c.text(val_x, 256, 2, WHITE, &trunc(&cpu_line, max_chars));

    let cores = s.cores_pct.len().clamp(1, 32);
    let area_w = BASE_W - val_x - 14;
    let gap = 2u32;
    let cw = ((area_w + gap) / cores as u32).saturating_sub(gap).max(4);
    let bar_h = 22u32;
    let bar_y = 276u32;
    for (i, &pct) in s.cores_pct.iter().take(cores).enumerate() {
        let bx = val_x + i as u32 * (cw + gap);
        c.rect(bx, bar_y, cw, bar_h, BAR_BG);
        let fh = ((pct / 100.0) * bar_h as f32).round() as u32;
        if fh > 0 {
            let fh = fh.min(bar_h);
            let col = if pct >= 85.0 { BAR_FILL_HI } else { BAR_FILL_LO };
            c.rect(bx, bar_y + bar_h - fh, cw, fh, col);
        }
    }

    // VICTORY
    c.text(14, 308, 2, LABEL, "VICTORY");
    let vic_line = format!("COMMIT {:.1} GiB | DROP {}", s.proc_ram_gb, s.dropped);
    c.text_sep(val_x, 308, 2, WHITE, &trunc(&vic_line, max_chars));

    // RAM
    c.text(14, 328, 2, LABEL, "RAM");
    // Loop 4, `VICTORY_PANEL_COMMIT=1`: the commit charge against its limit (and what is left),
    // the number that throttles the texture uploads (`residency::critical_commit`).
    static SHOW_LIMIT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let show_limit = *SHOW_LIMIT.get_or_init(|| std::env::var_os("VICTORY_PANEL_COMMIT").is_some_and(|v| v == "1"));
    let ram_line = if show_limit && s.sys_commit_limit_gb > 0.0 {
        format!(
            "{:.0}/{:.0} GiB | CMT {:.1}/{:.1} L{:.1}",
            s.sys_ram_used_gb,
            s.sys_ram_total_gb,
            s.sys_commit_gb,
            s.sys_commit_limit_gb,
            (s.sys_commit_limit_gb - s.sys_commit_gb).max(0.0)
        )
    } else {
        format!(
            "{:.1}/{:.1} GiB | CMT {:.1}",
            s.sys_ram_used_gb, s.sys_ram_total_gb, s.sys_commit_gb
        )
    };
    c.text_sep(val_x, 328, 2, WHITE, &trunc(&ram_line, max_chars));
}

/// The buffers of a box that size and format.
struct Buffers {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    /// The upload written last.
    turn: usize,
    /// It is not in the card's buffer yet.
    fresh: bool,
    /// `card` has already been copied into once and now sits in `COPY_SOURCE`.
    uploaded: bool,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Buffers {}

impl Buffers {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Buffers> {
        let (width, height) = size(scale);
        let pitch = (width * bpp(format)? as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut card: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut card)
                .ok()?;
        }
        Some(Buffers { format, scale, pitch, uploads, card: card?, turn: 0, fresh: false, uploaded: false })
    }

    fn write(&mut self, snap: &Snapshot) {
        self.put(&paint_hud(snap));
    }

    /// The line of frame rate alone (`LINE_W` x `LINE_H` rows).
    fn write_line(&mut self, (fps, ms): (f64, f64)) {
        let mut c = Canvas::new(LINE_W, LINE_H, BG);
        c.border(0, 0, LINE_W, LINE_H, BORDER);
        let x = c.text(6, 5, 2, fps_color(fps), &format!("FPS: {fps:.1}"));
        c.text(x + 12, 5, 2, MUTED, &format!("{ms:.1} MS"));
        self.put(&c);
    }

    fn put(&mut self, canvas: &Canvas) {
        let picture = canvas.pack(self.scale, self.format, self.pitch as usize);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the card read a second or more ago.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), self.uploads[self.turn].1, picture.len()) };
        self.fresh = true;
    }
}

/// The panel of a presenter.
pub(super) struct Panel {
    since: Instant,
    frames: u32,
    last: Instant,
    worst: f64,
    /// What this took since the last text.
    cost: Duration,
    before: Counters,
    history: VecDeque<f32>,
    cpu: CpuMeter,
    last_size: (u32, u32),
    snap: Option<Snapshot>,
    /// The line's (frame rate, frame time in ms), made twice a second.
    line: Option<(f64, f64)>,
    changed: bool,
    buffers: Option<Buffers>,
    failed: bool,
}

impl Panel {
    pub(super) fn new() -> Panel {
        let now = Instant::now();
        Panel {
            since: now,
            frames: 0,
            last: now,
            worst: 0.0,
            cost: Duration::ZERO,
            before: Counters::default(),
            history: VecDeque::with_capacity(HISTORY),
            cpu: CpuMeter::default(),
            last_size: (0, 0),
            snap: None,
            line: None,
            changed: false,
            buffers: None,
            failed: false,
        }
    }

    /// A frame was presented; `line`: the counters go back to 0 right behind
    /// this call. (Not shown it asks for the key's state and no more.)
    pub(super) fn frame(&mut self, line: bool) {
        let key = pressed();
        let want = WANT.swap(NONE, Ordering::Relaxed);
        if key || want != NONE {
            let next = if want != NONE {
                want
            } else {
                match mode().load(Ordering::Relaxed) {
                    OFF => COMPACT,
                    COMPACT => DETAIL,
                    LINE => COMPACT,
                    _ if line_asked() => LINE,
                    _ => OFF,
                }
            };
            mode().store(next, Ordering::Relaxed);
            (self.since, self.last, self.frames) = (Instant::now(), Instant::now(), 0);
            if let Some(snap) = self.snap.as_mut() {
                snap.detailed = next == DETAIL;
            }
            self.changed = true;
        }
        if !shown() {
            self.frames = 0;
            return;
        }
        let now = Instant::now();
        if mode().load(Ordering::Relaxed) == LINE {
            // Only the frame rate: no counters, memory or core queries.
            let stale = now - self.last > 2 * EVERY;
            self.last = now;
            if stale {
                (self.since, self.frames) = (now, 0);
                return;
            }
            self.frames += 1;
            let elapsed = now - self.since;
            if elapsed >= EVERY {
                let ms = elapsed.as_secs_f64() * 1e3 / f64::from(self.frames);
                self.line = Some((1e3 / ms.max(0.001), ms));
                self.changed = true;
                (self.since, self.frames) = (now, 0);
            }
            return;
        }
        let dt_ms = (now - self.last).as_secs_f64() * 1e3;
        if self.frames == 0 && now - self.last > 2 * EVERY {
            (self.since, self.last, self.worst, self.before) = (now, now, 0.0, Counters::now());
            self.frames = 0;
            self.cpu.sample();
        } else {
            if self.history.len() == HISTORY {
                self.history.pop_front();
            }
            self.history.push_back(dt_ms as f32);
            self.worst = self.worst.max(dt_ms);
            self.last = now;
        }
        self.frames += 1;
        let elapsed = now - self.since;
        if elapsed < EVERY && !(line && elapsed * 2 >= EVERY) {
            return;
        }
        let Some(host) = super::host() else { return };
        self.cpu.sample();
        let frames = f64::from(self.frames);
        let counters = Counters::now();
        let c = counters.since(self.before, frames);
        self.before = counters;

        let ms = elapsed.as_secs_f64() * 1e3 / frames;
        let fps = 1e3 / ms.max(0.001);
        let idle = (c[1] / 1e3).min(ms);
        let gpu_ms = (ms - idle).max(0.0);
        let gpu_pct = ((gpu_ms / ms.max(0.001)) * 100.0).clamp(0.0, 100.0).round() as u32;
        let submit_ms = c[0] / 1e3;

        // 1% low FPS from recent history.
        let low1_fps = if !self.history.is_empty() {
            let mut sorted: Vec<f32> = self.history.iter().copied().collect();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let idx = (sorted.len() * 99 / 100).min(sorted.len() - 1);
            1e3 / f64::from(sorted[idx]).max(0.001)
        } else {
            fps
        };

        let private = process_private_bytes();
        let [local, shared] = host.sample_video_memory();
        let all_tex = crate::resource::HOST_TEXTURES[1].load(Ordering::Relaxed);
        let filled_tex = crate::resource::KINDS[1].load(Ordering::Relaxed);
        let rt_bytes = all_tex.saturating_sub(filled_tex);
        let pool_bytes = crate::pool::memory()[0] << 20;
        let tex_bytes = filled_tex.max(pool_bytes) + crate::tiles::given_total();
        let [buf_bytes, bvh_bytes] = crate::shadow::vram_breakdown();
        let known = rt_bytes + tex_bytes + buf_bytes + bvh_bytes;
        let other = local.map(|s| s.CurrentUsage.saturating_sub(known));
        let (sys_used, sys_total, sys_commit, sys_commit_limit) = system_memory();
        let (gpu_name, dedicated) = gpu_info(host);
        let detailed = mode().load(Ordering::Relaxed) == DETAIL;

        self.snap = Some(Snapshot {
            fps,
            frame_ms: ms,
            gpu_ms,
            gpu_pct,
            submit_ms,
            low1_fps,
            max_ms: self.worst,
            draws: c[10].round() as u64,
            dropped: c[8].round() as u64,
            width: self.last_size.0,
            height: self.last_size.1,
            gpu_name,
            vram_local: local.map(|s| (s.CurrentUsage, s.Budget)),
            vram_dedicated: dedicated,
            vram_shared: shared.map(|s| s.CurrentUsage),
            vram_rt_gb: gib(rt_bytes),
            vram_tex_gb: gib(tex_bytes),
            vram_buf_gb: gib(buf_bytes),
            vram_bvh_gb: gib(bvh_bytes),
            vram_other: other,
            cpu_name: cpu_name().to_owned(),
            cpu_pct: self.cpu.total_pct,
            cores_pct: self.cpu.cores_pct.clone(),
            proc_ram_gb: gib(private),
            sys_ram_used_gb: gib(sys_used),
            sys_ram_total_gb: gib(sys_total),
            sys_commit_gb: gib(sys_commit),
            sys_commit_limit_gb: gib(sys_commit_limit),
            history_ms: self.history.iter().copied().collect(),
            detailed,
            tight: is_tight(self.last_size.1),
            detail: if detailed { detail_lines(&c, &Gauges::now(), flags(), ms, gpu_pct) } else { Vec::new() },
        });
        self.changed = true;
        (self.since, self.frames, self.worst) = (now, 0, 0.0);
        self.cost = now.elapsed();
    }

    /// Records the copy of the box onto `back`, a buffer of the swap chain of
    /// that size and format in the state to be copied into.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        self.last_size = (width, height);
        if !shown() || self.failed {
            return;
        }
        let line = mode().load(Ordering::Relaxed) == LINE;
        let snap = self.snap.as_ref();
        if line && self.line.is_none() || !line && snap.is_none() {
            return;
        }
        let began = Instant::now();
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let scale = scale(height);
        if self.buffers.as_ref().is_none_or(|b| (b.format, b.scale) != (format, scale)) {
            // (What the card may still read stays: a picture's size changes once or twice in a run.)
            std::mem::forget(self.buffers.take());
            self.buffers = Buffers::new(host, format, scale);
            self.failed = self.buffers.is_none();
            self.changed = true;
        }
        let Some(buffers) = &mut self.buffers else { return };
        if std::mem::take(&mut self.changed) {
            match (line, self.line, snap) {
                (true, Some(l), _) => buffers.write_line(l),
                (false, _, Some(snap)) => buffers.write(snap),
                _ => {}
            }
        }
        let (w, h) = size(scale);
        // The boxes to copy: (first row, rows, columns) in the picture's units.
        let boxes: Vec<(u32, u32, u32)> = match (line, snap) {
            (true, _) => vec![(0, LINE_H, LINE_W)],
            (false, Some(snap)) => {
                let compact = (0, BASE_H, BASE_W);
                let below = (BASE_H + GAP, detail_h(snap.tight), BASE_W);
                if snap.detailed { vec![compact, below] } else { vec![compact] }
            }
            _ => return,
        };
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if std::mem::take(&mut buffers.fresh) {
                if buffers.uploaded {
                    list.ResourceBarrier(&[transition(
                        &buffers.card,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                    )]);
                }
                list.CopyResource(&buffers.card, &buffers.uploads[buffers.turn].0);
                list.ResourceBarrier(&[transition(
                    &buffers.card,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                buffers.uploaded = true;
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffers.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: buffers.pitch,
                        },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            for &(first, rows, cols) in &boxes {
                let (top, bottom) = (first * scale, ((first + rows) * scale).min(h).min(height));
                if top >= bottom {
                    continue;
                }
                let part = D3D12_BOX {
                    left: 0,
                    top,
                    front: 0,
                    right: (cols * scale).min(w).min(width),
                    bottom,
                    back: 1,
                };
                list.CopyTextureRegion(&to, 0, top, 0, &from, Some(&part));
            }
        }
        self.cost += began.elapsed();
    }
}

/// How busy a core was between two reads of its (idle, kernel + user)
/// counters, in percent. A core's counters can step back between two
/// reads (seen on a Ryzen 7 7700): that reads as idle rather than making
/// `clamp(0, negative)` panic on the submitting thread.
fn busy_pct((pi, pt): (i64, i64), (ni, nt): (i64, i64)) -> f32 {
    let span = nt - pt;
    if span <= 0 {
        return 0.0;
    }
    let di = (ni - pi).clamp(0, span) as f32;
    ((1.0 - di / span as f32) * 100.0).clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character the HUD uses has its own picture, and no two look alike.
    #[test]
    fn characters_differ() {
        let used: Vec<u8> = (b'0'..=b'9').chain(b'A'..=b'Z').chain(*b"./-|%: ").collect();
        for (i, a) in used.iter().enumerate() {
            assert_ne!(glyph(*a), glyph(b'#'), "{} has a picture", *a as char);
            assert!(glyph(*a).iter().all(|row| row >> GLYPH.0 == 0));
            for b in &used[i + 1..] {
                assert_ne!(glyph(*a), glyph(*b), "{} {}", *a as char, *b as char);
            }
        }
    }

    #[test]
    fn video_memory_keeps_budget_capacity_and_usage_distinct() {
        let lines = video_memory_lines(Some((17 << 30, 16 << 30)), Some(24 << 30), Some(1 << 29));
        assert_eq!(lines, ["LOCAL 17.0 | BUDGET 16.0 GiB", "DED CAP 24.0 | SHARED 0.5 GiB"]);
        let width = (BASE_W - 104 - 10) / 12;
        let large = video_memory_lines(Some((512 << 30, 256 << 30)), Some(768 << 30), Some(128 << 30));
        for line in large {
            assert!(line.len() <= width as usize, "{line}");
        }
    }

    #[test]
    fn missing_video_memory_samples_stay_unknown() {
        assert_eq!(
            video_memory_lines(None, Some(0), Some(0)),
            ["LOCAL N/A | BUDGET N/A GiB", "DED CAP 0.0 | SHARED 0.0 GiB"],
        );
        assert_eq!(
            video_memory_lines(Some((0, 1 << 30)), None, None),
            ["LOCAL 0.0 | BUDGET 1.0 GiB", "DED CAP N/A | SHARED N/A GiB"],
        );
    }

    #[test]
    fn a_box_is_painted() {
        let snap = Snapshot {
            fps: 32.0,
            frame_ms: 31.2,
            gpu_ms: 28.7,
            gpu_pct: 92,
            submit_ms: 19.8,
            low1_fps: 14.0,
            max_ms: 95.0,
            draws: 8903,
            dropped: 0,
            width: 2560,
            height: 1440,
            gpu_name: "AMD RADEON RX 9070 XT".into(),
            vram_local: Some((11 << 30, 13 << 30)),
            vram_dedicated: Some(16 << 30),
            vram_shared: Some(4 << 30),
            vram_rt_gb: 2.8,
            vram_tex_gb: 3.5,
            vram_buf_gb: 1.2,
            vram_bvh_gb: 0.8,
            vram_other: Some(3 << 30),
            cpu_name: "AMD RYZEN 7 9800X3D".into(),
            cpu_pct: 34.0,
            cores_pct: vec![60.0, 40.0, 90.0, 20.0],
            proc_ram_gb: 32.4,
            sys_ram_used_gb: 41.2,
            sys_ram_total_gb: 61.4,
            sys_commit_gb: 48.0,
            sys_commit_limit_gb: 64.0,
            history_ms: vec![28.0, 31.0, 85.0, 32.0],
            detailed: false,
            tight: false,
            detail: Vec::new(),
        };
        let canvas = paint_hud(&snap);
        assert_eq!(canvas.h as u32, BASE_H);
        let stacked = Snapshot { detailed: true, detail: worst_case_lines(), ..snap };
        let both = paint_hud(&stacked);
        assert_eq!(both.h as u32, FULL_H);
        // The detailed box starts under the compact one, with the gap between.
        let at = |c: &Canvas, y: u32| c.rgb[y as usize * c.w];
        assert_eq!(at(&both, BASE_H + GAP), BORDER);
        let small = paint_hud(&Snapshot { tight: true, ..stacked });
        assert_eq!(small.h as u32, TIGHT_H);
        assert!(TIGHT_H < FULL_H && FULL_H * 2 < 2160);
        for scale in [1u32, 2] {
            let (width, _) = size(scale);
            let height = BASE_H * scale;
            let pitch = (width * 4).next_multiple_of(256) as usize;
            let packed = canvas.pack(scale, DXGI_FORMAT_R10G10B10A2_UNORM, pitch);
            assert_eq!(packed.len(), pitch * height as usize);
            let mut border = [0u8; 4];
            encode(DXGI_FORMAT_R10G10B10A2_UNORM, BORDER, &mut border);
            assert_eq!(&packed[0..4], &border);
        }
    }

    fn worst_case_lines() -> Vec<(String, [u8; 3])> {
        let big = [123_456_789.0; COUNTERS];
        let g = Gauges { queue: [99_999; 5], making: 99_999, late: true };
        let fl = Flags { port1: true, port5: true, fused: true, sync_in_place: true };
        detail_lines(&big, &g, &fl, 999.0, 100)
    }

    /// Lines of the detailed page fit the box, use only drawn characters and are at most 12.
    #[test]
    fn detail_lines_fit_the_box() {
        let lines = worst_case_lines();
        assert!(lines.len() <= 12, "{}", lines.len());
        for (line, _) in &lines {
            assert!(line.len() <= 43, "{line}");
            for ch in line.bytes() {
                assert_ne!(glyph(ch.to_ascii_uppercase()), glyph(b'#'), "{line}");
            }
        }
        let calm = detail_lines(&[0.0; COUNTERS], &Gauges::default(), &Flags { port1: false, port5: false, fused: false, sync_in_place: false }, 30.0, 40);
        assert!(calm.iter().all(|(l, _)| l.len() <= 43));
        assert!(calm[0].0.starts_with("BOUND OTHER/WAITS"));
    }

    #[test]
    fn counters_that_went_back_to_nothing_count_from_there() {
        let (mut a, mut b) = (Counters::default(), Counters::default());
        (a.0[0], b.0[0]) = (10, 30);
        (a.0[1], b.0[1]) = (50, 20);
        let c = b.since(a, 10.0);
        assert_eq!((c[0], c[1]), (2.0, 2.0));
    }
}

#[cfg(test)]
mod busy_tests {
    use super::busy_pct;

    #[test]
    fn busy_is_the_share_of_time_not_idle() {
        assert_eq!(busy_pct((0, 0), (25, 100)), 75.0);
        assert_eq!(busy_pct((0, 0), (100, 100)), 0.0);
    }

    #[test]
    fn counters_that_step_back_do_not_panic() {
        assert_eq!(busy_pct((10, 156_250), (10, 0)), 0.0);
        assert_eq!(busy_pct((500, 1_000), (400, 900)), 0.0);
        assert_eq!(busy_pct((500, 1_000), (400, 1_100)), 100.0);
    }
}
