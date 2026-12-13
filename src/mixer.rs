//! Vodka b99f876b wave player layout and routing adapted from c4k3ss
//! (inject.rs, MIT, see NOTICE-MIT.txt). The game owns positioning and gain.
use crate::{native_stations::station_ptr, sdk};
use crossbeam_queue::ArrayQueue;
use std::sync::{
    OnceLock,
    atomic::{AtomicU32, AtomicUsize, Ordering::*},
};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

const VTABLE: usize = 0x65f4e20;
const GENERATE: usize = 0x34eb0;
pub const FRAMES: usize = 256;
pub type Block = [[f32; 2]; FRAMES];
const SILENCE: Block = [[0.; 2]; FRAMES];
static IMAGE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static QUEUE: OnceLock<ArrayQueue<Block>> = OnceLock::new();
static TICK: AtomicU32 = AtomicU32::new(u32::MAX);
static BLOCKS: AtomicUsize = AtomicUsize::new(0);
static MISSED: AtomicUsize = AtomicUsize::new(0);

pub fn select(id: usize) {
    ACTIVE.store(0, Release);
    if let Some(q) = QUEUE.get() {
        while q.pop().is_some() {}
    }
    ACTIVE.store(id, Release);
}
pub fn fill(mut next: impl FnMut() -> Option<Block>) {
    if let Some(q) = QUEUE.get() {
        for _ in q.len()..q.capacity() {
            let Some(b) = next() else { break };
            let _ = q.push(b);
        }
    }
}
pub fn stats() -> (usize, usize) {
    (BLOCKS.load(Relaxed), MISSED.load(Relaxed))
}

fn channel(dst: &mut [f32], block: &Block, ch: usize, mono: bool, gain: f32) {
    for (sample, frame) in dst.iter_mut().zip(block) {
        *sample = gain
            * if mono {
                (frame[0] + frame[1]) * 0.5
            } else {
                frame[ch & 1]
            };
    }
}

unsafe fn replace(base: usize, wp: usize) {
    // This callback runs on the game's mixer workers. No file I/O, locks or allocation.
    unsafe {
        let word = |a: usize| (a as *const u16).read_unaligned();
        let ptr = |a: usize| (a as *const usize).read_unaligned();
        let sound = word(wp + 0x34);
        if sound == u16::MAX {
            return;
        }
        let mut id = 1;
        loop {
            let Some(st) = station_ptr(id) else { return };
            if ((st + 8) as *const u16).read_volatile() == sound {
                break;
            }
            id += 1;
        }
        let g = ptr(base + 0xa923120);
        let audio = ptr(base + 0xa924088);
        if g == 0 || audio == 0 {
            return;
        }
        let buffers = ptr(g + 0x28);
        if buffers == 0 {
            return;
        }
        let tick = ((audio + 0x1548) as *const u32).read_volatile();
        // Two wave players can overlap during the stock playlist's transitions.
        // Only one may consume and emit this mixer tick.
        let block = if ACTIVE.load(Acquire) == id && TICK.swap(tick, Relaxed) != tick {
            if let Some(block) = QUEUE.get().and_then(ArrayQueue::pop) {
                BLOCKS.fetch_add(1, Relaxed);
                block
            } else {
                MISSED.fetch_add(1, Relaxed);
                SILENCE
            }
        } else {
            SILENCE
        };
        let h = ((wp + 0xec) as *const f32).read_unaligned();
        let gain = if h.abs() <= 24.0 {
            10f32.powf(h / 20.)
        } else {
            1.
        };
        let count = (word(wp + 0x78) as usize).min(8);
        for ch in 0..count {
            let slot = word(wp + 8 + 2 * ch);
            if slot == u16::MAX {
                continue;
            }
            let buf = (buffers + slot as usize * 0x400) as *mut f32;
            channel(
                std::slice::from_raw_parts_mut(buf, FRAMES),
                &block,
                ch,
                count == 1,
                gain,
            );
        }
    }
}

unsafe extern "system" fn generate(wp: usize) -> usize {
    let base = IMAGE.load(Acquire);
    unsafe {
        let original: unsafe extern "system" fn(usize) -> usize =
            std::mem::transmute(base + GENERATE);
        let result = original(wp);
        if result & 0xff != 0 {
            replace(base, wp)
        }
        result
    }
}

pub fn install(base: usize) -> bool {
    let slot = base + VTABLE;
    if sdk::read::<usize>(slot) != Some(base + GENERATE) {
        return false;
    }
    let _ = QUEUE.set(ArrayQueue::new(24));
    IMAGE.store(base, Release);
    let mut old = 0;
    unsafe {
        if VirtualProtect(slot as *const _, 8, PAGE_READWRITE, &mut old) == 0 {
            return false;
        }
        let ok = (&*(slot as *const AtomicUsize))
            .compare_exchange(
                base + GENERATE,
                generate as *const () as usize,
                AcqRel,
                Acquire,
            )
            .is_ok();
        let mut tmp = 0;
        VirtualProtect(slot as *const _, 8, old, &mut tmp);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_and_mono_output() {
        let block = [[0.75, -0.25]; FRAMES];
        let mut out = [0.; FRAMES];
        for (ch, mono, expected) in [(0, false, 1.5), (1, false, -0.5), (0, true, 0.5)] {
            channel(&mut out, &block, ch, mono, 2.);
            assert_eq!(out, [expected; FRAMES]);
        }
    }
    #[test]
    fn retune_discards_previous_pcm() {
        assert!(QUEUE.set(ArrayQueue::new(4)).is_ok());
        select(1);
        fill(|| Some([[1.; 2]; FRAMES]));
        assert_eq!(QUEUE.get().unwrap().len(), 4);
        select(2);
        assert!(QUEUE.get().unwrap().is_empty());
    }
}
