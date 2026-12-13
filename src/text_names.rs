// Adapted for Airwave VI, 2026-12-13, from fxceless/bbc-mods (GPL-3.0-or-later). See NOTICE.md.
use std::ffi::CString;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::native_stations::{CUSTOM_LABEL_HASH_BASE, MAX_NATIVE_STATIONS};
use crate::sdk;

const RVA_RESOLVE_TEXT: usize = 0x00C3_F5D0;
/// `push r14; push rsi; push rdi; push rbx; sub rsp, 0x28` (then `lea r14, [rip + ..]`).
const ENTRY_RESOLVE_TEXT: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];

static ORIG_RESOLVE_TEXT: AtomicUsize = AtomicUsize::new(0);
static LOGGED: AtomicU32 = AtomicU32::new(0);
/// A text every build has loaded with the radio menu ("Off"), used only for a valid handle key.
const KEY_DONOR_HASH: u32 = 0x9D0E_24FD;
/// One text entry per custom station label: `vtable` first, then the station name.
#[repr(C)]
struct Entry {
    vtable: AtomicUsize,
    text: AtomicUsize,
}
unsafe impl Sync for Entry {}

static VTABLE_FNS: OnceLock<[usize; 8]> = OnceLock::new();
static ENTRIES: [Entry; ENTRY_COUNT] = [const {
    Entry {
        vtable: AtomicUsize::new(0),
        text: AtomicUsize::new(0),
    }
}; ENTRY_COUNT];
/// Owned station name strings (kept alive: the game keeps the pointers it read).
static NAMES: Mutex<std::collections::BTreeSet<CString>> =
    Mutex::new(std::collections::BTreeSet::new());

unsafe extern "win64" fn v_noop(_this: usize) -> usize {
    0
}

unsafe extern "win64" fn v_get(this: usize, _flags: u32, buf: usize) -> bool {
    let text = unsafe { (*(this as *const Entry)).text.load(Ordering::Acquire) };
    if text == 0 || buf < 0x10000 {
        return false;
    }
    unsafe { ((buf + 0x18) as *mut usize).write(text) };
    true
}

fn vtable() -> usize {
    let tbl = VTABLE_FNS.get_or_init(|| {
        let mut fns = [v_noop as *const () as usize; 8];
        fns[1] = v_get as *const () as usize;
        fns
    });
    (tbl as *const [usize; 8]) as usize
}

/// Sets the name served for custom station `idx` (its label hash is `CUSTOM_LABEL_HASH_BASE + idx`).
pub fn set_name(idx: usize, name: &str) {
    if idx >= ENTRY_COUNT {
        return;
    }
    let Ok(c) = CString::new(name.replace('\0', "")) else {
        return;
    };
    let mut pool = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let ptr = if let Some(old) = pool.get(&c) {
        old.as_ptr() as usize
    } else {
        let ptr = c.as_ptr() as usize;
        pool.insert(c);
        ptr
    };
    ENTRIES[idx].text.store(ptr, Ordering::Release);
}

unsafe extern "win64" fn hook_resolve_text(key: usize, hash: u32, r: usize) -> usize {
    let idx = hash.wrapping_sub(CUSTOM_LABEL_HASH_BASE) as usize;
    if idx < ENTRY_COUNT && ENTRIES[idx].text.load(Ordering::Acquire) != 0 {
        ENTRIES[idx].vtable.store(vtable(), Ordering::Release);
        let e = &ENTRIES[idx] as *const Entry;
        // The handle's key (`r`: text slot, text store) stays invalid (slot 0) for a text the stores lack, and the
        // name row shows nothing then (stock names keep a valid key). Let the game resolve a text it has
        // ("Off" in the radio menu) only to fill in a valid key; the text served stays ours.
        {
            type Orig = unsafe extern "win64" fn(usize, u32, usize) -> usize;
            let orig: Orig =
                unsafe { std::mem::transmute(ORIG_RESOLVE_TEXT.load(Ordering::Acquire)) };
            let _ = unsafe { orig(key, KEY_DONOR_HASH, r) };
        }
        if LOGGED.fetch_add(1, Ordering::Relaxed) < 3 {
            tracing::info!("Airwave text: station name {hash:#x} served to the radio menu");
        }
        return e as usize;
    }
    type Orig = unsafe extern "win64" fn(usize, u32, usize) -> usize;
    let orig: Orig = unsafe { std::mem::transmute(ORIG_RESOLVE_TEXT.load(Ordering::Acquire)) };
    unsafe { orig(key, hash, r) }
}

pub fn install(base: usize) -> bool {
    let at = base + RVA_RESOLVE_TEXT;
    let ok = unsafe {
        std::slice::from_raw_parts(at as *const u8, ENTRY_RESOLVE_TEXT.len()) == ENTRY_RESOLVE_TEXT
    } && unsafe {
        sdk::detour(
            at,
            ENTRY_RESOLVE_TEXT,
            &[],
            hook_resolve_text as *const () as usize,
            &ORIG_RESOLVE_TEXT,
        )
    }
    .is_ok();
    tracing::info!("Airwave text: cached text handle hook placed = {ok}");
    ok
}

// The wheel caches labels by key. Rotate keys on every title, artist or mode change.
const ENTRY_COUNT: usize = MAX_NATIVE_STATIONS + 128;
static SONG: AtomicU32 = AtomicU32::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static TITLE: AtomicUsize = AtomicUsize::new(0);
static ARTIST: AtomicUsize = AtomicUsize::new(0);
pub fn publish(title: &str, artist: &str) {
    let slot = (SONG.load(Ordering::Acquire) + 2) % 128;
    set_name(MAX_NATIVE_STATIONS + slot as usize, title);
    set_name(MAX_NATIVE_STATIONS + slot as usize + 1, artist);
    SONG.store(slot, Ordering::Release);
}
fn song_key(handle: usize, orig: &AtomicUsize, field: u32) -> u32 {
    let base = BASE.load(Ordering::Acquire);
    if crate::receiver::tuned(base) != 0 {
        static LOG_KEY: AtomicU32 = AtomicU32::new(0);
        if LOG_KEY.fetch_add(1, Ordering::Relaxed) < 4 {
            tracing::info!("Song key requested {field}");
        }
        return CUSTOM_LABEL_HASH_BASE
            + MAX_NATIVE_STATIONS as u32
            + SONG.load(Ordering::Acquire)
            + field;
    }
    let f: unsafe extern "system" fn(usize) -> u32 =
        unsafe { std::mem::transmute(orig.load(Ordering::Acquire)) };
    unsafe { f(handle) }
}
unsafe extern "system" fn title(handle: usize) -> u32 {
    song_key(handle, &TITLE, 0)
}
unsafe extern "system" fn artist(handle: usize) -> u32 {
    song_key(handle, &ARTIST, 1)
}

pub fn install_tracks(base: usize) -> bool {
    BASE.store(base, Ordering::Release);
    if unsafe {
        sdk::detour(
            base + 0x37580d0,
            &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
            &[],
            lookup as *const () as usize,
            &LOOKUP,
        )
    }
    .is_err()
    {
        return false;
    }
    let entry = &[0x56, 0x48, 0x83, 0xec, 0x50];
    unsafe {
        sdk::detour(
            base + 0x4c0bbd0,
            entry,
            &[],
            title as *const () as usize,
            &TITLE,
        )
        .is_ok()
            && sdk::detour(
                base + 0x4c0bd00,
                entry,
                &[],
                artist as *const () as usize,
                &ARTIST,
            )
            .is_ok()
    }
}

// Direct text-store lookup used by song and artist labels on the radio tray.
static LOOKUP: AtomicUsize = AtomicUsize::new(0);
unsafe extern "system" fn lookup(ctx: usize, key: u32, flag: usize, out: usize) -> usize {
    let index = key.wrapping_sub(CUSTOM_LABEL_HASH_BASE) as usize;
    if let Some(entry) = ENTRIES.get(index)
        && entry.text.load(Ordering::Acquire) != 0
    {
        entry.vtable.store(vtable(), Ordering::Release);
        static HITS: AtomicU32 = AtomicU32::new(0);
        if HITS.fetch_add(1, Ordering::Relaxed) < 5 {
            tracing::info!("Radio text lookup {index}");
        }
        return entry as *const Entry as usize;
    }
    let next: unsafe extern "system" fn(usize, u32, usize, usize) -> usize =
        unsafe { std::mem::transmute(LOOKUP.load(Ordering::Acquire)) };
    unsafe { next(ctx, key, flag, out) }
}
