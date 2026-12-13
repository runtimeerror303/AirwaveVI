// Adapted for Airwave VI, 2026-12-13, from fxceless/bbc-mods (GPL-3.0-or-later). See NOTICE.md.
//! Native Scaleform station icons. Each station has its own texture record.
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::sdk;

pub const ICON_SIZE: u32 = 128;

// Verified RVAs (build 1.0.2.1).
const RVA_FIND_TILED_TEX: usize = 0x04F6_6960;
/// 5 bytes, 0 RIP-rel: `push rsi; sub rsp, 0x20` (stops strictly BEFORE `+0x05: mov rax, gs:[0x58]`,
/// which LARP rewrites during TLS patching before plugins initialize!).
const ENTRY_FIND_TILED_TEX: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20];

const RVA_LOAD_TILED_IMAGE: usize = 0x0403_7A10;
/// 15 bytes, 0 RIP-rel: `push r14; push rsi; push rdi; push rbx; sub rsp, 0x58; mov rdi, rcx; mov rcx, r8`
const ENTRY_LOAD_TILED_IMAGE: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x48, 0x89, 0xCF, 0x4C, 0x89, 0xC1,
];

const RVA_RAW_IMAGE_CREATE: usize = 0x0455_94F0;
/// 16 bytes: `push r15; push r14; push r13; push r12; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x48`
const ENTRY_RAW_IMAGE_CREATE: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x48,
];

/// Scaleform 4.x `Image_R8G8B8A8` format enum (`0x141555c21`: 4 bytes/pixel RGBA8).
const SF_IMAGE_R8G8B8A8: u32 = 1;

static BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_FIND_TILED_TEX: AtomicUsize = AtomicUsize::new(0);
static ORIG_LOAD_TILED_IMAGE: AtomicUsize = AtomicUsize::new(0);
static HAVE_RAW_IMAGE_CREATE: AtomicBool = AtomicBool::new(false);
static TEMPLATE_ICON_ID: AtomicU64 = AtomicU64::new(0);
static LOGGED_ICONS: AtomicUsize = AtomicUsize::new(0);

const FIRST_ICON: u64 = 0xA17E_0001_0000_0001;
pub fn icon_id(i: usize) -> u64 {
    FIRST_ICON + i as u64
}
fn index(id: u64) -> Option<usize> {
    let i = id.wrapping_sub(FIRST_ICON) as usize;
    (i < crate::stations().len()).then_some(i)
}

/// Records a real visible stock station's `TiledTextureId` so `FindTiledTexture` streaming/sizing
/// checks succeed cleanly for our custom icon IDs.
pub fn set_template_icon_id(stock_icon_id: u64) {
    if stock_icon_id != 0 {
        TEMPLATE_ICON_ID.store(stock_icon_id, Ordering::Release);
    }
}

pub fn icons_ready() -> bool {
    HAVE_RAW_IMAGE_CREATE.load(Ordering::Acquire) && TEMPLATE_ICON_ID.load(Ordering::Acquire) != 0
}

unsafe extern "win64" fn hook_find_tiled_tex(tiled_id: u64) -> usize {
    type Orig = unsafe extern "win64" fn(u64) -> usize;
    let orig: Orig = unsafe { std::mem::transmute(ORIG_FIND_TILED_TEX.load(Ordering::Acquire)) };
    let Some(k) = index(tiled_id) else {
        return unsafe { orig(tiled_id) };
    };
    // Our ids have records of their own in our own store (`tile_store.rs`); the template only gives the
    // record layout (format, page). Never hand out the template's record itself.
    let tpl = TEMPLATE_ICON_ID.load(Ordering::Acquire);
    if tpl == 0 {
        return 0;
    }
    let template = unsafe { orig(tpl) };
    let ids = std::array::from_fn::<_, 32, _>(icon_id);
    crate::tile_store::record_for(&ids[..crate::stations().len()], k, template)
}

unsafe fn create_scaleform_raw_image(tex_mgr: usize, rgba: &[u8]) -> usize {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !HAVE_RAW_IMAGE_CREATE.load(Ordering::Acquire) {
        return 0;
    }
    type RawImageCreate = unsafe extern "win64" fn(
        format: u32,
        mip_levels: u32,
        size: *const [u32; 2],
        use_flags: u32,
        pheap: usize,
        pupdate_sync: usize,
    ) -> usize;

    let create: RawImageCreate = unsafe { std::mem::transmute(base + RVA_RAW_IMAGE_CREATE) };
    let size = [ICON_SIZE, ICON_SIZE];
    // `use_flags = 0` (standard static UI bitmap), `pheap = 0` (Scaleform GlobalHeap).
    let raw_img = unsafe { create(SF_IMAGE_R8G8B8A8, 1, &size, 0, 0, tex_mgr) };
    if raw_img < 0x10000 {
        return 0;
    }

    // Verified layout from `0x144559669..0x144559684`:
    //   `pPlanes = *(usize*)(raw_img + 0x38)`
    //   `pPlanes[0]`: +0x00 u32 width, +0x04 u32 height, +0x08 usize pitch, +0x10 usize data_size, +0x18 *mut u8 pData
    let Some(planes) = sdk::read::<usize>(raw_img + 0x38).filter(|&p| p > 0x10000) else {
        return 0;
    };
    let w = sdk::read::<u32>(planes).unwrap_or(0);
    let h = sdk::read::<u32>(planes + 4).unwrap_or(0);
    let pitch = sdk::read::<usize>(planes + 8).unwrap_or(0);
    let data_size = sdk::read::<usize>(planes + 0x10).unwrap_or(0);
    let dst_ptr = sdk::read::<usize>(planes + 0x18).unwrap_or(0);

    let row_bytes = (ICON_SIZE as usize) * 4;
    if w != ICON_SIZE
        || h != ICON_SIZE
        || pitch < row_bytes
        || data_size < pitch * (ICON_SIZE as usize)
        || dst_ptr < 0x10000
    {
        tracing::warn!(
            "Airwave icons: unexpected RawImage plane (w={w}, h={h}, pitch={pitch}, sz={data_size}, ptr={dst_ptr:#x})"
        );
        return 0;
    }

    // Copy RGBA8 scanlines into Scaleform's allocated pixel buffer.
    for y in 0..(ICON_SIZE as usize) {
        let src = unsafe { rgba.as_ptr().add(y * row_bytes) };
        let dst = (dst_ptr + y * pitch) as *mut u8;
        unsafe { std::ptr::copy_nonoverlapping(src, dst, row_bytes) };
    }
    raw_img
}

unsafe extern "win64" fn hook_load_tiled_image(
    image_creator: usize,
    info: usize,
    tiled_id: u64,
    rect: *const [f32; 4],
) -> usize {
    if let Some(index) = index(tiled_id)
        && image_creator > 0x10000
    {
        let tex_mgr = sdk::read::<usize>(image_creator + 0x18).unwrap_or(0);
        if tex_mgr > 0x10000 {
            let station = &crate::stations()[index];
            let pixels = &station.icon;
            let tag = &station.name;
            let img = unsafe { create_scaleform_raw_image(tex_mgr, pixels) };
            if img != 0 {
                if LOGGED_ICONS.fetch_add(1, Ordering::Relaxed) < 3 {
                    tracing::info!(
                        "Airwave icons: served native 128x128 {tag} Scaleform RawImage ({img:#x})"
                    );
                }
                return img;
            }
        }
        // RawImage creation failed: fall through to the game's own lookup (no icon), never a stock tile.
    }

    type Orig = unsafe extern "win64" fn(usize, usize, u64, *const [f32; 4]) -> usize;
    let orig: Orig = unsafe { std::mem::transmute(ORIG_LOAD_TILED_IMAGE.load(Ordering::Acquire)) };
    unsafe { orig(image_creator, info, tiled_id, rect) }
}

pub fn install(base: usize) -> bool {
    BASE.store(base, Ordering::Release);

    let check = |rva: usize, expected: &[u8]| -> bool {
        unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
    };

    let raw_ok = check(RVA_RAW_IMAGE_CREATE, ENTRY_RAW_IMAGE_CREATE);
    HAVE_RAW_IMAGE_CREATE.store(raw_ok, Ordering::Release);
    if !raw_ok {
        tracing::warn!("Airwave icons: RawImage::Create bytes differ; custom wheel icons disabled");
        return false;
    }

    let ok_find = check(RVA_FIND_TILED_TEX, ENTRY_FIND_TILED_TEX)
        && unsafe {
            sdk::detour(
                base + RVA_FIND_TILED_TEX,
                ENTRY_FIND_TILED_TEX,
                &[],
                hook_find_tiled_tex as *const () as usize,
                &ORIG_FIND_TILED_TEX,
            )
        }
        .is_ok();

    let ok_load = check(RVA_LOAD_TILED_IMAGE, ENTRY_LOAD_TILED_IMAGE)
        && unsafe {
            sdk::detour(
                base + RVA_LOAD_TILED_IMAGE,
                ENTRY_LOAD_TILED_IMAGE,
                &[],
                hook_load_tiled_image as *const () as usize,
                &ORIG_LOAD_TILED_IMAGE,
            )
        }
        .is_ok();

    if !ok_find || !ok_load {
        HAVE_RAW_IMAGE_CREATE.store(false, Ordering::Release);
        tracing::warn!(
            "Airwave icons: hooks incomplete (find={ok_find}, load={ok_load}); custom icons disabled"
        );
        return false;
    }

    if !crate::tile_store::install(base) {
        HAVE_RAW_IMAGE_CREATE.store(false, Ordering::Release);
        tracing::warn!("Airwave icons: tile store hook missing; custom icons disabled");
        return false;
    }
    tracing::info!("Airwave icons: 2/2 native Scaleform icon hooks placed");
    true
}
