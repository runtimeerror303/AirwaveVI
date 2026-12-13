use minhook::MinHook;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::System::{
    Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess,
};

pub fn read<T: Copy + Default>(at: usize) -> Option<T> {
    if !(0x10000..=0x7fff_ffff_ffff).contains(&at) {
        return None;
    }
    let mut value = T::default();
    let mut bytes = 0;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as _,
            (&mut value as *mut T).cast(),
            size_of::<T>(),
            &mut bytes,
        )
    };
    (ok != 0 && bytes == size_of::<T>()).then_some(value)
}

// Stage all hooks before enabling them so the radio never sees a partial set.
pub unsafe fn detour(
    target: usize,
    expected: &[u8],
    _relocations: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), String> {
    if expected
        .iter()
        .enumerate()
        .any(|(i, b)| read::<u8>(target + i) != Some(*b))
    {
        return Err(format!("Unexpected game build or conflict at {target:x}"));
    }
    unsafe {
        let trampoline =
            MinHook::create_hook(target as _, hook as _).map_err(|e| format!("{e:?}"))?;
        original.store(trampoline as usize, Ordering::Release);
        MinHook::queue_enable_hook(target as _).map_err(|e| format!("{e:?}"))
    }
}
