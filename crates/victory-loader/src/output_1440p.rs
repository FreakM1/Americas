//! A 2560x1440 SDR output for the Series X profile of the 1.0.2.1 retail
//! image (`VICTORY_NATIVE_1440P=1`; `VICTORY_RENDER_1080P=1` for a scene of
//! 1920x1080 scaled to it). Off without either variable.
//!
//! The title presents at 3840x2160 on Series X, its scene drawn at 2560x1440
//! and scaled up by its own temporal pass. Four places of the image make
//! that, and are changed in memory after it is mapped and before any of its
//! code runs (the VIctory-NVIDIA repository's `native_1440p::prepare` does
//! the same to the file's bytes before they are mapped; the offsets and the
//! idea are its, from DexNom's fork, GPL-3.0-or-later):
//!
//! - the SDR display mode (16 bytes at +0x615c100, the last of the title's
//!   table of modes: 720p, 936p, 1080p, 1440p, 2160p): 2560x1440;
//! - the scanout reservation (`mov ecx, 0x04000000` at +0x247ad4a): room for
//!   two tiled 1440p buffers instead of two 4K ones;
//! - the temporal pass's scene scale (+0x28f1e7e, 2/3 of the output): 1.0
//!   (a 2560x1440 scene) or 0.75 (1920x1080). `VICTORY_RENDER_SCALE` patches
//!   the same float; whichever ran first stays (this one then leaves it);
//! - the Settings screen's viewport size load (+0x58048d4), which reads the
//!   legacy 3840x2160 constant: it is pointed at the mode of the first place.
//!
//! Series X only: the temporal pass is not used on Series S (FSR), and the
//! scale is never 1.0 there. Every place is checked first (the first by the
//! hash of its stock bytes, the others by their few stock bytes); nothing at
//! all is written unless the mode, the reservation and the viewport load are
//! all the stock ones.

pub const SDR_MODE: u32 = 0x0615_c100;
const STOCK_SDR_MODE: &str = "abfb5438d8153b6a0b8d08f33f4f0066e5383925b55aacc5f669131f3f51d4cf";
pub const SCANOUT_RESERVATION: u32 = 0x0247_ad4a;
pub const TEMPORAL_SCALE: u32 = 0x028f_1e7e;
pub const UI_VIEWPORT_LOAD: u32 = 0x0580_48d4;
pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;

/// What was asked for: the scene's size, or `None` (not asked for).
pub fn asked() -> Option<(u32, u32)> {
    let on = |name: &str| std::env::var_os(name).is_some_and(|v| v != "0" && !v.is_empty());
    if on("VICTORY_RENDER_1080P") {
        Some((1920, 1080))
    } else if on("VICTORY_NATIVE_1440P") {
        Some((WIDTH, HEIGHT))
    } else {
        None
    }
}

/// The title's reservation for two scanout buffers (RGBA8, tiled in 64 KiB
/// blocks of 128x128 pixels) of `width` x `height`, rounded to 2 MiB as its
/// allocation check does.
pub fn scanout_pool(width: u32, height: u32) -> u32 {
    let blocks = u64::from(width.div_ceil(128)) * u64::from(height.div_ceil(128));
    let bytes = (blocks * 65_536 * 2).next_multiple_of(2 << 20);
    u32::try_from(bytes).unwrap_or(u32::MAX)
}

/// Bytes to write: (rva, bytes).
pub type Writes = Vec<(u32, Vec<u8>)>;

/// What to write for a scene of `scene`, reading the image with `read(rva,
/// length)`. `Err` says why nothing may be written; a scale already changed
/// by something else is only left out of the writes (and said in `notes`).
pub fn plan(read: &dyn Fn(u32, usize) -> Option<Vec<u8>>, scene: (u32, u32), notes: &mut Vec<String>) -> Result<Writes, String> {
    let get = |rva: u32, len: usize, what: &str| read(rva, len).ok_or_else(|| format!("{what}: outside the image"));
    let mode = get(SDR_MODE, 16, "SDR mode")?;
    if blake3::hash(&mode).to_hex().as_str() != STOCK_SDR_MODE {
        return Err("the SDR display mode is not the stock one (another build, or already changed)".into());
    }
    let reservation = get(SCANOUT_RESERVATION, 5, "scanout reservation")?;
    if reservation != [0xb9, 0, 0, 0, 4] {
        return Err("the scanout reservation is not the stock one".into());
    }
    let viewport = get(UI_VIEWPORT_LOAD, 8, "viewport load")?;
    if viewport != [0xc5, 0xfb, 0x10, 0x0d, 0x10, 0xf0, 0x13, 0x05] {
        return Err("the Settings viewport size load is not the stock one".into());
    }
    let mut writes = Writes::new();
    let mut new_mode = mode;
    new_mode[..4].copy_from_slice(&WIDTH.to_le_bytes());
    new_mode[4..8].copy_from_slice(&HEIGHT.to_le_bytes());
    writes.push((SDR_MODE, new_mode));
    let mut new_reservation = reservation;
    new_reservation[1..].copy_from_slice(&scanout_pool(WIDTH, HEIGHT).to_le_bytes());
    writes.push((SCANOUT_RESERVATION, new_reservation));
    let displacement = (SDR_MODE as i32) - (UI_VIEWPORT_LOAD as i32 + 8);
    let mut new_viewport = viewport;
    new_viewport[4..].copy_from_slice(&displacement.to_le_bytes());
    writes.push((UI_VIEWPORT_LOAD, new_viewport));
    let scale = get(TEMPORAL_SCALE, 4, "temporal scale")?;
    if scale == (2.0f32 / 3.0).to_le_bytes() {
        writes.push((TEMPORAL_SCALE, (scene.0 as f32 / WIDTH as f32).to_le_bytes().to_vec()));
    } else {
        notes.push(format!(
            "the temporal scene scale is {:?}, not the stock 2/3 (VICTORY_RENDER_SCALE?): left as it is",
            f32::from_le_bytes([scale[0], scale[1], scale[2], scale[3]])
        ));
    }
    Ok(writes)
}

/// Applies [`plan`] to the mapped image at `base` (`size` bytes). Returns the
/// scene's size when written.
///
/// # Safety
/// The image stays mapped at `base` and no thread runs its code yet.
#[cfg(windows)]
pub unsafe fn apply(base: usize, size: usize, scene: (u32, u32)) -> Result<(u32, u32), String> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let read = |rva: u32, len: usize| {
        let end = (rva as usize).checked_add(len)?;
        // SAFETY: inside the mapped image (checked against `size`).
        (end <= size).then(|| unsafe { std::slice::from_raw_parts((base + rva as usize) as *const u8, len) }.to_vec())
    };
    let mut notes = Vec::new();
    let writes = plan(&read, scene, &mut notes)?;
    for note in notes {
        tracing::warn!("1440p output: {note}");
    }
    for (rva, bytes) in &writes {
        let at = (base + *rva as usize) as *mut u8;
        let mut old = 0;
        // SAFETY: those bytes only, made writable for this and put back;
        // nothing runs them yet.
        unsafe {
            if VirtualProtect(at as *const _, bytes.len(), PAGE_READWRITE, &mut old) == 0 {
                return Err(format!("Windows would not make +{rva:#x} writable"));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            VirtualProtect(at as *const _, bytes.len(), old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), at as *const _, bytes.len());
        }
        tracing::info!(rva = %format_args!("{rva:#x}"), "1440p output: patched");
    }
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_sizes() {
        // The stock reservation is two 4K buffers.
        assert_eq!(scanout_pool(3840, 2160), 0x0400_0000);
        assert_eq!(scanout_pool(2560, 1440), 0x01E0_0000);
    }

    /// With the retail executable at `../game_scarlett_master.exe` or named
    /// by `VICTORY_DISPLAY_PROFILE_TEST_IMAGE` (not part of the repository):
    /// the stock places are accepted, the plan holds 1440p, and a second pass
    /// over the written bytes is refused. Without the file, nothing is checked.
    #[test]
    fn plans_for_the_retail_image() {
        let path = std::env::var_os("VICTORY_DISPLAY_PROFILE_TEST_IMAGE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../game_scarlett_master.exe"));
        let Ok(bytes) = std::fs::read(path) else { return };
        let image = crate::prepare(&bytes).unwrap();
        let info = image.info.clone();
        let offset = |rva: u32| info.rva_to_file_offset(rva).unwrap() as usize;
        for scene in [(2560, 1440), (1920, 1080)] {
            let mut copy = image.bytes.clone();
            let read = |copy: &[u8], rva: u32, len: usize| {
                let at = offset(rva);
                copy.get(at..at + len).map(<[u8]>::to_vec)
            };
            let mut notes = Vec::new();
            let writes = plan(&|rva, len| read(&copy, rva, len), scene, &mut notes).unwrap();
            assert!(notes.is_empty());
            assert_eq!(writes.len(), 4);
            for (rva, new) in &writes {
                let at = offset(*rva);
                copy[at..at + new.len()].copy_from_slice(new);
            }
            let at = offset(SDR_MODE);
            assert_eq!(copy[at..at + 4], WIDTH.to_le_bytes());
            let at = offset(TEMPORAL_SCALE);
            assert_eq!(f32::from_le_bytes(copy[at..at + 4].try_into().unwrap()), scene.0 as f32 / WIDTH as f32);
            assert!(plan(&|rva, len| read(&copy, rva, len), scene, &mut Vec::new()).is_err());
        }
    }
}
