mod config;
mod icons;
pub mod library;
mod mixer;
mod native_stations;
mod player;
mod receiver;
mod sdk;
mod text_names;
mod tile_store;

use std::ptr::null_mut;
use std::{path::PathBuf, sync::OnceLock, time::Duration};
use windows_sys::Win32::System::{
    LibraryLoader::{GetModuleFileNameW, GetModuleHandleW},
    Threading::CreateThread,
};

static STATIONS: OnceLock<Vec<library::Station>> = OnceLock::new();
fn stations() -> &'static [library::Station] {
    STATIONS.get().map(Vec::as_slice).unwrap_or_default()
}

fn attach(root: PathBuf) {
    if let Ok(file) = std::fs::File::create(root.join("AirwaveVI.log")) {
        let _ = tracing_subscriber::fmt()
            .with_target(false)
            .with_writer(std::sync::Mutex::new(file))
            .try_init();
    }
    tracing::info!("Airwave VI {} starting", env!("CARGO_PKG_VERSION"));
    let names: Vec<_> = ["larp", "vodka"]
        .map(|host| {
            format!("{host}-image-b99f876b74d4a77f.dll\0")
                .encode_utf16()
                .collect::<Vec<_>>()
        })
        .into();
    for _ in 0..600 {
        let base = names
            .iter()
            .map(|name| unsafe { GetModuleHandleW(name.as_ptr()) as usize })
            .find(|&b| b != 0);
        if let Some(base) = base {
            if sdk::read::<u32>(base + 0x01df_f060) != Some(0x5641_5741) {
                tracing::error!("Unexpected InitStations signature");
                return;
            }
            let list = library::discover(&root.join("Stations"));
            if list.is_empty() {
                tracing::warn!("No stations under {:?}", root);
                return;
            }
            if STATIONS.set(list).is_err() {
                return;
            }
            if !icons::install(base)
                || !text_names::install(base)
                || !text_names::install_tracks(base)
                || !native_stations::install(base)
                || !mixer::install(base)
            {
                tracing::error!("Incompatible build or radio mod, leaving hooks disabled");
                return;
            }
            if let Err(e) = unsafe { minhook::MinHook::apply_queued() } {
                tracing::error!("Radio hooks failed {e:?}");
                return;
            }
            tracing::info!("Radio ready, {} configured stations", stations().len());
            player::run(base, root);
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    tracing::error!("Vodka 1.0.2.1 b99f876b image not found");
}

unsafe extern "system" fn start(module: *mut std::ffi::c_void) -> u32 {
    let mut buf = vec![0u16; 32768];
    let len = unsafe { GetModuleFileNameW(module, &mut buf[0], buf.len() as u32) } as usize;
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if let Some(dir) = path.parent() {
        attach(dir.join("AirwaveVI"));
    }
    0
}

/// # Safety
/// Called only by the Windows loader with a valid module handle. Vodka keeps the DLL loaded.
#[allow(non_snake_case)]
#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "system" fn DllMain(
    module: *mut std::ffi::c_void,
    reason: u32,
    _: *mut std::ffi::c_void,
) -> i32 {
    if reason == 1 {
        let thread = unsafe { CreateThread(null_mut(), 0, Some(start), module, 0, null_mut()) };
        if !thread.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(thread);
            }
        }
    }
    1
}
