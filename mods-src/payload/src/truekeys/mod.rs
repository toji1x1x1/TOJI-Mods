//! Three small pieces of TrueKeys 0.6.3 (github.com/FiveNine/truekeys, GPL-3.0-only): the weapon by
//! the wheel, the radio by the wheel, and the mouse in the game's menus. The keyboard, the camera
//! and the pads stay Tequila's; so the whole of TrueKeys must not be there as well.

mod keys;
mod menu;
mod peek;
pub mod radio;
pub mod weapons;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static THERE: AtomicBool = AtomicBool::new(false);

/// Before the title runs.
pub fn install(base: usize) {
    if real_one_is_there() {
        tracing::info!("truekeys: the real TrueKeys is in the game's folder; our pieces of it stay off");
        return;
    }
    THERE.store(true, Ordering::Release);
    match weapons::install(base) {
        Ok(()) => tracing::info!("truekeys: the wheel can change the weapon"),
        Err(e) => tracing::warn!("truekeys: no weapon by the wheel: {e}"),
    }
    match menu::install(base) {
        Ok(()) => tracing::info!("truekeys: the mouse can select in the game's menus"),
        Err(e) => tracing::warn!("truekeys: no mouse in the game's menus: {e}"),
    }
}

/// Both would change the same places of the game.
fn real_one_is_there() -> bool {
    let name: Vec<u16> = "truekeys.dll\0".encode_utf16().collect();
    // SAFETY: a name that ends in zero.
    let loaded = !unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) }.is_null();
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("mods").join("truekeys.dll"))).is_some_and(|p| p.is_file());
    loaded || beside
}

pub fn there() -> bool {
    THERE.load(Ordering::Acquire)
}

/// Turns one call of the title's to `ours`, if it is the call it should be.
fn redirect(base: usize, at: u32, target: u32, ours: usize) -> Result<(), String> {
    bbc_mods::host::call_site(base + at as usize, &call_bytes(at, target), ours)
}

fn call_bytes(at: u32, target: u32) -> [u8; 5] {
    let [a, b, c, d] = (target as i32 - (at as i32 + 5)).to_le_bytes();
    [0xE8, a, b, c, d]
}

fn now_ms() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    // (Never 0, which means "not yet".)
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1000
}

/// A line for the log, not more than a dozen of them in all.
fn say(what: &str) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    if TOLD.fetch_add(1, Ordering::Relaxed) < 12 {
        tracing::info!("truekeys: {what}");
    }
}

/// Whether the component of the game's HUD is shown (from TrueKeys' `menu.rs`).
fn hud_visible(base: usize, hash: u32) -> bool {
    use peek::{ptr, r8, r16, r32, r64};
    const MANAGER: usize = 0x0999_ABD8;
    const STANDARD_STATE: usize = 0x04DF_8430;
    let manager = r64(base + MANAGER);
    if !ptr(manager) {
        return false;
    }
    let (entries, count) = (r64(manager + 0x20), usize::from(r16(manager + 0x28)));
    if !ptr(entries) || !(1..=4096).contains(&count) {
        return false;
    }
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        let entry = entries + middle * 16;
        match r32(entry).cmp(&hash) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                let part = r64(entry + 8);
                return ptr(part)
                    && r64(r64(part) + 0x28) == base + STANDARD_STATE
                    && r8(part + 0x3A) == 2
                    && r16(part + 0x38) == 0
                    && r32(part + 0x34) & 3 != 1;
            }
        }
    }
    false
}

/// The weapon wheel, or a car's radio menu, is open.
pub fn quick_select_open(base: usize) -> bool {
    hud_visible(base, 0x2C79_0E9C)
}

/// The camera looks through a scope or binoculars: its angle is far narrower than on foot (~50).
pub fn zoomed(base: usize) -> bool {
    const CAMERA: usize = 0x099F_ECE8;
    const ANGLE: usize = 0x1D0;
    let camera = peek::r64(base + CAMERA);
    peek::ptr(camera) && (1.0..30.0).contains(&f32::from_bits(peek::r32(camera + ANGLE)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_calls_are_those_of_the_program() {
        // As they are in the title's file.
        assert_eq!(super::call_bytes(0x00CA_B155, 0x00CA_B350), [0xE8, 0xF6, 0x01, 0x00, 0x00]);
        assert_eq!(super::call_bytes(0x022B_32D9, 0x00CA_B350), [0xE8, 0x72, 0x80, 0x9F, 0xFE]);
    }
}