//! The executable exports `D3D12SDKVersion` and `D3D12SDKPath` (see `d3d12_sdk.rs`): Windows'
//! Direct3D 12 reads them from the process's executable to load Microsoft's newer runtime
//! (the Agility SDK) from the `D3D12\` folder beside it. An executable exports nothing by
//! itself, so the linker is told to.
//!
//! Direct3D 12 reads `D3D12SDKVersion` when `d3d12.dll` is loaded. Linked the usual way it is
//! loaded before `main` runs, too early for the version `main` picks from the folder. Delay-loaded,
//! it is loaded on its first use, after `main` set the version.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:d3d12.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}
