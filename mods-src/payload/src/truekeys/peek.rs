//! Reads of the game's memory that cannot fault: a place that is not there gives 0. From TrueKeys
//! 0.6.3 (`crates/controls/src/peek.rs`, GPL-3.0-only).

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

fn raw(at: usize, out: &mut [u8]) -> bool {
    let mut n = 0;
    // SAFETY: our own process; Windows checks the place before it copies.
    unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), out.len(), &mut n) != 0 && n == out.len() }
}

pub fn copy(at: usize, len: usize) -> Option<Vec<u8>> {
    if len == 0 || len > (64 << 20) {
        return None;
    }
    let mut b = vec![0u8; len];
    raw(at, &mut b).then_some(b)
}

fn read<const N: usize>(at: usize) -> [u8; N] {
    let mut b = [0u8; N];
    if raw(at, &mut b) { b } else { [0; N] }
}

pub fn r64(at: usize) -> usize {
    u64::from_le_bytes(read(at)) as usize
}
pub fn r32(at: usize) -> u32 {
    u32::from_le_bytes(read(at))
}
pub fn r16(at: usize) -> u16 {
    u16::from_le_bytes(read(at))
}
pub fn r8(at: usize) -> u8 {
    read::<1>(at)[0]
}

/// A plausible pointer (4-byte aligned).
pub fn ptr(at: usize) -> bool {
    at >= 0x1_0000 && (at as u64 >> 47) == 0 && at % 4 == 0
}

/// An object the game's own functions may be called on: readable, its table inside the title.
pub fn obj(base: usize, at: usize) -> bool {
    ptr(at) && (base..base + 0x0C00_0000).contains(&r64(at))
}