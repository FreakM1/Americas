//! Microsoft's newer Direct3D 12 runtime (the D3D12 Agility SDK), used when it sits in
//! `D3D12\` beside this executable (`bin\D3D12\D3D12Core.dll`, put there by
//! `tools\Install-Freakshow.ps1`).
//!
//! Windows 10's own Direct3D 12 stops at shader model 6.5 and every shader this emulator
//! translates is 6.6, so without the newer runtime the title cannot make a pipeline and
//! closes in seconds. Windows asks the executable for the runtime it wants by reading two
//! exported variables when `d3d12.dll` is loaded (it is delay-loaded, see `build.rs`, so
//! that this runs first): [`D3D12SDKVersion`] and [`D3D12SDKPath`]. Windows uses the
//! runtime in that folder only where its own is older.

use std::ffi::c_char;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The Agility SDK version asked for (the minor number of `1.<version>.x`).
#[unsafe(no_mangle)]
#[used]
#[allow(non_upper_case_globals)]
pub static D3D12SDKVersion: AtomicU32 = AtomicU32::new(614);

/// `D3D12SDKPath`'s value: a pointer to a C string.
#[repr(transparent)]
pub struct SdkPath(*const c_char);
// SAFETY: it points at a string literal, never written.
unsafe impl Sync for SdkPath {}

/// Where `D3D12Core.dll` is, relative to this executable's folder.
#[unsafe(no_mangle)]
#[used]
#[allow(non_upper_case_globals)]
pub static D3D12SDKPath: SdkPath = SdkPath(c".\\D3D12\\".as_ptr());

/// The Agility SDK version of a `D3D12Core.dll`: its file version is `1.<sdk>.<patch>.0`
/// (1.614.1.0), read from the file's VS_FIXEDFILEINFO.
fn agility_version(dll: &[u8]) -> Option<u32> {
    let signature = 0xFEEF_04BD_u32.to_le_bytes();
    let at = dll.windows(4).position(|w| w == signature)?;
    let most = u32::from_le_bytes(dll.get(at + 8..at + 12)?.try_into().ok()?);
    let (major, minor) = (most >> 16, most & 0xffff);
    (major == 1 && minor >= 600).then_some(minor)
}

/// The `D3D12SDKVersion` a `D3D12Core.dll` exports (Windows' own, in System32, says which
/// runtime it is), read from the PE export table.
fn exported_sdk_version(dll: &[u8]) -> Option<u32> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dll.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dll.get(at..at + 4)?.try_into().ok()?));
    let pe = u32_at(0x3c)? as usize;
    (dll.get(pe..pe + 4)? == b"PE\0\0").then_some(())?;
    let sections = usize::from(u16_at(pe + 6)?);
    let optional = pe + 24;
    let table = optional + usize::from(u16_at(pe + 20)?);
    // PE32+ only: the export directory is the first data directory, at 112.
    (u16_at(optional)? == 0x20b).then_some(())?;
    let offset = |rva: u32| -> Option<usize> {
        (0..sections).find_map(|i| {
            let s = table + i * 40;
            let (size, va, raw_size, raw) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
            (va <= rva && rva < va + size.max(raw_size)).then(|| (rva - va + raw) as usize)
        })
    };
    let exports = offset(u32_at(optional + 112)?)?;
    // NumberOfNames, AddressOfFunctions, AddressOfNames, AddressOfNameOrdinals
    let count = u32_at(exports + 24)? as usize;
    let functions_at = offset(u32_at(exports + 28)?)?;
    let names_at = offset(u32_at(exports + 32)?)?;
    let ordinals_at = offset(u32_at(exports + 36)?)?;
    (0..count).find_map(|i| {
        let name = offset(u32_at(names_at + 4 * i)?)?;
        if dll.get(name..name + 16)? != b"D3D12SDKVersion\0" {
            return None;
        }
        let ordinal = usize::from(u16_at(ordinals_at + 2 * i)?);
        u32_at(offset(u32_at(functions_at + 4 * ordinal)?)?)
    })
}

/// The version asked for where no `D3D12\D3D12Core.dll` is beside this program: Windows'
/// own runtime's (the one exported by System32's `D3D12Core.dll`), at most 614, so Windows
/// keeps its own. 4 (the first Agility SDK's) where that file is missing or unreadable.
fn os_runtime() -> u32 {
    let system = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    std::fs::read(system.join("System32").join("D3D12Core.dll"))
        .ok()
        .and_then(|dll| exported_sdk_version(&dll))
        .map_or(4, |v| v.min(614))
}

/// Chooses the `D3D12SDKVersion` from the `D3D12\D3D12Core.dll` beside this executable (its
/// own version), or Windows' own runtime's where there is none. First thing in `main`:
/// Windows reads the version when Direct3D 12 is first used.
pub(crate) fn match_d3d12_core() {
    let Some(core) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("D3D12").join("D3D12Core.dll")))
    else {
        return;
    };
    let Ok(bytes) = std::fs::read(&core) else {
        D3D12SDKVersion.store(os_runtime(), Relaxed);
        return;
    };
    match agility_version(&bytes) {
        Some(v) => D3D12SDKVersion.store(v, Relaxed),
        None => {
            D3D12SDKVersion.store(os_runtime(), Relaxed);
            eprintln!("{} is not a D3D12 Agility SDK runtime Windows can use: Windows' own is used.", core.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_version_resource_gives_the_sdk_version() {
        let mut dll = vec![0u8; 64];
        dll.extend_from_slice(&0xFEEF_04BD_u32.to_le_bytes());
        dll.extend_from_slice(&0x0001_0000_u32.to_le_bytes());
        dll.extend_from_slice(&((1u32 << 16) | 614).to_le_bytes());
        assert_eq!(agility_version(&dll), Some(614));
        assert_eq!(agility_version(&[0u8; 64]), None);
    }

    #[test]
    fn garbage_has_no_exported_version() {
        assert_eq!(exported_sdk_version(&[0u8; 16]), None);
        assert_eq!(exported_sdk_version(b"MZ"), None);
    }
}
