//! The F1 settings menu. F1 shows and hides it while our window has the focus; Up/Down pick a
//! row, Left/Right change it (Enter too), Esc or F1 closes. A choice is saved at once in
//! `%LOCALAPPDATA%\VIctory\menu-settings.txt` (`crate::menu_settings`) and the next start applies
//! it OVER the start screen's choices (menu F1 > start screen). Rows marked LIVE apply on the
//! spot; the others show `*` and apply at the next start. Rows of what this emulator does not
//! implement (DLSS, frame generation, MFG unlocker, DLSS model) are listed dim, say NOT
//! IMPLEMENTED, and never change or save anything.
//!
//! While it is shown the title sees no keyboard and no mouse from this PC and the cursor is free
//! (`crate::SETTINGS_MENU_OPEN`, read by `victory-hle`'s `gameinput`); a pad still works. Closed
//! it costs one thread that looks at F1 every 25 ms and nothing per frame beyond an atomic load;
//! nothing is allocated or drawn until it is opened.
//!
//! Drawn as the stats panel is: dot letters (`font.rs`) in a box in the middle of the picture,
//! copied onto the swap chain's buffer at the present.
//!
//! Ported from `crates/victory-gpu/src/host/menu.rs` of the VIctory-NVIDIA repository
//! (trustno1-coder, GPL-3.0-or-later; clone 9ce3cf9): the screen's layout and texts, the key
//! thread, the row/value model, the drawing and the KEY BINDINGS list are its; the rows, the
//! file and what each row sets are this project's (several variables per row, dim rows, the
//! start-screen precedence, live panel and FPS box, `input.ini` for the bindings).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_F1, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::font::{colours, glyph};
use super::{Host, HostList, panel, transition};
use crate::menu_settings as file;

const GLYPH: (u32, u32) = (5, 7);
const CELL: (u32, u32) = (6, 9);
const COLUMNS: u32 = 60;
/// Lines of the box: a title, a help line, a blank, the rows shown, a blank, what the row picked
/// does (three lines), a note and the link.
const ROWS: usize = 20;
const LINES: u32 = ROWS as u32 + 9;
const RIM: u32 = 4;
const UPLOADS: usize = 4;
/// The last line of the box: where the menu comes from.
const REPO: &str = "MENU FROM GITHUB.COM/TRUSTNO1-CODER/VICTORY-NVIDIA";
const FOOTER: &str = "* = CHANGED: APPLIES AT THE NEXT START UNLESS LIVE";
/// The note after the first Enter on RESET: the second one does it.
const CONFIRM_RESET: &str = "ENTER AGAIN: ARCHIVE THE IN-GAME OVERRIDES";
/// What a row that is not implemented says when it is changed.
const NOT_IMPLEMENTED: &str = "NOT IMPLEMENTED: NOTHING IS CHANGED OR SAVED";

const FPS_LINE: &str = "VICTORY_FPS_LINE";
const PANEL: &str = "VICTORY_PANEL";
const MNK: &str = "VICTORY_MNK";
const CONSOLE: &str = file::CONSOLE;
const TEXTURE_SHARE: &str = "VICTORY_TEXTURE_SHARE";

/// One value of a row: its label and what it sets in each of the row's variables (`""`: remove it).
struct Choice {
    label: &'static str,
    set: &'static [&'static str],
}

macro_rules! ch {
    ($label:expr; $($v:expr),+) => {
        Choice { label: $label, set: &[$($v),+] }
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Only {
    Always,
    SeriesX,
    SeriesS,
}

/// A row: its name, the variables it sets (none: not implemented here), its values, whether a
/// change applies at once, the console it is for and three lines about it.
struct Item {
    label: &'static str,
    vars: &'static [&'static str],
    choices: &'static [Choice],
    live: bool,
    only: Only,
    about: [&'static str; 3],
}

impl Item {
    /// Listed dim, not implemented.
    fn gray(&self) -> bool {
        self.choices.is_empty()
    }
}

const OFF_ON: &[Choice] = &[ch!("OFF"; ""), ch!("ON"; "1")];
const ON_OFF: &[Choice] = &[ch!("ON"; "1"), ch!("OFF"; "")];
const NONE_ABOUT: [&str; 3] = ["", "", ""];

/// The menu's rows, in the order of the author's menu.
#[rustfmt::skip]
const ITEMS: &[Item] = &[
    Item { label: "DLSS", vars: &[], choices: &[], live: false, only: Only::Always,
        about: ["NOT IMPLEMENTED: THIS EMULATOR HAS NO DLSS YET.", "NOTHING HERE CHANGES OR SAVES ANYTHING.", "(IT NEEDS NVIDIA STREAMLINE FILES: NOT PORTED)"] },
    Item { label: "FRAME GENERATION", vars: &[], choices: &[], live: false, only: Only::Always,
        about: ["NOT IMPLEMENTED: THERE IS NO FRAME GENERATION YET.", "NOTHING HERE CHANGES OR SAVES ANYTHING.", "(IT NEEDS DLSS FIRST)"] },
    Item { label: "FRAME GEN TYPE", vars: &[], choices: &[], live: false, only: Only::Always,
        about: ["NOT IMPLEMENTED: THERE IS NO FRAME GENERATION YET.", "NOTHING HERE CHANGES OR SAVES ANYTHING.", ""] },
    Item { label: "MFG UNLOCKER (MOD, RTX 20/30)", vars: &[], choices: &[], live: false, only: Only::Always,
        about: ["NOT IMPLEMENTED: A THIRD-PARTY MOD, NOT PORTED.", "NOTHING HERE CHANGES, SAVES OR DOWNLOADS ANYTHING.", ""] },
    Item { label: "FRAME RATE CAP", vars: &["VICTORY_FRAME_INTERVAL_MS", "VICTORY_FRAME_INTERVAL_US"],
        choices: &[ch!("NONE"; "1", ""), ch!("120"; "8.333", ""), ch!("60"; "16.667", ""), ch!("30 (THE GAME)"; "", "")], live: false, only: Only::Always,
        about: ["VICTORY_FRAME_INTERVAL_MS: OUR CLOCK AND THE GAME LIMIT.", "ABOVE 30 ONLY HELPS A PC THAT ALREADY RUNS OVER 30 FPS.", "THE GAME IS 30. APPLIES AT THE NEXT START."] },
    Item { label: "FPS AT THE TOP", vars: &[FPS_LINE], choices: ON_OFF, live: true, only: Only::Always,
        about: ["VICTORY_FPS_LINE: A SMALL FPS BOX IN THE TOP LEFT.", "SHOWN WHILE THE STATS PANEL (F3) IS OFF.", "CHANGES AT ONCE."] },
    Item { label: "STATS PANEL (F3)", vars: &[PANEL], choices: ON_OFF, live: true, only: Only::Always,
        about: ["VICTORY_PANEL: THE STATS PANEL. F3 CYCLES PANEL, DETAIL", "AND OFF (OR THE FPS BOX).", "CHANGES AT ONCE."] },
    Item { label: "FULLSCREEN (NO BORDER)", vars: &["VICTORY_FULLSCREEN"], choices: OFF_ON, live: false, only: Only::Always,
        about: ["VICTORY_FULLSCREEN: A WINDOW WITHOUT BORDER OVER THE SCREEN.", "APPLIES AT THE NEXT START.", ""] },
    Item { label: "MOUSE CAPTURE", vars: &["VICTORY_MOUSE_CAPTURE"], choices: OFF_ON, live: false, only: Only::Always,
        about: ["VICTORY_MOUSE_CAPTURE: THE CURSOR STAYS IN THE WINDOW.", "IT IS FREE WHILE THIS MENU IS OPEN.", "APPLIES AT THE NEXT START."] },
    Item { label: "MOUSE AND KEYBOARD", vars: &[MNK], choices: &[ch!("ON"; ""), ch!("OFF"; "0")], live: true, only: Only::Always,
        about: ["VICTORY_MNK: THIS PC KEYS AND MOUSE DRIVE A STAND-IN PAD", "(MOUSE = RIGHT STICK, F4 TOGGLES IT). OFF: PAD ONLY.", "CHANGES AT ONCE. KEY BINDINGS IS AT THE END OF THE LIST."] },
    Item { label: "ENGLISH KEYBOARD", vars: &["VICTORY_IME_ENGLISH"], choices: OFF_ON, live: false, only: Only::Always,
        about: ["VICTORY_IME_ENGLISH: THE EN-US LAYOUT IN THE GAME WINDOW", "(IF IT IS INSTALLED). APPLIES AT THE NEXT START.", ""] },
    Item { label: "CONSOLE", vars: &[CONSOLE], choices: &[ch!("SERIES X"; "series-x"), ch!("SERIES S (FASTER)"; "series-s")], live: false, only: Only::Always,
        about: ["THE CONSOLE THE GAME SEES (REPLACES --CONSOLE). SERIES S IS", "SOFTER AND FASTER. SAVED AS VICTORY_MENU_CONSOLE.", "APPLIES AT THE NEXT START."] },
    Item { label: "SERIES X PICTURE", vars: &["VICTORY_NATIVE_1440P", "VICTORY_RENDER_1080P"],
        choices: &[ch!("3840X2160 (THE GAME)"; "", ""), ch!("2560X1440"; "1", ""), ch!("1080P TO 1440P"; "", "1")], live: false, only: Only::SeriesX,
        about: ["VICTORY_NATIVE_1440P / VICTORY_RENDER_1080P: THE OUTPUT.", "HIGH RISK, NOT TESTED IN THE GAME. SERIES X ONLY.", "APPLIES AT THE NEXT START (PIPELINES REBUILD)."] },
    Item { label: "SERIES S PICTURE", vars: &["VICTORY_RENDER_SCALE", "VICTORY_OWN_UPSCALER"],
        choices: &[ch!("0.75 (SHARPER)"; "0.75", "1"), ch!("0.667 (DEFAULT)"; "0.667", "1"), ch!("0.58"; "0.58", "1"), ch!("0.5 (FASTEST)"; "0.5", "1")], live: false, only: Only::SeriesS,
        about: ["VICTORY_RENDER_SCALE: THE SCENE SIZE AS A SHARE OF THE", "PICTURE, WITH OUR UPSCALER. 1.0 CLOSES THE GAME ON SERIES S,", "SO IT IS NOT OFFERED. APPLIES AT THE NEXT START."] },
    Item { label: "DLSS MODEL", vars: &[], choices: &[], live: false, only: Only::Always,
        about: ["NOT IMPLEMENTED: THERE IS NO DLSS TO PICK A MODEL FOR.", "NOTHING HERE CHANGES OR SAVES ANYTHING.", ""] },
    Item { label: "TEXTURES", vars: &[TEXTURE_SHARE],
        choices: &[ch!("100% (ALL)"; ""), ch!("75%"; "75"), ch!("50%"; "50"), ch!("25%"; "25")], live: true, only: Only::Always,
        about: ["VICTORY_TEXTURE_SHARE: HOW MUCH OF THE CARD ROOM THE TITLE", "TEXTURES MAY FILL. THE REST GET NONE (GRAY), SAVING VRAM.", "NEW TEXTURES AT ONCE; THE ONES MADE GO WITH TIME."] },
    Item { label: "LIGHT ESTIMATE", vars: &["VICTORY_AMBIENT"], choices: &[ch!("0.8"; "0.8"), ch!("1"; "1"), ch!("0.5"; "0.5"), ch!("OFF"; "")], live: false, only: Only::Always,
        about: ["VICTORY_AMBIENT: THE ESTIMATE OF INDIRECT LIGHT.", "OFF REMOVES IT, EVEN A FLAT LIGHT OF THE START SCREEN.", "APPLIES AT THE NEXT START."] },
    Item { label: "REFLECTION ESTIMATE", vars: &["VICTORY_AMBIENT_SPECULAR"], choices: ON_OFF, live: false, only: Only::Always,
        about: ["VICTORY_AMBIENT_SPECULAR: A STAND-IN FOR REFLECTIONS", "WHOSE RAYS FOUND NOTHING (LESS BLUE, LESS BRIGHT).", "APPLIES AT THE NEXT START."] },
    Item { label: "FOG CAP", vars: &["VICTORY_AMBIENT_AIR"], choices: &[ch!("1.5"; "1.5"), ch!("1"; "1"), ch!("2"; "2"), ch!("NONE"; "")], live: false, only: Only::Always,
        about: ["VICTORY_AMBIENT_AIR: CAPS THE FOG LIGHT AT A MULTIPLE OF", "THE LIGHT AROUND IT. NONE: THE GAME OWN.", "APPLIES AT THE NEXT START."] },
    Item { label: "RAY TRACING (SLOW, BROKEN)", vars: &["VICTORY_BVH_BUILDER"], choices: OFF_ON, live: false, only: Only::Always,
        about: ["VICTORY_BVH_BUILDER: REAL RAY TRACING. SLOW, AND BROKEN", "ON MOST PCS. KEEP IT OFF. APPLIES AT THE NEXT START.", ""] },
    Item { label: "WATER LIGHT", vars: &["VICTORY_WATER_SKIP"], choices: &[ch!("ON"; ""), ch!("OFF (NO DARK BLOCKS)"; "1")], live: false, only: Only::Always,
        about: ["VICTORY_WATER_SKIP: OFF LEAVES OUT THE WATER LIGHT SHADERS", "(NO DARK BLOCKS). ON RUNS THEM, BLOCKS ARE POSSIBLE.", "APPLIES AT THE NEXT START."] },
    Item { label: "HEAT HAZE AND DECAL DEFRAG", vars: &["VICTORY_LEAVE_OUT"],
        choices: &[ch!("LEFT OUT"; "02384a60fda6f2d0,731a39171b568298"), ch!("RUN (SLOWER, SMEARS)"; "")], live: false, only: Only::Always,
        about: ["VICTORY_LEAVE_OUT: LEFT OUT SKIPS THOSE TWO SHADERS", "(FASTER, THE HAZE MAY SMEAR). APPLIES AT THE NEXT START.", ""] },
    Item { label: "EARLY DEPTH TEST", vars: &["VICTORY_EARLY_DEPTH"], choices: OFF_ON, live: false, only: Only::Always,
        about: ["VICTORY_EARLY_DEPTH: DEPTH TEST BEFORE THE PIXEL PROGRAM.", "EVERY SHADER IS TRANSLATED AGAIN: A LONG NEXT START.", ""] },
];

/// The lines after the rows.
const ACTIONS: [&str; 3] = ["KEY BINDINGS (MOUSE AND KEYBOARD)", "RESET IN-GAME OVERRIDES", "CLOSE"];
const BINDS: usize = 0;
const RESET: usize = 1;
const ABOUT_BINDS_ROW: [&str; 3] = [
    "EDITS THE KEYS OF THE STAND-IN PAD IN INPUT.INI.",
    "ENTER ON A LINE, THEN THE KEY OR MOUSE BUTTON TO USE.",
    "SAVED AND USED AT ONCE.",
];
const ABOUT_RESET: [&str; 3] = [
    "ARCHIVES MENU-SETTINGS.TXT (NOTHING IS DELETED): THE START",
    "SCREEN RULES AGAIN AT THE NEXT START. ENTER TWICE. THE",
    "ROWS GO BACK TO IT NOW, THE LIVE ONES AT ONCE.",
];
const BINDS_TITLE: &str = "KEY BINDINGS                      ESC GOES BACK";
const BINDS_HELP: &str = "UP/DOWN PICK  ENTER, THEN A KEY OR MOUSE BUTTON";
const BINDS_BACK: &str = "BACK TO THE SETTINGS";
const ABOUT_BINDS: [&str; 3] = [
    "THE KEY OR MOUSE BUTTON PRESSED REPLACES THE LINE KEYS.",
    "ESC CANCELS. LEFT/RIGHT CHANGES THE SENSITIVITY.",
    "SAVED TO INPUT.INI AND USED AT ONCE.",
];

fn get(var: &str) -> String {
    std::env::var(var).unwrap_or_default()
}

/// Variables whose `0` means off, the same as not set.
const SWITCHES: [&str; 12] = [
    "VICTORY_FPS_LINE",
    "VICTORY_PANEL",
    "VICTORY_FULLSCREEN",
    "VICTORY_MOUSE_CAPTURE",
    "VICTORY_IME_ENGLISH",
    "VICTORY_NATIVE_1440P",
    "VICTORY_RENDER_1080P",
    "VICTORY_OWN_UPSCALER",
    "VICTORY_BVH_BUILDER",
    "VICTORY_WATER_SKIP",
    "VICTORY_EARLY_DEPTH",
    "VICTORY_AMBIENT_AIR",
];

/// What `var` holds as the rows compare it: a switch at `0` is not set.
fn normal(var: &str, value: String) -> String {
    if value == "0" && (SWITCHES.contains(&var) || var == "VICTORY_AMBIENT_SPECULAR") { String::new() } else { value }
}

/// A value of the row: the choice whose every variable is what `env` says.
fn index_of(item: &Item, env: &dyn Fn(&str) -> String) -> Option<usize> {
    item.choices.iter().position(|c| item.vars.iter().zip(c.set).all(|(v, s)| normal(v, env(v)) == *s))
}

/// What a row shows when its variables are none of its values: as the start had them.
fn describe(item: &Item, env: &dyn Fn(&str) -> String) -> String {
    let values: Vec<String> = item.vars.iter().map(|v| normal(v, env(v))).collect();
    if values.iter().all(String::is_empty) {
        "NOT SET".to_owned()
    } else if let [one] = values.as_slice() {
        one.to_ascii_uppercase()
    } else {
        "OTHER".to_owned()
    }
}

/// Keys pressed, gathered on a thread of their own: a frame lasts 50 ms and more, and a short
/// press would fall between two frames. Closed, it looks at F1 alone, every 25 ms.
fn keys() -> &'static Mutex<Vec<u16>> {
    static KEYS: OnceLock<Mutex<Vec<u16>>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let _ = std::thread::Builder::new().name("settings menu keys".into()).spawn(|| {
            const WATCHED: [u16; 7] = [VK_F1, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN, VK_ESCAPE];
            let mut was = [false; WATCHED.len()];
            loop {
                let open = crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(if open { 10 } else { 25 }));
                let mut process = 0;
                // SAFETY: plain queries; room for the answer.
                unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
                let ours = process == std::process::id();
                for (i, &vk) in WATCHED.iter().enumerate() {
                    if !open && vk != VK_F1 {
                        was[i] = false;
                        continue;
                    }
                    // SAFETY: a plain query.
                    let down = ours && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
                    if down && !was[i] {
                        keys().lock().unwrap_or_else(|e| e.into_inner()).push(vk);
                        PENDING.store(true, Ordering::Relaxed);
                    }
                    was[i] = down;
                }
            }
        });
        Mutex::new(Vec::new())
    })
}

/// Keys wait in [`keys`]: the frame looks only when this is set.
static PENDING: AtomicBool = AtomicBool::new(false);

fn key_down(vk: u16) -> bool {
    // SAFETY: a plain query.
    let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
    state < 0
}

/// A line of the box; dim lines are the rows that are not implemented.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    text: String,
    dim: bool,
}

fn plain(text: impl Into<String>) -> Line {
    Line { text: text.into(), dim: false }
}

fn clipped(text: String) -> String {
    text.chars().take(COLUMNS as usize).collect()
}

/// The box's size in pixels.
const fn size(scale: u32) -> (u32, u32) {
    ((COLUMNS * CELL.0 + 2 * RIM) * scale, (LINES * CELL.1 + 2 * RIM) * scale)
}

/// The colour index of the pixel: 0 black, 1 white, 2 dim.
fn lit(lines: &[Line], x: u32, y: u32) -> usize {
    let (Some(x), Some(y)) = (x.checked_sub(RIM), y.checked_sub(RIM)) else {
        return 0;
    };
    if x % CELL.0 >= GLYPH.0 || y % CELL.1 >= GLYPH.1 || x / CELL.0 >= COLUMNS {
        return 0;
    }
    let Some(line) = lines.get((y / CELL.1) as usize) else { return 0 };
    let Some(&c) = line.text.as_bytes().get((x / CELL.0) as usize) else { return 0 };
    if (glyph(c.to_ascii_uppercase())[(y % CELL.1) as usize] >> (GLYPH.0 - 1 - x % CELL.0)) & 1 != 0 {
        if line.dim { 2 } else { 1 }
    } else {
        0
    }
}

fn painted(lines: &[Line], scale: u32, colours: [&[u8]; 3], pitch: usize) -> Vec<u8> {
    let (width, height) = size(scale);
    let bytes = colours[0].len();
    let mut out = vec![0; pitch * height as usize];
    for y in 0..height / scale {
        let top = pitch * (y * scale) as usize;
        for x in 0..width / scale {
            let colour = colours[lit(lines, x, y)];
            for i in 0..scale {
                let at = top + (x * scale + i) as usize * bytes;
                out[at..at + bytes].copy_from_slice(colour);
            }
        }
        for i in 1..scale as usize {
            out.copy_within(top..top + pitch, top + i * pitch);
        }
    }
    out
}

struct Buffers {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    turn: usize,
    fresh: bool,
    /// The card's buffer was copied into before (it is in the copy-source state;
    /// at first it is in the common state, promoted by the first copy).
    used: bool,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Buffers {}

impl Buffers {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Buffers> {
        let (width, height) = size(scale);
        let pitch = (width * colours(format)?[0].len() as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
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
        Some(Buffers { format, scale, pitch, uploads, card: card?, turn: 0, fresh: false, used: false })
    }

    fn write(&mut self, lines: &[Line]) {
        let Some(colours) = colours(self.format) else { return };
        let picture = painted(lines, self.scale, colours, self.pitch as usize);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the card read frames ago.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), self.uploads[self.turn].1, picture.len()) };
        self.fresh = true;
    }
}

/// The menu of a presenter.
pub(super) struct Menu {
    /// The value of each row: the choice it is at (`None`: something else, as the start had it).
    cur: Vec<Option<usize>>,
    /// The values at start.
    started: Vec<Option<usize>>,
    /// What each row shows while it is at none of its values.
    unknown: Vec<String>,
    /// The row picked: an item, or an action after them.
    at: usize,
    note: String,
    changed: bool,
    /// Drawn now.
    shown: bool,
    /// Closed by this key, which the game must not see until it is let go (Esc and Enter are
    /// buttons of the stand-in pad), and since when.
    closing: Option<(u16, Instant)>,
    /// How many overrides the file holds.
    saved: usize,
    path: Option<PathBuf>,
    buffers: Option<Buffers>,
    failed: bool,
    /// The key bindings list, while it is shown.
    binds: Option<binds::Binds>,
}

impl Menu {
    pub(super) fn new() -> Menu {
        // Start the key thread now: F1 must be seen while the menu is closed.
        let _ = keys();
        let series_s = crate::console::current() == crate::console::Console::SeriesS;
        let env = |var: &str| if var == CONSOLE { (if series_s { "series-s" } else { "series-x" }).to_owned() } else { get(var) };
        Menu::build(&env, file::file())
    }

    fn build(env: &dyn Fn(&str) -> String, path: Option<PathBuf>) -> Menu {
        let cur: Vec<Option<usize>> = ITEMS.iter().map(|i| index_of(i, env)).collect();
        Menu {
            unknown: ITEMS.iter().map(|i| describe(i, env)).collect(),
            started: cur.clone(),
            cur,
            at: 0,
            note: String::new(),
            changed: true,
            shown: false,
            closing: None,
            saved: 0,
            path,
            buffers: None,
            failed: false,
            binds: None,
        }
    }

    fn row_of(var: &str) -> usize {
        ITEMS.iter().position(|i| i.vars.contains(&var)).expect("a row of the menu")
    }

    /// Whether the console picked is the Series S.
    fn series_s(&self) -> bool {
        let row = &ITEMS[Self::row_of(CONSOLE)];
        match self.cur[Self::row_of(CONSOLE)] {
            Some(k) => row.choices[k].set[0] == "series-s",
            None => crate::console::current() == crate::console::Console::SeriesS,
        }
    }

    /// Row `row` is left out: the picture row of the console not picked.
    fn hidden(&self, row: usize) -> bool {
        ITEMS.get(row).is_some_and(|i| match i.only {
            Only::Always => false,
            Only::SeriesX => self.series_s(),
            Only::SeriesS => !self.series_s(),
        })
    }

    /// The rows shown, settings then actions.
    fn rows(&self) -> Vec<usize> {
        (0..ITEMS.len() + ACTIONS.len()).filter(|r| !self.hidden(*r)).collect()
    }

    /// The row shown `step` (+1 / -1) from the one picked, round the ends.
    fn step(&self, step: isize) -> usize {
        let rows = self.rows();
        let n = rows.len() as isize;
        match rows.iter().position(|r| *r == self.at) {
            Some(p) => rows[(p as isize + step).rem_euclid(n) as usize],
            None => rows.iter().copied().find(|r| *r > self.at).unwrap_or(rows[0]),
        }
    }

    /// What the menu shows for row `i`'s value.
    fn shown_value(&self, i: usize) -> String {
        let item = &ITEMS[i];
        match self.cur[i] {
            Some(k) => item.choices[k].label.to_owned(),
            None => self.unknown[i].clone(),
        }
    }

    /// The three lines about the row picked.
    fn about(&self) -> [&'static str; 3] {
        match self.at.checked_sub(ITEMS.len()) {
            None => ITEMS[self.at].about,
            Some(BINDS) => ABOUT_BINDS_ROW,
            Some(RESET) => ABOUT_RESET,
            Some(_) => NONE_ABOUT,
        }
    }

    fn lines(&self) -> Vec<Line> {
        if let Some(b) = &self.binds {
            return self.bind_lines(b);
        }
        let rows = self.rows();
        let total = rows.len();
        let at = rows.iter().position(|r| *r == self.at).unwrap_or(0);
        let first = at.saturating_sub(ROWS / 2).min(total.saturating_sub(ROWS));
        let mut out = vec![
            plain("SETTINGS                       F1 OR ESC CLOSES"),
            plain("UP/DOWN PICK  LEFT/RIGHT CHANGE  ENTER DOES IT"),
            plain(String::new()),
        ];
        for &row in &rows[first..(first + ROWS).min(total)] {
            let cursor = if row == self.at { '>' } else { ' ' };
            let line = if let Some(item) = ITEMS.get(row) {
                if item.gray() {
                    Line { text: clipped(format!("{cursor} {:<27}   NOT IMPLEMENTED", item.label)), dim: true }
                } else {
                    let shown = self.shown_value(row);
                    let mark = match (self.cur[row] != self.started[row], item.live) {
                        (true, true) => " *LIVE",
                        (true, false) => " *",
                        (false, true) => " LIVE",
                        (false, false) => "",
                    };
                    plain(clipped(format!("{cursor} {:<27} < {shown} >{mark}", item.label)))
                }
            } else if row - ITEMS.len() == RESET {
                plain(clipped(format!("{cursor} {} ({} SAVED)", ACTIONS[RESET], self.saved)))
            } else {
                plain(clipped(format!("{cursor} {}", ACTIONS[row - ITEMS.len()])))
            };
            out.push(line);
        }
        while out.len() < 3 + ROWS {
            out.push(plain(String::new()));
        }
        out.push(plain(String::new()));
        out.extend(self.about().iter().map(|l| plain(*l)));
        out.push(plain(if self.note.is_empty() { FOOTER.to_owned() } else { self.note.clone() }));
        out.push(plain(REPO));
        out
    }

    /// The list KEY BINDINGS opens, in the box's lines.
    fn bind_lines(&self, b: &binds::Binds) -> Vec<Line> {
        let mut out = vec![plain(BINDS_TITLE), plain(BINDS_HELP), plain(String::new())];
        let total = binds::ROWS.len() + 1;
        let first = b.at.saturating_sub(ROWS / 2).min(total.saturating_sub(ROWS));
        for row in first..(first + ROWS).min(total) {
            let cursor = if row == b.at { '>' } else { ' ' };
            let line = match binds::ROWS.get(row) {
                Some((name, label, _)) => format!("{cursor} {label:<27} {}", b.shown(name)),
                None => format!("{cursor} {BINDS_BACK}"),
            };
            out.push(plain(clipped(line)));
        }
        while out.len() < 3 + ROWS {
            out.push(plain(String::new()));
        }
        out.push(plain(String::new()));
        out.extend(ABOUT_BINDS.iter().map(|l| plain(*l)));
        out.push(plain(if self.note.is_empty() { FOOTER.to_owned() } else { self.note.clone() }));
        out.push(plain(REPO));
        out
    }

    /// While a binding waits for its key: the key or button pressed is written.
    fn hear_binding(&mut self) {
        let Some(b) = self.binds.as_mut() else { return };
        let Some(vk) = b.heard() else { return };
        let (name, label, _) = binds::ROWS[b.at];
        self.note = match binds::name(vk) {
            Some(key) if b.set(name, &key) => format!("{label}: {}", key.to_ascii_uppercase()),
            Some(_) => "COULD NOT SAVE INPUT.INI".to_owned(),
            None => "THAT KEY HAS NO NAME IN INPUT.INI: TRY ANOTHER".to_owned(),
        };
        self.note = clipped(std::mem::take(&mut self.note));
        self.changed = true;
    }

    /// Writes `pairs` over the file's lines (the others kept).
    fn save(&mut self, pairs: &[(&str, &str)]) -> bool {
        let Some(path) = self.path.clone() else {
            self.note = "NO FOLDER FOR MENU-SETTINGS.TXT".to_owned();
            return false;
        };
        let mut entries = file::read(&path);
        for (k, v) in pairs {
            entries.retain(|(key, _)| key != k);
            entries.push(((*k).to_owned(), (*v).to_owned()));
        }
        match file::write(&path, &entries) {
            Ok(()) => {
                tracing::info!(path = %path.display(), overrides = entries.len(), "settings menu: saved");
                self.saved = entries.len();
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "settings menu: not saved");
                self.note = "COULD NOT SAVE MENU-SETTINGS.TXT".to_owned();
                false
            }
        }
    }

    /// A row that changes at once: the state it stands for (the stats panel, the FPS box, the
    /// stand-in pad).
    fn apply_live(var: &str, value: &str) {
        match var {
            FPS_LINE => panel::set_line(value == "1"),
            PANEL => panel::set_panel(value == "1"),
            MNK => crate::set_mnk(value != "0"),
            TEXTURE_SHARE => crate::resource::set_texture_share(value),
            _ => {}
        }
    }

    /// Changes row `i` by `step` (+1 / -1) through its values, and saves it.
    fn change(&mut self, i: usize, step: isize) {
        let item = &ITEMS[i];
        self.note.clear();
        if item.gray() {
            NOT_IMPLEMENTED.clone_into(&mut self.note);
            return;
        }
        let n = item.choices.len() as isize;
        let next = (match self.cur[i] {
            None => if step > 0 { 0 } else { n - 1 },
            Some(now) => (now as isize + step).rem_euclid(n),
        }) as usize;
        let choice = &item.choices[next];
        let pairs: Vec<(&str, &str)> = item.vars.iter().copied().zip(choice.set.iter().copied()).collect();
        if !self.save(&pairs) {
            return;
        }
        self.cur[i] = Some(next);
        if item.live {
            for (var, value) in &pairs {
                Self::apply_live(var, value);
            }
            "SAVED. ON NOW".clone_into(&mut self.note);
        } else {
            "SAVED. APPLIES AT THE NEXT START".clone_into(&mut self.note);
        }
    }

    /// The live rows show what the game is at now (F3 and F4 change it too).
    fn refresh_live(&mut self) {
        for (i, item) in ITEMS.iter().enumerate().filter(|(_, i)| i.live) {
            let value = match item.vars[0] {
                PANEL => if panel::panel_on() { "1" } else { "" },
                FPS_LINE => if panel::line_on() { "1" } else { "" },
                MNK => if crate::mnk_on() { "" } else { "0" },
                // The level in use (the menu's own changes and RESET set it); not the file's.
                TEXTURE_SHARE => match crate::resource::texture_share() {
                    100 => "",
                    75 => "75",
                    50 => "50",
                    25 => "25",
                    _ => continue,
                },
                _ => continue,
            };
            self.cur[i] = item.choices.iter().position(|c| c.set[0] == value);
        }
    }

    /// RESET: the file is moved aside, and each row goes back to what the start screen (the
    /// launcher's environment) gives; live rows at once.
    fn reset(&mut self) {
        let Some(path) = self.path.clone() else {
            self.note = "NO FOLDER FOR MENU-SETTINGS.TXT".to_owned();
            return;
        };
        match file::archive(&path) {
            Ok(moved) => {
                tracing::info!(moved = ?moved, "settings menu: in-game overrides archived");
                self.saved = 0;
                let series_s = crate::console::current() == crate::console::Console::SeriesS;
                let was = |var: &str| {
                    if var == CONSOLE {
                        (if series_s { "series-s" } else { "series-x" }).to_owned()
                    } else {
                        file::original(var).unwrap_or_default()
                    }
                };
                for (i, item) in ITEMS.iter().enumerate() {
                    if item.gray() {
                        continue;
                    }
                    self.cur[i] = index_of(item, &was);
                    self.unknown[i] = describe(item, &was);
                    if item.live {
                        for var in item.vars {
                            Self::apply_live(var, &normal(var, was(var)));
                        }
                    }
                }
                "ARCHIVED. THE START SCREEN RULES AT THE NEXT START".clone_into(&mut self.note);
            }
            Err(e) => {
                tracing::warn!(error = %e, "settings menu: overrides not archived");
                "COULD NOT ARCHIVE MENU-SETTINGS.TXT".clone_into(&mut self.note);
            }
        }
    }

    fn open(&mut self) {
        self.shown = true;
        self.closing = None;
        crate::SETTINGS_MENU_OPEN.store(true, Ordering::Relaxed);
        self.note.clear();
        self.binds = None;
        self.saved = self.path.as_deref().map_or(0, |p| file::read(p).len());
        self.refresh_live();
        self.changed = true;
    }

    /// Closes it; the game gets the keyboard and the mouse back when `by` (the key that closed
    /// it) is let go, so that Esc or Enter is not also a button press in the game.
    fn close(&mut self, by: u16) {
        self.shown = false;
        self.closing = Some((by, Instant::now()));
        self.note.clear();
        self.binds = None;
        self.changed = true;
    }

    /// One key pressed.
    fn handle(&mut self, vk: u16) {
        if !self.shown {
            if vk == VK_F1 {
                self.open();
            }
            return;
        }
        // Esc in the key bindings: a wait for a key ends, else back to the settings.
        if vk == VK_ESCAPE && let Some(b) = self.binds.as_mut() {
            if b.waiting.take().is_none() {
                self.binds = None;
            }
            self.note.clear();
            self.changed = true;
            return;
        }
        if vk == VK_F1 || vk == VK_ESCAPE {
            self.close(vk);
            return;
        }
        // Only an Enter right after the first one resets.
        let confirmed = self.note == CONFIRM_RESET;
        if confirmed {
            self.note.clear();
        }
        self.changed = true;
        if let Some(b) = self.binds.as_mut() {
            let n = binds::ROWS.len() + 1;
            let sensitivity = binds::ROWS.get(b.at).is_some_and(|(name, ..)| *name == binds::SENSITIVITY);
            if b.waiting.is_none() {
                match vk {
                    VK_UP => b.at = (b.at + n - 1) % n,
                    VK_DOWN => b.at = (b.at + 1) % n,
                    VK_RETURN if b.at == binds::ROWS.len() => self.binds = None,
                    VK_LEFT | VK_RIGHT if sensitivity => {
                        self.note = match b.sensitivity(if vk == VK_LEFT { -1 } else { 1 }) {
                            Some(v) => format!("MOUSE SENSITIVITY: {v}"),
                            None => "COULD NOT SAVE INPUT.INI".to_owned(),
                        };
                    }
                    VK_RETURN if !sensitivity => {
                        let label = binds::ROWS[b.at].1;
                        b.listen();
                        self.note = clipped(format!("PRESS A KEY OR MOUSE BUTTON: {label}"));
                    }
                    _ => {}
                }
            }
            return;
        }
        match vk {
            VK_UP => self.at = self.step(-1),
            VK_DOWN => self.at = self.step(1),
            VK_LEFT if self.at < ITEMS.len() => self.change(self.at, -1),
            VK_RIGHT | VK_RETURN if self.at < ITEMS.len() => self.change(self.at, 1),
            VK_RETURN => match self.at - ITEMS.len() {
                BINDS => match binds::Binds::open() {
                    Some(b) => {
                        self.binds = Some(b);
                        self.note.clear();
                    }
                    None => "NO FOLDER FOR INPUT.INI".clone_into(&mut self.note),
                },
                RESET if !confirmed => CONFIRM_RESET.clone_into(&mut self.note),
                RESET => self.reset(),
                _ => self.close(VK_RETURN),
            },
            _ => {}
        }
    }

    /// A frame was presented: the keys pressed since the last one. Closed and quiet, this is an
    /// atomic load.
    pub(super) fn frame(&mut self) {
        if let Some((vk, since)) = self.closing
            && (!key_down(vk) || since.elapsed() > Duration::from_millis(1500))
        {
            self.closing = None;
            crate::SETTINGS_MENU_OPEN.store(false, Ordering::Relaxed);
        }
        let listening = self.binds.as_ref().is_some_and(|b| b.waiting.is_some());
        if !PENDING.load(Ordering::Relaxed) && !listening {
            return;
        }
        PENDING.store(false, Ordering::Relaxed);
        let pressed = std::mem::take(&mut *keys().lock().unwrap_or_else(|e| e.into_inner()));
        for vk in pressed {
            self.handle(vk);
        }
        self.hear_binding();
    }

    /// Records the copy of the box onto `back` (in the copy-destination state).
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        if !self.shown || self.failed {
            return;
        }
        // Our own copies are not part of a recorded frame (the recorder is in diagnostics builds).
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let scale = (height / 540).max(1);
        if self.buffers.as_ref().is_none_or(|b| (b.format, b.scale) != (format, scale)) {
            std::mem::forget(self.buffers.take());
            self.buffers = Buffers::new(host, format, scale);
            self.failed = self.buffers.is_none();
            self.changed = true;
        }
        let lines = if self.changed { Some(self.lines()) } else { None };
        let Some(buffers) = &mut self.buffers else { return };
        if let Some(lines) = lines {
            self.changed = false;
            buffers.write(&lines);
        }
        let (w, h) = size(scale);
        let (w, h) = (w.min(width), h.min(height));
        let (x, y) = ((width - w) / 2, (height - h) / 2);
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if std::mem::take(&mut buffers.fresh) {
                if std::mem::replace(&mut buffers.used, true) {
                    list.ResourceBarrier(&[transition(&buffers.card, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
                }
                list.CopyResource(&buffers.card, &buffers.uploads[buffers.turn].0);
                list.ResourceBarrier(&[transition(&buffers.card, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffers.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: size(scale).0, Height: size(scale).1, Depth: 1, RowPitch: buffers.pitch },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let part = D3D12_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            list.CopyTextureRegion(&to, x, y, 0, &from, Some(&part));
        }
    }
}

/// The stand-in pad's keys (`input.ini`, read by `victory-hle`'s `gameinput`) as KEY BINDINGS
/// edits them: a line's keys replaced by the one pressed, written at once and read again by the
/// game (`crate::INPUT_BINDINGS_CHANGED`). The list of lines is the author's; the names are the
/// ones `gameinput` reads.
mod binds {
    use std::path::PathBuf;
    use std::sync::atomic::Ordering::Relaxed;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

    pub(super) const SENSITIVITY: &str = "MouseSensitivity";
    /// The name in the file, the label on the line and the key the game starts with (what
    /// `gameinput`'s default bindings say).
    pub(super) const ROWS: [(&str, &str, &str); 21] = [
        ("LeftUp", "MOVE FORWARD", "W"),
        ("LeftDown", "MOVE BACK", "S"),
        ("LeftLeft", "MOVE LEFT", "A"),
        ("LeftRight", "MOVE RIGHT", "D"),
        ("RT", "RT (SHOOT, ACCELERATE)", "LMB"),
        ("LT", "LT (AIM, BRAKE)", "RMB"),
        ("A", "A (CONFIRM)", "SHIFT, ENTER"),
        ("B", "B (BACK)", "R, BACKSPACE"),
        ("X", "X", "SPACE"),
        ("Y", "Y (CAR IN OR OUT)", "F"),
        ("LB", "LB", "TAB"),
        ("RB", "RB", "Q"),
        ("L3", "LEFT STICK CLICK", "CTRL"),
        ("R3", "RIGHT STICK CLICK", "C"),
        ("Menu", "MENU", "ESC"),
        ("View", "VIEW", "V"),
        ("DpadUp", "D-PAD UP", "UP"),
        ("DpadDown", "D-PAD DOWN", "DOWN"),
        ("DpadLeft", "D-PAD LEFT", "LEFT"),
        ("DpadRight", "D-PAD RIGHT", "RIGHT"),
        (SENSITIVITY, "MOUSE SENSITIVITY", "1.0"),
    ];

    pub(super) struct Binds {
        file: PathBuf,
        text: String,
        pub(super) at: usize,
        /// Waiting for a key: what was held when the wait began (it must be let go first).
        pub(super) waiting: Option<[bool; 256]>,
    }

    /// `VICTORY_INPUT_CONFIG`, else `%LOCALAPPDATA%\VIctory\input.ini` (what `gameinput` reads).
    fn path() -> Option<PathBuf> {
        std::env::var_os("VICTORY_INPUT_CONFIG")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("VIctory").join("input.ini")))
    }

    impl Binds {
        pub(super) fn open() -> Option<Binds> {
            let file = path()?;
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            Some(Binds { file, text, at: 0, waiting: None })
        }

        #[cfg(test)]
        pub(super) fn of(text: &str) -> Binds {
            Binds { file: PathBuf::new(), text: text.to_owned(), at: 0, waiting: None }
        }

        /// What the file sets `name` to, upper case ("" if nothing).
        pub(super) fn value(&self, name: &str) -> String {
            self.text.lines().rev().find_map(|l| setting(l, name)).map(|v| v.trim().to_ascii_uppercase()).unwrap_or_default()
        }

        /// What a line shows: the file's keys, else the game's own.
        pub(super) fn shown(&self, name: &str) -> String {
            let v = self.value(name);
            if !v.is_empty() {
                return v;
            }
            ROWS.iter().find(|(n, ..)| *n == name).map_or_else(|| "NONE".to_owned(), |(.., d)| (*d).to_owned())
        }

        /// `name` set to `value` (its first line replaced, others of it dropped), written.
        pub(super) fn set(&mut self, name: &str, value: &str) -> bool {
            self.text = with(&self.text, name, value);
            if let Some(dir) = self.file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let written = std::fs::write(&self.file, &self.text).is_ok();
            if written {
                crate::INPUT_BINDINGS_CHANGED.fetch_add(1, Relaxed);
            }
            written
        }

        /// The sensitivity a step up or down (0.1 each), written; the new value.
        pub(super) fn sensitivity(&mut self, step: isize) -> Option<String> {
            let now = self.value(SENSITIVITY).parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.0);
            let next = format!("{:.1}", (now + 0.1 * step as f32).clamp(0.1, 5.0));
            self.set(SENSITIVITY, &next).then_some(next)
        }

        pub(super) fn listen(&mut self) {
            self.waiting = Some(held());
        }

        /// While waiting: a key or mouse button pressed since (not Esc, which cancels, nor F1).
        pub(super) fn heard(&mut self) -> Option<u8> {
            let was = self.waiting.as_mut()?;
            let now = held();
            let key = (1..255).find(|&vk| now[vk] && !was[vk] && !matches!(vk, 0x1B | 0x70)).map(|vk| vk as u8);
            *was = now;
            if key.is_some() {
                self.waiting = None;
            }
            key
        }
    }

    fn held() -> [bool; 256] {
        let mut down = [false; 256];
        for (vk, d) in down.iter_mut().enumerate().skip(1).take(254) {
            // SAFETY: a plain query.
            *d = unsafe { GetAsyncKeyState(vk as i32) } < 0;
        }
        down
    }

    /// The value of a `name = value` line (case aside), comments cut.
    fn setting<'a>(line: &'a str, name: &str) -> Option<&'a str> {
        let (k, v) = line.split(['#', ';']).next()?.split_once('=')?;
        k.trim().eq_ignore_ascii_case(name).then_some(v)
    }

    fn with(text: &str, name: &str, value: &str) -> String {
        let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut out: Vec<String> = Vec::new();
        let mut done = false;
        for line in text.lines() {
            if setting(line, name).is_some() {
                if !done {
                    out.push(format!("{name} = {value}"));
                    done = true;
                }
                continue;
            }
            out.push(line.to_owned());
        }
        if !done {
            out.push(format!("{name} = {value}"));
        }
        out.join(end) + end
    }

    /// A key as `input.ini` names it (what `gameinput` reads); `None` if it has no name there.
    pub(super) fn name(vk: u8) -> Option<String> {
        Some(
            match vk {
                b'A'..=b'Z' | b'0'..=b'9' => return Some((vk as char).to_string()),
                1 => "Mouse1",
                2 => "Mouse2",
                4 => "Mouse3",
                5 => "Mouse4",
                6 => "Mouse5",
                8 => "Backspace",
                9 => "Tab",
                13 => "Enter",
                0x10 => "Shift",
                0x11 => "Ctrl",
                0x12 => "Alt",
                0x14 => "Caps",
                0x20 => "Space",
                0x21 => "PageUp",
                0x22 => "PageDown",
                0x23 => "End",
                0x24 => "Home",
                0x25 => "Left",
                0x26 => "Up",
                0x27 => "Right",
                0x28 => "Down",
                0x2D => "Insert",
                0x2E => "Delete",
                0xA0 => "LShift",
                0xA1 => "RShift",
                0xA2 => "LCtrl",
                0xA3 => "RCtrl",
                0xA4 => "LAlt",
                0xA5 => "RAlt",
                0x71..=0x7B => return Some(format!("F{}", vk - 0x6F)),
                _ => return None,
            }
            .to_owned(),
        )
    }

    #[cfg(test)]
    pub(super) fn edited(text: &str, name: &str, value: &str) -> String {
        with(text, name, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::font::drawable;

    /// The tests that change what is global (the menu being open, the stand-in pad).
    static GLOBALS: Mutex<()> = Mutex::new(());

    fn menu(dir: &std::path::Path, env: &dyn Fn(&str) -> String) -> Menu {
        Menu::build(env, Some(dir.join("menu-settings.txt")))
    }

    fn no_env(_: &str) -> String {
        String::new()
    }

    fn at(var: &str) -> usize {
        Menu::row_of(var)
    }

    fn text_of(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn every_row_is_one_the_file_may_hold_and_gray_rows_hold_nothing() {
        for item in ITEMS {
            if item.gray() {
                assert!(item.vars.is_empty(), "{}", item.label);
                assert!(item.about[0].starts_with("NOT IMPLEMENTED"), "{}", item.label);
                continue;
            }
            for (i, var) in item.vars.iter().enumerate() {
                assert!(file::KEYS.contains(var), "{var} of {} is not a key the start applies", item.label);
                for c in item.choices {
                    assert_eq!(c.set.len(), item.vars.len(), "{} / {}", item.label, c.label);
                    let _ = c.set[i];
                }
            }
        }
        // The five rows the emulator cannot do, the ones the author lists first and DLSS MODEL.
        let gray: Vec<&str> = ITEMS.iter().filter(|i| i.gray()).map(|i| i.label).collect();
        assert_eq!(gray, ["DLSS", "FRAME GENERATION", "FRAME GEN TYPE", "MFG UNLOCKER (MOD, RTX 20/30)", "DLSS MODEL"]);
        // Nothing but the menu's rows is in the list of keys.
        for key in file::KEYS {
            assert!(ITEMS.iter().any(|i| i.vars.contains(key)), "{key} belongs to no row");
        }
    }

    #[test]
    fn the_textures_row_has_four_levels_saves_them_and_is_live() {
        let dir = tempfile::tempdir().unwrap();
        let _g = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = menu(dir.path(), &no_env);
        let row = at(TEXTURE_SHARE);
        let item = &ITEMS[row];
        assert!(item.live && item.label == "TEXTURES");
        let labels: Vec<&str> = item.choices.iter().map(|c| c.label).collect();
        assert_eq!(labels, ["100% (ALL)", "75%", "50%", "25%"]);
        assert_eq!(m.cur[row], Some(0), "nothing set is 100%");
        m.change(row, 1);
        assert_eq!(m.shown_value(row), "75%");
        assert_eq!(crate::resource::texture_share(), 75);
        assert_eq!(m.note, "SAVED. ON NOW");
        m.change(row, 1);
        m.change(row, 1);
        assert_eq!(crate::resource::texture_share(), 25);
        let saved = file::read(&dir.path().join("menu-settings.txt"));
        assert_eq!(saved, vec![(TEXTURE_SHARE.to_owned(), "25".to_owned())]);
        // Back to 100%: an empty value, and the share is all of them again.
        m.change(row, 1);
        assert_eq!(crate::resource::texture_share(), 100);
        let saved = file::read(&dir.path().join("menu-settings.txt"));
        assert_eq!(saved, vec![(TEXTURE_SHARE.to_owned(), String::new())]);
        // A start with 50 saved shows 50%.
        let env = |v: &str| if v == TEXTURE_SHARE { "50".to_owned() } else { String::new() };
        let m2 = menu(dir.path(), &env);
        assert_eq!(m2.shown_value(row), "50%");
        crate::resource::set_texture_share("");
    }

    #[test]
    fn series_s_is_never_offered_a_full_size_scene() {
        let item = &ITEMS[at("VICTORY_RENDER_SCALE")];
        assert!(item.only == Only::SeriesS);
        for c in item.choices {
            let scale: f32 = c.set[0].parse().unwrap();
            assert!((0.2..1.0).contains(&scale), "{}", c.label);
            assert_eq!(c.set[1], "1");
        }
    }

    #[test]
    fn every_line_fits_and_every_character_has_a_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        for series_s in [false, true] {
            m.cur[at(CONSOLE)] = Some(usize::from(series_s));
            for row in m.rows() {
                m.at = row;
                let lines = m.lines();
                assert_eq!(lines.len(), LINES as usize);
                for line in &lines {
                    assert!(line.text.len() <= COLUMNS as usize, "{}", line.text);
                    assert!(line.text.bytes().all(|c| drawable(c.to_ascii_uppercase())), "{}", line.text);
                }
                assert_eq!(lines[lines.len() - 1].text, REPO);
                assert_eq!(lines[lines.len() - 2].text, FOOTER);
            }
        }
        for line in ITEMS.iter().flat_map(|i| i.about).chain(ABOUT_RESET).chain(ABOUT_BINDS_ROW).chain(ABOUT_BINDS) {
            assert!(line.len() <= COLUMNS as usize && line.bytes().all(drawable), "{line}");
        }
        for note in [CONFIRM_RESET, NOT_IMPLEMENTED, "SAVED. APPLIES AT THE NEXT START", "ARCHIVED. THE START SCREEN RULES AT THE NEXT START", BINDS_TITLE, BINDS_HELP, "THAT KEY HAS NO NAME IN INPUT.INI: TRY ANOTHER"] {
            assert!(note.len() <= COLUMNS as usize && note.bytes().all(drawable), "{note}");
        }
    }

    #[test]
    fn the_picture_line_is_the_consoles() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &|v| if v == CONSOLE { "series-x".into() } else { String::new() });
        let (console, x, s) = (at(CONSOLE), at("VICTORY_NATIVE_1440P"), at("VICTORY_RENDER_SCALE"));
        let shown = |m: &Menu, label: &str| m.lines().iter().any(|l| l.text.contains(label));
        assert!(shown(&m, "SERIES X PICTURE") && !shown(&m, "SERIES S PICTURE"));
        m.at = console;
        assert_eq!(m.step(1), x);
        m.change(console, 1);
        assert!(shown(&m, "SERIES S PICTURE") && !shown(&m, "SERIES X PICTURE"));
        m.at = console;
        assert_eq!(m.step(1), s);
    }

    #[test]
    fn dim_rows_say_not_implemented_and_never_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        let lines = m.lines();
        let dlss = lines.iter().find(|l| l.text.contains("DLSS")).expect("listed");
        assert!(dlss.dim && dlss.text.contains("NOT IMPLEMENTED"));
        let first_real = lines.iter().find(|l| l.text.contains("FRAME RATE CAP")).expect("listed");
        assert!(!first_real.dim);
        for i in (0..ITEMS.len()).filter(|i| ITEMS[*i].gray()) {
            m.at = i;
            m.change(i, 1);
            assert_eq!(m.note, NOT_IMPLEMENTED);
        }
        assert!(!dir.path().join("menu-settings.txt").exists());
    }

    #[test]
    fn a_change_is_saved_at_once_with_every_variable_of_its_row() {
        let dir = tempfile::tempdir().unwrap();
        let env = |v: &str| match v {
            "VICTORY_FRAME_INTERVAL_US" => "16667".to_owned(),
            _ => String::new(),
        };
        let mut m = menu(dir.path(), &env);
        let cap = at("VICTORY_FRAME_INTERVAL_MS");
        // Started at something none of the values is: shown as it is, and Right goes to the first.
        assert_eq!(m.cur[cap], None);
        assert_eq!(m.shown_value(cap), "OTHER", "_US alone is a value of no choice");
        m.change(cap, 1);
        assert_eq!(m.cur[cap], Some(0));
        let saved = file::read(&dir.path().join("menu-settings.txt"));
        assert_eq!(saved, vec![("VICTORY_FRAME_INTERVAL_MS".to_owned(), "1".to_owned()), ("VICTORY_FRAME_INTERVAL_US".to_owned(), String::new())]);
        assert_eq!(m.note, "SAVED. APPLIES AT THE NEXT START");
        assert_eq!(m.saved, 2);
        m.change(cap, 1);
        m.at = cap;
        assert!(m.lines().iter().any(|l| l.text.starts_with("> FRAME RATE CAP") && l.text.contains("< 120 > *")));
        // Back to what it started with is still a saved choice, so the file keeps its lines.
        m.change(cap, -1);
        m.change(cap, -1);
        assert_eq!(m.cur[cap], Some(3));
        // Cycles both ways.
        for _ in 0..ITEMS[cap].choices.len() {
            m.change(cap, 1);
        }
        assert_eq!(m.cur[cap], Some(3));
    }

    #[test]
    fn a_row_started_at_a_value_of_the_launcher_is_shown_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let env = |v: &str| if v == "VICTORY_AMBIENT" { "constant:0.70".to_owned() } else { String::new() };
        let m = menu(dir.path(), &env);
        let light = at("VICTORY_AMBIENT");
        assert_eq!(m.cur[light], None);
        assert_eq!(m.shown_value(light), "CONSTANT:0.70");
    }

    #[test]
    fn a_switch_at_zero_is_not_set() {
        let dir = tempfile::tempdir().unwrap();
        let env = |v: &str| if v == "VICTORY_WATER_SKIP" || v == "VICTORY_PANEL" { "0".to_owned() } else { String::new() };
        let m = menu(dir.path(), &env);
        assert_eq!(m.cur[at("VICTORY_WATER_SKIP")], Some(0));
        assert_eq!(m.cur[at(PANEL)], Some(1));
    }

    #[test]
    fn reset_archives_the_file_and_the_rows_go_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        let _g = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        let r = at("VICTORY_FULLSCREEN");
        m.change(r, 1);
        assert_eq!(m.cur[r], Some(1));
        let path = dir.path().join("menu-settings.txt");
        assert!(path.exists());
        m.shown = true;
        m.at = ITEMS.len() + RESET;
        m.handle(VK_RETURN);
        assert_eq!(m.note, CONFIRM_RESET);
        assert!(path.exists(), "one Enter does not reset");
        m.handle(VK_RETURN);
        assert!(!path.exists());
        assert_eq!(m.saved, 0);
        assert!(std::fs::read_dir(dir.path()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".bak")));
        // The variable was never set in this process: the row goes back to off.
        assert_eq!(m.cur[r], Some(0));
    }

    #[test]
    fn f1_and_esc_open_and_close_and_the_game_waits_for_the_key() {
        let _g = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        m.handle(VK_DOWN);
        assert!(!m.shown, "keys other than F1 do nothing while it is closed");
        m.handle(VK_F1);
        assert!(m.shown && crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed));
        m.handle(VK_DOWN);
        assert_eq!(m.at, 1);
        m.handle(VK_ESCAPE);
        assert!(!m.shown && m.closing.is_some());
        // Still "open" for the game until the key is let go (a frame does that).
        assert!(crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed));
        m.closing = Some((VK_ESCAPE, Instant::now() - Duration::from_secs(2)));
        m.frame();
        assert!(!crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed));
    }

    #[test]
    fn live_rows_apply_at_once() {
        let _g = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        let was = crate::mnk_on();
        m.change(at(MNK), 1);
        assert!(!crate::mnk_on(), "OFF is the second value");
        assert_eq!(m.note, "SAVED. ON NOW");
        m.change(at(MNK), -1);
        assert!(crate::mnk_on());
        crate::set_mnk(was);
    }

    #[test]
    fn key_bindings_are_shown_and_written() {
        let text = "# keys\r\nMouseSensitivity = 1.0\r\nRT = LMB\r\nY = F # car\r\nY = G\r\n";
        let edited = binds::edited(text, "Y", "E");
        assert_eq!(edited, "# keys\r\nMouseSensitivity = 1.0\r\nRT = LMB\r\nY = E\r\n");
        assert!(binds::edited("A = Shift\n", "LB", "Tab").ends_with("LB = Tab\n"));
        let b = binds::Binds::of(&edited);
        assert_eq!((b.value("rt").as_str(), b.value("Y").as_str(), b.value("LB").as_str()), ("LMB", "E", ""));
        assert_eq!(b.shown("LB"), "TAB");
        assert_eq!((binds::name(b'W').as_deref(), binds::name(1).as_deref(), binds::name(0x71).as_deref(), binds::name(0xFF)), (Some("W"), Some("Mouse1"), Some("F2"), None));
        let dir = tempfile::tempdir().unwrap();
        let mut m = menu(dir.path(), &no_env);
        m.shown = true;
        m.binds = Some(b);
        for at in 0..=binds::ROWS.len() {
            m.binds.as_mut().unwrap().at = at;
            let lines = m.lines();
            assert_eq!(lines.len(), LINES as usize);
            assert!(text_of(&lines).iter().any(|l| l.starts_with('>')));
            for line in text_of(&lines) {
                assert!(line.len() <= COLUMNS as usize && line.bytes().all(|c| drawable(c.to_ascii_uppercase())), "{line}");
            }
        }
        for (name, label, default) in binds::ROWS {
            assert!(name.len() < 20 && label.len() <= 27 && default.bytes().all(|c| drawable(c.to_ascii_uppercase())), "{name}");
        }
    }

    #[test]
    fn sensitivity_steps_and_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("input.ini");
        // SAFETY: no other test reads this variable.
        unsafe { std::env::set_var("VICTORY_INPUT_CONFIG", &file) };
        let mut b = binds::Binds::open().expect("a path");
        assert_eq!(b.sensitivity(1).as_deref(), Some("1.1"));
        assert_eq!(b.sensitivity(-1).as_deref(), Some("1.0"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("MouseSensitivity = 1.0"), "{text}");
        // SAFETY: as above.
        unsafe { std::env::remove_var("VICTORY_INPUT_CONFIG") };
    }

    #[test]
    fn the_box_paints_black_white_and_dim() {
        let lines = vec![plain("A"), Line { text: "A".into(), dim: true }];
        let colours = [&[0u8, 0, 0, 255][..], &[255; 4][..], &[128, 128, 128, 255][..]];
        let (w, h) = size(1);
        let pitch = (w as usize * 4).next_multiple_of(256);
        let out = painted(&lines, 1, colours, pitch);
        assert_eq!(out.len(), pitch * h as usize);
        let has = |row0: u32, c: &[u8]| (0..CELL.1).any(|dy| (0..CELL.0).any(|x| {
            let at = pitch * (RIM + row0 * CELL.1 + dy) as usize + (RIM + x) as usize * 4;
            &out[at..at + 4] == c
        }));
        assert!(has(0, colours[1]) && !has(0, colours[2]));
        assert!(has(1, colours[2]) && !has(1, colours[1]));
    }
}
