//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

#[cfg(windows)]
mod ambient;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(windows)]
mod compose;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod cores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
pub mod dxgi;
pub mod fence;
pub mod frame;
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
mod adapter;
pub mod port_descriptors;
pub(crate) mod port_journal;
#[cfg(windows)]
mod land;
#[cfg(windows)]
mod loop2;
#[cfg(windows)]
mod loop6;
#[cfg(windows)]
mod loop7d;
#[cfg(windows)]
mod loop7g;
mod loop8a;
#[cfg(windows)]
mod loop8c;
mod loop8d;
mod loop8f;
mod loop8e;
mod loop8g;
mod loop9a;
mod loop9b;
mod loop9c;
mod loop9d;
mod loop9e;
mod loop9f;
#[cfg(windows)]
mod loop9g;
mod loop9i;
mod loop9j;
#[cfg(windows)]
mod loop8b;
#[cfg(windows)]
mod memtags;
pub mod list;
pub mod menu_settings;
pub mod object;
pub mod pipeline;
#[cfg(windows)]
mod picked;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod memory;
#[cfg(windows)]
mod shadow;
#[cfg(windows)]
mod tiles;
pub mod signature;
mod switch;
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texture;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod texback;

#[cfg(windows)]
pub use host::on_failure;

/// The F1 settings menu is shown (`host/menu.rs`, play and diagnostics builds). While it is, the
/// title sees no keyboard and no mouse from this PC (`victory-hle`'s `gameinput`; a pad still
/// works) and the cursor is free.
pub static SETTINGS_MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn mnk_flag() -> &'static std::sync::atomic::AtomicBool {
    static ON: std::sync::OnceLock<std::sync::atomic::AtomicBool> = std::sync::OnceLock::new();
    // On unless `VICTORY_MNK=0`; the menu's MOUSE AND KEYBOARD row changes it while the title runs.
    ON.get_or_init(|| std::sync::atomic::AtomicBool::new(std::env::var_os("VICTORY_MNK").is_none_or(|v| v != "0")))
}

/// Whether this PC's keyboard and mouse drive the stand-in gamepad (`gameinput`): on unless
/// `VICTORY_MNK=0` or the menu turned it off.
pub fn mnk_on() -> bool {
    mnk_flag().load(std::sync::atomic::Ordering::Relaxed)
}

/// The menu's MOUSE AND KEYBOARD row.
pub fn set_mnk(on: bool) {
    mnk_flag().store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Counts the changes the menu's KEY BINDINGS made to `input.ini`: `gameinput` reads the file
/// again when it moves.
pub static INPUT_BINDINGS_CHANGED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}
#[cfg(windows)]
pub use inplace::{title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view};
#[cfg(windows)]
pub use shadow::title_memory_write_combined;
#[cfg(windows)]
pub use watch::{
    kernel_writing, title_memory_allocated, title_memory_freed, title_memory_reading, title_memory_remapped,
    title_memory_remapping, title_memory_splitting, title_memory_unmapping, title_memory_written,
    writing as kernel_will_write,
};
