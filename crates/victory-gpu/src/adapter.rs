//! The host GPU chosen by hand (`VICTORY_D3D12_ADAPTER`, from the Belobug fork): an
//! index or part of a name, or `auto` for the high-performance adapter with shader
//! model 6.6 (a notebook with an integrated and a discrete GPU, two cards).

use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

fn software(desc: &DXGI_ADAPTER_DESC1) -> bool {
    desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
        || (desc.VendorId == 0x1414 && desc.DeviceId == 0x8c)
}

fn adapter_matches(requested: &str, index: u32, name: &str) -> bool {
    if let Ok(wanted) = requested.parse::<u32>() {
        wanted == index
    } else {
        !requested.is_empty() && name.to_lowercase().contains(&requested.to_lowercase())
    }
}

fn adapter_desc(device: &ID3D12Device) -> windows::core::Result<DXGI_ADAPTER_DESC1> {
    // SAFETY: plain adapter queries for a live device.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        factory
            .EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid())?
            .GetDesc1()
    }
}

fn shader_model(device: &ID3D12Device) -> windows::core::Result<D3D_SHADER_MODEL> {
    let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL {
        HighestShaderModel: D3D_SHADER_MODEL_6_6,
    };
    // SAFETY: a feature structure of the requested type and size.
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_SHADER_MODEL,
            (&raw mut sm).cast(),
            size_of_val(&sm) as u32,
        )?;
    }
    Ok(sm.HighestShaderModel)
}

/// The highest shader model the host device offers, as the packed value (0x66 is 6.6): asks
/// from the newest known down, since a runtime refuses (E_INVALIDARG) a version it does not know.
fn highest_shader_model(device: &ID3D12Device) -> Option<i32> {
    [0x67, 0x66, 0x65, 0x64, 0x63, 0x62, 0x61, 0x60].into_iter().find_map(|asked| {
        let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL(asked) };
        // SAFETY: a feature structure of the requested type and size.
        unsafe {
            device
                .CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut sm).cast(), size_of_val(&sm) as u32)
                .ok()?;
        }
        Some(sm.HighestShaderModel.0)
    })
}

/// The Direct3D 12 runtime this process loaded (`D3D12Core.dll`'s path): the one in
/// `D3D12\` beside the executable, or Windows' own in System32.
fn loaded_runtime() -> String {
    use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    use windows::core::w;
    // SAFETY: a module query by name, and a buffer of the length given.
    unsafe {
        let Ok(module) = GetModuleHandleW(w!("D3D12Core.dll")) else {
            return "not loaded (d3d12.dll's own)".to_owned();
        };
        let mut buf = [0u16; 520];
        let n = GetModuleFileNameW(Some(module), &mut buf) as usize;
        String::from_utf16_lossy(&buf[..n.min(buf.len())])
    }
}

/// Writes down, always (error and warn levels show in every build), what the host Direct3D 12
/// offers, and a plain error where it cannot run the title: the translated shaders are shader
/// model 6.6, which Windows 10's own Direct3D 12 does not have (it stops at 6.5). Without this
/// line the title only closes, in a breakpoint, when its first pipeline is refused. Returns
/// whether the requirements are met.
pub fn log_requirements(device: &ID3D12Device) -> bool {
    let name = adapter_desc(device)
        .map(|d| String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_owned())
        .unwrap_or_else(|_| "(unknown adapter)".to_owned());
    let model = highest_shader_model(device);
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    // SAFETY: a feature structure of the requested type and size.
    let tier = unsafe {
        device
            .CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut options).cast(), size_of_val(&options) as u32)
            .ok()
            .map(|()| options.ResourceBindingTier.0)
    };
    let model_text = model.map_or("unknown".to_owned(), |m| format!("{}.{}", m >> 4, m & 15));
    let runtime = loaded_runtime();
    tracing::info!(
        adapter = %name,
        shader_model = %model_text,
        resource_binding_tier = ?tier,
        runtime = %runtime,
        "host Direct3D 12"
    );
    let mut ok = true;
    if !model.is_some_and(|m| m >= D3D_SHADER_MODEL_6_6.0) {
        ok = false;
        tracing::error!(
            adapter = %name,
            shader_model = %model_text,
            runtime = %runtime,
            "this PC's Direct3D 12 offers shader model {model_text} and the game needs 6.6: the game will close at its first shader. Windows 10 needs Microsoft's D3D12 runtime in bin\\D3D12 (run Install-Freakshow.cmd again, with internet); also update the video driver (it must support shader model 6.6)"
        );
    }
    if tier.is_some_and(|t| t < D3D12_RESOURCE_BINDING_TIER_3.0) {
        tracing::warn!(
            adapter = %name,
            tier = ?tier,
            "this GPU's resource binding tier is below 3: the game's bindless resources may not work on it"
        );
    }
    ok
}

/// Create the device used by the runtime and offline pipeline checks.
/// An explicit DXGI index or name in `VICTORY_D3D12_ADAPTER` takes priority.
/// Otherwise prefer a high-performance SM 6.6 adapter, then try DXGI's
/// default if there is no suitable enumerated adapter.
pub fn create_preferred_device() -> windows::core::Result<ID3D12Device> {
    let requested = std::env::var("VICTORY_D3D12_ADAPTER").unwrap_or_default();
    create_preferred_device_for(requested.trim())
}

/// [`create_preferred_device`] for `requested` (an index or part of a name; empty:
/// the high-performance adapter with shader model 6.6).
pub fn create_preferred_device_for(requested: &str) -> windows::core::Result<ID3D12Device> {
    // SAFETY: plain adapter queries and device creation.
    unsafe {
        let create = |adapter: Option<&IDXGIAdapter1>| -> windows::core::Result<ID3D12Device> {
            let mut device = None;
            match adapter {
                Some(adapter) => D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?,
                None => D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device)?,
            }
            device.ok_or_else(windows::core::Error::empty)
        };
        if !requested.is_empty() {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            for index in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(index) else {
                    break;
                };
                let desc = adapter.GetDesc1()?;
                let name = String::from_utf16_lossy(&desc.Description);
                if !software(&desc) && adapter_matches(requested, index, name.trim_end_matches('\0'))
                {
                    return create(Some(&adapter));
                }
            }
            return Err(windows::core::Error::new(
                DXGI_ERROR_NOT_FOUND,
                format!("VICTORY_D3D12_ADAPTER={requested} matched no hardware adapter"),
            ));
        }
        if let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) {
            for index in 0.. {
                let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                    index,
                    DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                ) else {
                    break;
                };
                if adapter.GetDesc1().is_ok_and(|desc| !software(&desc))
                    && let Ok(device) = create(Some(&adapter))
                    && shader_model(&device).is_ok_and(|sm| sm.0 >= D3D_SHADER_MODEL_6_6.0)
                {
                    return Ok(device);
                }
            }
        }
        create(None)
    }
}

#[cfg(test)]
#[test]
fn an_explicit_adapter_matches_an_index_or_name() {
    let nvidia = "NVIDIA GeForce RTX 3050 Laptop GPU";
    let integrated = "Intel(R) UHD Graphics";
    assert!(adapter_matches("1", 1, nvidia));
    assert!(!adapter_matches("1", 0, integrated));
    assert!(adapter_matches("geforce rtx 3050", 1, nvidia));
    assert!(!adapter_matches("nvidia", 0, integrated));
    assert!(!adapter_matches("", 0, integrated));
}

