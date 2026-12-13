// Adapted for Airwave VI, 2026-12-13, from fxceless/bbc-mods (GPL-3.0-or-later). See NOTICE.md.
use crate::sdk::read;
const RVA_AUDIO_SLIDER_RADIO: usize = 0x09F1_5E98; // index 1 = Music / Radio slider (0..10)
const RVA_RADIO_STATION_MGR: usize = 0x0AB5_CDF8;
const RVA_UI_FRONTEND_ACTIVE: usize = 0x0984_8C01;
const RVA_USER_PAUSE: usize = 0x0ABB_E2E0;
const RVA_MENU_PAUSE: usize = 0x0ABB_E2E1;
const RVA_SYS_PAUSE: usize = 0x0744_6278;
const STATION_LISTENERS_COUNT: usize = 0x354;
const STATION_LISTENERS_ARRAY: usize = 0x358;
const EMITTER_STATION: usize = 0x1C0;
const EMITTER_ACTIVE: usize = 0x3D7;
const EMITTER_RADIO_ON: usize = 0x38C;
const EMITTER_POSITION_PTR: usize = 0x418;
/// Whether a vehicle radio (an emitter tuned to `station_ptr` with no world position of its own) is switched
/// on. Switching the car radio off keeps it tuned and listed, only `+0x3D7` drops to 0; a radio still off since
/// the player got in has no emitter listed at all. `None` = unreadable.
pub fn vehicle_radio_on(station_ptr: usize) -> Option<bool> {
    if station_ptr < 0x10000 {
        return None;
    }
    let count = read::<u32>(station_ptr + STATION_LISTENERS_COUNT)? as usize;
    // No listener at all (the array pointer is then null): nothing plays it, the vehicle radio is off.
    if count == 0 {
        return Some(false);
    }
    let arr = read::<usize>(station_ptr + STATION_LISTENERS_ARRAY).filter(|&p| p > 0x10000)?;
    for i in 0..count.min(64) {
        let Some(e) = read::<usize>(arr + i * 8).filter(|&p| p > 0x10000) else {
            continue;
        };
        if read::<usize>(e + EMITTER_STATION) != Some(station_ptr)
            || read::<usize>(e + EMITTER_POSITION_PTR).is_some_and(|p| p > 0x10000)
        {
            continue;
        }
        // `+0x3D7` alone is not enough: a vehicle entered with its radio off (the player's own car) keeps it at 1.
        // Measured (3D7, 3D8, 38C): entered off (1, 0, 0); on (1, 1, 1); on with the engine running (1, 0, 1);
        // switched off with A (0, 0, 0). So on = 3D7 and the u32 at `+0x38C`.
        if read::<u8>(e + EMITTER_ACTIVE).unwrap_or(0) != 0
            && read::<u32>(e + EMITTER_RADIO_ON).unwrap_or(0) != 0
        {
            return Some(true);
        }
    }
    // No vehicle emitter tuned to it: a vehicle whose radio is off and was never switched on since the player got
    // in (a world set playing the station keeps it running; that one has a position and is skipped above).
    Some(false)
}

/// 1-based selection, zero when untuned.
pub fn tuned(base: usize) -> usize {
    let Some(mgr) = read::<usize>(base + RVA_RADIO_STATION_MGR).filter(|m| *m > 0x10000) else {
        return 0;
    };
    let station = read::<usize>(mgr + 0xf60).unwrap_or(0);
    crate::native_stations::lookup_by_ptr(station).unwrap_or(0)
}

pub fn playing(base: usize) -> usize {
    if [
        RVA_UI_FRONTEND_ACTIVE,
        RVA_USER_PAUSE,
        RVA_MENU_PAUSE,
        RVA_SYS_PAUSE,
    ]
    .iter()
    .any(|r| read::<u8>(base + r) != Some(0))
    {
        return 0;
    }
    let id = tuned(base);
    if let Some(ptr) = crate::native_stations::station_ptr(id)
        && vehicle_radio_on(ptr) == Some(true)
    {
        return id;
    }
    0
}

pub fn volume(base: usize) -> f32 {
    read::<u32>(base + RVA_AUDIO_SLIDER_RADIO)
        .unwrap_or(7)
        .min(10) as f32
        * 0.045
}
