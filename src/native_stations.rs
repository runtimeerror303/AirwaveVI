// Adapted for Airwave VI, 2026-12-13, from fxceless/bbc-mods (GPL-3.0-or-later). See NOTICE.md.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::icons;
use crate::sdk::{self, read};

pub const MAX_NATIVE_STATIONS: usize = 32;
pub const CUSTOM_STATION_HASH_BASE: u32 = 0xA17E_3000;
pub const CUSTOM_LABEL_HASH_BASE: u32 = 0xA17E_3100;

const RVA_INIT_STATIONS: usize = 0x01DF_F060;
const ENTRY_INIT_STATIONS: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xE0, 0x00, 0x00, 0x00,
];

const RVA_GET_UI_DATA: usize = 0x04C0_7E20;
const ENTRY_GET_UI_DATA: &[u8] = &[0x48, 0x8B, 0x05, 0xD1, 0x4F, 0xF5, 0x05];

const RVA_GAME_NEW: usize = 0x04F9_7130;
const ENTRY_GAME_NEW: &[u8] = &[0xBA, 0x10, 0x00, 0x00, 0x00, 0xE9, 0x36, 0x50];

const MGR_UI_TABLE_PTR: usize = 0x08;
const MGR_UI_TABLE_COUNT: usize = 0x10;
const MGR_STATIONS_ARRAY: usize = 0x40;
const MGR_STATIONS_CAP: usize = 256;
const MGR_NUM_STATIONS: usize = 0x840;
const MGR_NUM_WHEEL_STATIONS: usize = 0x964;
const MGR_DIRTY_SORT: usize = 0x978;

const STATION_OBJ_SIZE: usize = 0x670;
const STATION_META_OFF: usize = 0x360;
const UI_ENTRY_STRIDE: usize = 0x18;

static BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_INIT_STATIONS: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_UI_DATA: AtomicUsize = AtomicUsize::new(0);
static HAVE_CREATORS: AtomicBool = AtomicBool::new(false);
static REGISTERED_COUNT: AtomicUsize = AtomicUsize::new(0);

struct NativeSlot {
    station_ptr: AtomicUsize,
    station_hash: AtomicU32,
    label_hash: AtomicU32,
    icon_hash: AtomicU64,
    extra_flags: AtomicU32,
}

impl NativeSlot {
    const fn empty() -> Self {
        Self {
            station_ptr: AtomicUsize::new(0),
            station_hash: AtomicU32::new(0),
            label_hash: AtomicU32::new(0),
            icon_hash: AtomicU64::new(0),
            extra_flags: AtomicU32::new(0),
        }
    }
}

static SLOTS: [NativeSlot; MAX_NATIVE_STATIONS] =
    [const { NativeSlot::empty() }; MAX_NATIVE_STATIONS];

#[repr(align(16))]
struct AlignedMeta([u8; 128]);

#[inline]
pub fn lookup_by_ptr(ptr: usize) -> Option<usize> {
    if ptr == 0 {
        return None;
    }
    let n = REGISTERED_COUNT
        .load(Ordering::Acquire)
        .min(MAX_NATIVE_STATIONS);
    for (i, slot) in SLOTS.iter().enumerate().take(n) {
        if slot.station_ptr.load(Ordering::Relaxed) == ptr {
            return Some(i + 1);
        }
    }
    None
}

/// The game's `audRadioStation*` of native custom station `idx_1based` (1 = first configured station).
pub fn station_ptr(idx_1based: usize) -> Option<usize> {
    let n = REGISTERED_COUNT
        .load(Ordering::Acquire)
        .min(MAX_NATIVE_STATIONS);
    (idx_1based >= 1 && idx_1based <= n)
        .then(|| SLOTS[idx_1based - 1].station_ptr.load(Ordering::Relaxed))
        .filter(|&p| p != 0)
}

#[inline]
pub fn lookup_by_hash(hash: u32) -> Option<usize> {
    let n = REGISTERED_COUNT
        .load(Ordering::Acquire)
        .min(MAX_NATIVE_STATIONS);
    if n == 0 || hash < CUSTOM_STATION_HASH_BASE {
        return None;
    }
    let idx = (hash - CUSTOM_STATION_HASH_BASE) as usize;
    if idx < n && SLOTS[idx].station_hash.load(Ordering::Relaxed) == hash {
        Some(idx)
    } else {
        None
    }
}

#[inline]
fn is_visible_wheel_flags(flags: u32) -> bool {
    (flags & 0x0C) != 4 && (flags & 0x30) != 0x10
}

fn harvest_stock_ui_icons(mgr: usize, stock_hashes: &[u32]) -> Vec<(u64, u32)> {
    let mut out = Vec::new();
    let Some(table) = read::<usize>(mgr + MGR_UI_TABLE_PTR).filter(|&p| p > 0x10000) else {
        return out;
    };
    let count = read::<u16>(mgr + MGR_UI_TABLE_COUNT).unwrap_or(0) as usize;
    if count == 0 || count > 512 {
        return out;
    }

    for i in 0..count {
        let entry = table + i * UI_ENTRY_STRIDE;
        let Some(sh) = read::<u32>(entry) else {
            continue;
        };
        let Some(icon) = read::<u64>(entry + 8) else {
            continue;
        };
        let Some(flags) = read::<u32>(entry + 0x10) else {
            continue;
        };
        if icon != 0 && stock_hashes.contains(&sh) {
            out.push((icon, flags));
        }
    }
    if out.is_empty() {
        for i in 0..count {
            let entry = table + i * UI_ENTRY_STRIDE;
            let Some(icon) = read::<u64>(entry + 8) else {
                continue;
            };
            let Some(flags) = read::<u32>(entry + 0x10) else {
                continue;
            };
            if icon != 0 {
                out.push((icon, flags));
            }
        }
    }
    out
}

unsafe extern "win64" fn hook_init_stations(mgr: usize) {
    type Orig = unsafe extern "win64" fn(usize);
    let orig: Orig = unsafe { std::mem::transmute(ORIG_INIT_STATIONS.load(Ordering::Acquire)) };
    unsafe { orig(mgr) };

    if !HAVE_CREATORS.load(Ordering::Acquire) || mgr < 0x10000 {
        return;
    }
    if REGISTERED_COUNT.load(Ordering::Acquire) > 0 {
        return;
    }

    let base = BASE.load(Ordering::Acquire);
    let stock_num = read::<u32>(mgr + MGR_NUM_STATIONS).unwrap_or(0) as usize;
    let stock_wheel = read::<u32>(mgr + MGR_NUM_WHEEL_STATIONS).unwrap_or(0) as usize;

    if stock_num == 0 || stock_num >= MGR_STATIONS_CAP - 1 {
        tracing::warn!(
            "Airwave: InitStations unexpected stock_num={stock_num}; skipping native registration"
        );
        return;
    }

    let mut template_meta: usize = 0;
    let mut template = 0usize;
    let mut max_wheel_pos: u32 = 0;
    let mut visible_stock_hashes: Vec<u32> = Vec::new();
    for i in 0..stock_num {
        let Some(st_ptr) = read::<usize>(mgr + MGR_STATIONS_ARRAY + i * 8).filter(|&p| p > 0x10000)
        else {
            continue;
        };
        let Some(meta_ptr) = read::<usize>(st_ptr + STATION_META_OFF).filter(|&p| p > 0x10000)
        else {
            continue;
        };
        let Some(flags) = read::<u32>(meta_ptr + 1) else {
            continue;
        };
        if is_visible_wheel_flags(flags) {
            if read::<u32>(meta_ptr + 8) == Some(0xa7e557a1) {
                template = st_ptr;
                template_meta = meta_ptr;
            }
            if let Some(pos) = read::<u32>(meta_ptr + 0x0C)
                && pos < 100_000
                && pos > max_wheel_pos
            {
                max_wheel_pos = pos;
            }
            if let Some(sh) = read::<u32>(meta_ptr + 0x08) {
                visible_stock_hashes.push(sh);
            }
        }
    }

    if template_meta == 0
        || ![(0, 0), (0x18, 0x20), (0x190, 0x198), (0x268, 0x270)]
            .iter()
            .all(|&(a, b)| read::<usize>(template + a) == Some(template + b))
    {
        tracing::warn!("Airwave: InitStations found no visible stock station template");
        return;
    }

    let stock_icons = harvest_stock_ui_icons(mgr, &visible_stock_hashes);
    // A stock station icon tile, as the record template of the custom stations' own tile store
    // (`tile_store.rs`): same format and size. Its record itself is never handed out.
    match stock_icons.first() {
        Some(&(icon, _)) => {
            icons::set_template_icon_id(icon);
            tracing::info!(
                "Airwave icons: stock tile {icon:#x} is the custom stations' tile record template"
            );
        }
        None => {
            tracing::warn!("Airwave icons: no stock station icon tile; custom stations show none")
        }
    }
    let use_custom_icons = icons::icons_ready();

    let stations = crate::stations();
    if stations.is_empty() {
        tracing::info!("Airwave: 0 custom stations configured; native wheel left stock");
        return;
    }

    let max_to_add = stations
        .len()
        .min(MAX_NATIVE_STATIONS)
        .min((MGR_STATIONS_CAP - 4).saturating_sub(stock_num));

    type GameNew = unsafe extern "win64" fn(usize) -> usize;
    let game_new: GameNew = unsafe { std::mem::transmute(base + RVA_GAME_NEW) };
    let mut cur_num = stock_num;
    let mut cur_wheel = stock_wheel;
    let mut added: usize = 0;

    for (i, station) in stations.iter().take(max_to_add).enumerate() {
        let mut meta_buf = Box::new(AlignedMeta([0u8; 128]));
        unsafe {
            std::ptr::copy_nonoverlapping(
                template_meta as *const u8,
                meta_buf.0.as_mut_ptr(),
                0x40,
            );
        }
        let mut flags = u32::from_le_bytes(meta_buf.0[1..5].try_into().unwrap());
        flags &= !0x3C;
        meta_buf.0[1..5].copy_from_slice(&flags.to_le_bytes());

        let station_hash = CUSTOM_STATION_HASH_BASE + i as u32;
        let label_hash = CUSTOM_LABEL_HASH_BASE + i as u32;
        let wheel_pos = max_wheel_pos.saturating_add(1 + i as u32);

        meta_buf.0[0x08..0x0C].copy_from_slice(&station_hash.to_le_bytes());
        meta_buf.0[0x0C..0x10].copy_from_slice(&wheel_pos.to_le_bytes());
        // Keep the initialized VCRR schedule, without sharing its mixer effect or track references.
        meta_buf.0[0x14..0x18].fill(0xff);
        meta_buf.0[0x18..0x40].fill(0);
        meta_buf.0[0x2c..0x30].fill(0xff);

        let meta_leaked: &'static mut AlignedMeta = Box::leak(meta_buf);
        let meta_ptr = meta_leaked.0.as_ptr() as usize;

        let st_ptr = unsafe { game_new(STATION_OBJ_SIZE) };
        if st_ptr == 0 {
            tracing::warn!("Airwave: game_new(0x670) failed at station {i}");
            break;
        }
        unsafe {
            // Idle station layout and resets adapted from c4k3ss setup.rs (NOTICE-MIT.txt).
            // Preserve the template's initialized playlist. Each copy needs private
            // stream storage, listeners, sound ID and physical slot.
            std::ptr::copy_nonoverlapping(
                template as *const u8,
                st_ptr as *mut u8,
                STATION_OBJ_SIZE,
            );
            for (off, delta) in [(0, 0), (0x18, 0x20), (0x190, 0x198), (0x268, 0x270)] {
                ((st_ptr + off) as *mut usize).write(st_ptr + delta);
            }
            ((st_ptr + STATION_META_OFF) as *mut usize).write(meta_ptr);
            let bytes = std::slice::from_raw_parts_mut(st_ptr as *mut u8, STATION_OBJ_SIZE);
            bytes[8..10].fill(0xff);
            for range in [
                0x14..0x18,
                0x20..0x120,
                0x330..0x360,
                0x368..0x3a0,
                0x3e7..0x60a,
            ] {
                bytes[range].fill(0);
            }
            bytes[0x330..0x334].fill(0xff);
            bytes[0x340] = 0x7f;
            bytes[0x348] = 0x7f;
            bytes[0x3a0..0x3a8].copy_from_slice(&(-1f64).to_le_bytes());
            bytes[0x61c..0x620].fill(0xff);
        }

        crate::text_names::set_name(i, &station.name);

        let extra_flags = stock_icons
            .get(i % stock_icons.len().max(1))
            .map_or(0, |&(_, f)| f);
        // Never a visible stock station's own tile (shared tile = vanishing icon + streaming crash).
        let icon_hash = if use_custom_icons {
            icons::icon_id(i)
        } else {
            0
        };

        SLOTS[added]
            .station_hash
            .store(station_hash, Ordering::Relaxed);
        SLOTS[added].label_hash.store(label_hash, Ordering::Relaxed);
        SLOTS[added].icon_hash.store(icon_hash, Ordering::Relaxed);
        SLOTS[added]
            .extra_flags
            .store(extra_flags, Ordering::Relaxed);
        SLOTS[added].station_ptr.store(st_ptr, Ordering::Release);

        unsafe {
            ((mgr + MGR_STATIONS_ARRAY + cur_num * 8) as *mut usize).write(st_ptr);
        }
        cur_num += 1;
        cur_wheel += 1;
        added += 1;
        REGISTERED_COUNT.store(added, Ordering::Release);
    }

    if added > 0 {
        unsafe {
            ((mgr + MGR_NUM_STATIONS) as *mut u32).write(cur_num as u32);
            ((mgr + MGR_NUM_WHEEL_STATIONS) as *mut u32).write(cur_wheel as u32);
            ((mgr + MGR_DIRTY_SORT) as *mut u8).write(1);
        }
        tracing::info!(
            "Airwave: registered {added} native audRadioStation entries (stock={stock_num}/{stock_wheel}, total={cur_num}/{cur_wheel}, custom_icons={use_custom_icons})"
        );
    }
}

unsafe extern "win64" fn hook_get_ui_data(station_hash: u32, out_ptr: *mut u8) {
    if !out_ptr.is_null()
        && let Some(idx) = lookup_by_hash(station_hash)
    {
        let slot = &SLOTS[idx];
        let label_hash = slot.label_hash.load(Ordering::Relaxed);
        let icon_hash = slot.icon_hash.load(Ordering::Relaxed);
        let extra_flags = slot.extra_flags.load(Ordering::Relaxed);
        unsafe {
            (out_ptr as *mut u32).write_unaligned(station_hash);
            (out_ptr.add(4) as *mut u32).write_unaligned(label_hash);
            (out_ptr.add(8) as *mut u64).write_unaligned(icon_hash);
            (out_ptr.add(0x10) as *mut u32).write_unaligned(extra_flags);
        }
        return;
    }
    type Orig = unsafe extern "win64" fn(u32, *mut u8);
    let orig: Orig = unsafe { std::mem::transmute(ORIG_GET_UI_DATA.load(Ordering::Acquire)) };
    unsafe { orig(station_hash, out_ptr) };
}

pub fn install(base: usize) -> bool {
    BASE.store(base, Ordering::Release);
    let check = |rva: usize, expected: &[u8]| -> bool {
        unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
    };

    let creators_ok = check(RVA_GAME_NEW, ENTRY_GAME_NEW);
    HAVE_CREATORS.store(creators_ok, Ordering::Release);
    if !creators_ok {
        tracing::warn!(
            "Airwave: audRadioStation creator bytes differ; native registration disabled"
        );
        return false;
    }

    let place = |name: &str,
                 rva: usize,
                 entry: &[u8],
                 rip_rel: &[usize],
                 hook: usize,
                 orig: &AtomicUsize|
     -> bool {
        if !check(rva, entry) {
            tracing::warn!("Airwave: {name} bytes differ at {:#x}; skipped", base + rva);
            return false;
        }
        match unsafe { sdk::detour(base + rva, entry, rip_rel, hook, orig) } {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("Airwave: {name} detour failed: {e}");
                false
            }
        }
    };

    let ok_ui = place(
        "GetRadioStationUiData",
        RVA_GET_UI_DATA,
        ENTRY_GET_UI_DATA,
        &[3],
        hook_get_ui_data as *const () as usize,
        &ORIG_GET_UI_DATA,
    );
    if !ok_ui {
        HAVE_CREATORS.store(false, Ordering::Release);
        return false;
    }

    let ok_init = place(
        "InitStations",
        RVA_INIT_STATIONS,
        ENTRY_INIT_STATIONS,
        &[],
        hook_init_stations as *const () as usize,
        &ORIG_INIT_STATIONS,
    );

    tracing::info!("Airwave: native audRadioStation hooks placed (init={ok_init}, ui={ok_ui})");
    ok_init
}
