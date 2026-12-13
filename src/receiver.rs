// Adapted for Airwave VI, 2026-12-13, from fxceless/bbc-mods (GPL-3.0-or-later). See NOTICE.md.
use crate::sdk::read;
const RVA_RADIO_STATION_MGR: usize = 0x0AB5_CDF8;
const RVA_UI_FRONTEND_ACTIVE: usize = 0x0984_8C01;
const RVA_USER_PAUSE: usize = 0x0ABB_E2E0;
const RVA_MENU_PAUSE: usize = 0x0ABB_E2E1;
const RVA_SYS_PAUSE: usize = 0x0744_6278;
const STATION_LISTENERS_COUNT: usize = 0x354;
const STATION_LISTENERS_ARRAY: usize = 0x358;
const EMITTER_STATION: usize = 0x1C0;
const EMITTER_ACTIVE: usize = 0x3D7;

const EMITTER_POSITION_PTR: usize = 0x418;
// A running vehicle may remain audible as a world emitter after the player exits.
fn radio_on(station_ptr: usize, allow_world: bool) -> Option<bool> {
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
            || (!allow_world
                && read::<usize>(e + EMITTER_POSITION_PTR).is_some_and(|p| p > 0x10000))
        {
            continue;
        }
        // +0x38c changes to zero on exit before the car's emitter is gone.
        // Leave the audible range and the interior/exterior transition to the
        // engine, until it actually disables or removes the source (+0x3d7).
        if read::<u8>(e + EMITTER_ACTIVE).unwrap_or(0) != 0 {
            return Some(true);
        }
    }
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

pub fn playing(base: usize, selected: usize, last: usize) -> usize {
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
    let id = match selected {
        0 => last,
        id => id,
    };
    if let Some(ptr) = crate::native_stations::station_ptr(id)
        && radio_on(ptr, selected == 0) == Some(true)
    {
        return id;
    }
    0
}
