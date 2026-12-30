//! What has nothing to do with the mods themselves but is good to have: the tab "Extras".

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use bbc_mods::switches::{self, Choice, Switch};

pub const GROUP: &str = "Extras";

/// The keys to choose from; the first one is none. (F10 is Tequila's.)
const KEYS: [(&str, i32); 25] = [
    ("Off", 0),
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75),
    ("F7", 0x76), ("F8", 0x77), ("F9", 0x78), ("F11", 0x7A), ("F12", 0x7B),
    ("Insert", 0x2D), ("Delete", 0x2E), ("Home", 0x24), ("End", 0x23), ("Page Up", 0x21), ("Page Down", 0x22),
    ("H", 0x48), ("J", 0x4A), ("K", 0x4B), ("L", 0x4C), ("N", 0x4E), ("O", 0x4F), ("P", 0x50),
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static KEY: AtomicUsize = AtomicUsize::new(0);

pub fn install(base: usize) {
    BASE.store(base, Ordering::Release);
    place(base);
    place_tips(base);
    switches::register_saved_choice(Choice {
        group: GROUP,
        key: "extras.hud_key",
        label: "Key to Hide the HUD",
        help: "Press this key in the game to hide the map, the money, the button hints and everything else on the screen. The messages of TOJI Mods still show. Press it again to bring it all back.",
        values: || KEYS.iter().map(|k| k.0.to_owned()).collect(),
        get: || KEY.load(Ordering::Relaxed),
        set: |i| KEY.store(i.min(KEYS.len() - 1), Ordering::Relaxed),
    });
    switches::register(Switch {
        group: GROUP,
        key: "extras.zoom_blur",
        label: "Blur When the Camera Is Close",
        help: "The background gets blurred when you bring the camera closer with the mouse wheel. Depth of field has to be on in Tequila (F10). Off: everything stays sharp.",
        get: || intimacy::ZOOM_BLUR.load(Ordering::Relaxed),
        set: |on| intimacy::ZOOM_BLUR.store(on, Ordering::Relaxed),
    });
    crate::fixes::register_makeup(base);
}

/// On each script frame.
pub fn on_frame() {
    static DOWN: AtomicBool = AtomicBool::new(false);
    let vk = KEYS[KEY.load(Ordering::Relaxed).min(KEYS.len() - 1)].1;
    let down = vk != 0 && toji_ui::game_in_front() && toji_ui::real_key(vk);
    let pressed = down && !DOWN.swap(down, Ordering::Relaxed);
    if !down {
        DOWN.store(false, Ordering::Relaxed);
    }
    let hidden = HIDE.load(Ordering::Relaxed);
    if WORKS.load(Ordering::Acquire) && wants_change(hidden, pressed, vk != 0) {
        HIDE.store(!hidden, Ordering::Relaxed);
        AGAIN.store(AGAIN_FRAMES, Ordering::Relaxed);
        // (A window of our own: it shows either way, as all the others of TOJI Mods.)
        let (title, text) = message(!hidden, KEYS[KEY.load(Ordering::Relaxed).min(KEYS.len() - 1)].0);
        toji_ui::show_toast(&title, &text, 3.0, false);
    }
    tips_again();
}

fn message(hidden: bool, key: &str) -> (String, String) {
    use bbc_mods::lang::tr;
    if !hidden {
        return (tr("HUD SHOWN").into_owned(), tr("Everything is back on the screen.").into_owned());
    }
    (tr("HUD HIDDEN").into_owned(), tr("Press {} to bring it back.").replace("{}", key))
}

/// Without a key nobody could bring it back.
fn wants_change(hidden: bool, pressed: bool, has_key: bool) -> bool {
    pressed || (hidden && !has_key)
}

// ------------------------------------------------------------------ how it is hidden

/// The game keeps a tree of the parts of its HUD, each with the state it should have (`WANTED`) and
/// the one that is on the screen. For each picture one function carries the first over to the
/// second, and tells whoever draws that part. It is called from here:
const CARRY_CALL: usize = 0x006A_EACB;
const CARRY_CALL_CODE: [u8; 5] = [0xE8, 0x10, 0x00, 0x00, 0x00];
const CARRY: usize = 0x006A_EAE0;
const CARRY_CODE: [u8; 12] = [0x48, 0x89, 0xCA, 0x48, 0x8B, 0x49, 0x20, 0x48, 0x85, 0xC9, 0x74, 0x08];
/// `fn(part, tree, state of what it belongs to)`: whatever belongs to something hidden is hidden too.
const CARRY_PART: usize = 0x04F4_E2C0;
const CARRY_PART_CODE: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];

/// In the tree: a place for each part; the first is what all the others belong to.
const PARTS: usize = 0x20;
const COUNT: usize = 125;
const WANTED: usize = 4;
const HIDDEN: u32 = 2;

static WORKS: AtomicBool = AtomicBool::new(false);
static HIDE: AtomicBool = AtomicBool::new(false);

unsafe fn code_is(at: usize, code: &[u8]) -> bool {
    // SAFETY: inside the title's code, which stays mapped.
    unsafe { std::slice::from_raw_parts(at as *const u8, code.len()) == code }
}

/// Before the title starts.
fn place(base: usize) {
    // SAFETY: as above.
    let known = unsafe { code_is(base + CARRY, &CARRY_CODE) && code_is(base + CARRY_PART, &CARRY_PART_CODE) };
    if !known {
        tracing::warn!("extras: the HUD cannot be hidden: this version of the game is not known");
        return;
    }
    match bbc_mods::host::call_site(base + CARRY_CALL, &CARRY_CALL_CODE, carry as *const () as usize) {
        Ok(()) => WORKS.store(true, Ordering::Release),
        Err(e) => tracing::warn!("extras: the HUD cannot be hidden: {e}"),
    }
}

extern "win64" fn carry(tree: usize) {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: the game's own functions, in the place of the call that was here; `tree` is theirs.
    unsafe {
        let first = if tree != 0 { ((tree + PARTS) as *const usize).read() } else { 0 };
        if first == 0 || !HIDE.load(Ordering::Relaxed) {
            let plain: extern "win64" fn(usize) = std::mem::transmute(base + CARRY);
            plain(tree);
            return;
        }
        let parts: [usize; COUNT] = std::array::from_fn(|i| ((tree + PARTS + i * 8) as *const usize).read());
        let wanted = parts.map(|p| if p == 0 { 0 } else { ((p + WANTED) as *const u32).read() });

        let hide: extern "win64" fn(usize, usize, u32) = std::mem::transmute(base + CARRY_PART);
        hide(first, tree, HIDDEN);
        // It wrote its state over what the game wants. Put back, all comes back as it should be.
        for (part, state) in parts.into_iter().zip(wanted) {
            if part != 0 {
                ((part + WANTED) as *mut u32).write(state);
            }
        }
    }
}

// ------------------------------------------------------------------ the button hints

/// The hints with a button ("Clock In [F]") are not in that tree. The game makes a list of them for
/// the screen and says for each whether it is to be seen. Here that answer becomes no: only the
/// picture is gone, the button still works.
///
/// `fn(list, seen, what it says, also tell the others)`
const TIP: usize = 0x00B1_E6D0;
const TIP_CODE: [u8; 9] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x4C, 0x89];
/// A single one, those that belong together, and the heading above them.
const TIP_CALLS: [(usize, [u8; 5]); 3] = [
    (0x006F_C1BF, [0xE8, 0x0C, 0x25, 0x42, 0x00]),
    (0x006F_B31E, [0xE8, 0xAD, 0x33, 0x42, 0x00]),
    (0x006F_BEE0, [0xE8, 0xEB, 0x27, 0x42, 0x00]),
];
/// The same for one that floats in the world: `fn(hint, what it says, seen)`.
const WORLD_TIP: usize = 0x00BB_6ED0;
const WORLD_TIP_CODE: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];
const WORLD_TIP_CALL: (usize, [u8; 5]) = (0x006F_C1A1, [0xE8, 0x2A, 0xAD, 0x4B, 0x00]);

/// The list is made only when something changed. This byte of the game's asks for it.
const TIPS: usize = 0x09E2_5800;
const TIPS_ACTIVE: usize = 0xE8;
const TIPS_CHANGED: usize = 0xF82;
/// (Asked for a few times: the game may be taking the byte back just then.)
const AGAIN_FRAMES: usize = 10;

static AGAIN: AtomicUsize = AtomicUsize::new(0);
static TIPS_WORK: AtomicBool = AtomicBool::new(false);

fn place_tips(base: usize) {
    // SAFETY: as in `place`.
    let known = unsafe {
        code_is(base + TIP, &TIP_CODE)
            && code_is(base + WORLD_TIP, &WORLD_TIP_CODE)
            && TIP_CALLS.iter().chain([&WORLD_TIP_CALL]).all(|(at, code)| code_is(base + at, code))
    };
    if !known {
        tracing::warn!("extras: the button hints cannot be hidden: this version of the game is not known");
        return;
    }
    let calls = TIP_CALLS.iter().map(|c| (c, tip as *const () as usize)).chain([(&WORLD_TIP_CALL, world_tip as *const () as usize)]);
    for ((at, code), hook) in calls {
        // (Each of them works without the others.)
        match bbc_mods::host::call_site(base + at, code, hook) {
            Ok(()) => TIPS_WORK.store(true, Ordering::Release),
            Err(e) => tracing::warn!("extras: some button hints cannot be hidden: {e}"),
        }
    }
}

/// On each script frame.
fn tips_again() {
    let left = AGAIN.load(Ordering::Relaxed);
    if left == 0 || !TIPS_WORK.load(Ordering::Acquire) {
        return;
    }
    AGAIN.store(left - 1, Ordering::Relaxed);
    // SAFETY: the game's own object, which lives as long as the game once it is active.
    unsafe {
        let tips = ((BASE.load(Ordering::Acquire) + TIPS) as *const usize).read_volatile();
        if tips > 0x1_0000 && ((tips + TIPS_ACTIVE) as *const u8).read_volatile() == 1 {
            ((tips + TIPS_CHANGED) as *mut u8).write_volatile(1);
        }
    }
}

extern "win64" fn tip(list: usize, seen: u8, says: usize, tell: u8) {
    let seen = u8::from(seen != 0 && !HIDE.load(Ordering::Relaxed));
    // SAFETY: the game's own function, in the place of the call that was here.
    unsafe {
        let plain: extern "win64" fn(usize, u8, usize, u8) = std::mem::transmute(BASE.load(Ordering::Acquire) + TIP);
        plain(list, seen, says, tell);
    }
}

extern "win64" fn world_tip(hint: usize, says: usize, seen: u32) {
    let seen = if HIDE.load(Ordering::Relaxed) { 0 } else { seen };
    // SAFETY: as above.
    unsafe {
        let plain: extern "win64" fn(usize, usize, u32) = std::mem::transmute(BASE.load(Ordering::Acquire) + WORLD_TIP);
        plain(hint, says, seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_hides_and_shows_and_no_key_never_leaves_it_hidden() {
        assert!(wants_change(false, true, true) && wants_change(true, true, true));
        assert!(!wants_change(false, false, true) && !wants_change(true, false, true));
        assert!(wants_change(true, false, false) && !wants_change(false, false, false));
    }

    #[test]
    fn the_calls_lead_to_the_functions_they_stand_for() {
        let leads_to = |(at, code): (usize, [u8; 5])| {
            at.wrapping_add(5).wrapping_add_signed(i32::from_le_bytes([code[1], code[2], code[3], code[4]]) as isize)
        };
        assert!(TIP_CALLS.iter().all(|&c| leads_to(c) == TIP));
        assert_eq!(leads_to(WORLD_TIP_CALL), WORLD_TIP);
        assert_eq!(leads_to((CARRY_CALL, CARRY_CALL_CODE)), CARRY);
    }

    #[test]
    fn the_message_names_the_key() {
        assert!(message(true, "F6").1.contains("F6"));
        assert_ne!(message(true, "F6").0, message(false, "F6").0);
    }

    #[test]
    fn every_key_is_there_once() {
        assert_eq!(KEYS[0], ("Off", 0));
        for (i, k) in KEYS.iter().enumerate() {
            assert!(KEYS[i + 1..].iter().all(|o| o.0 != k.0 && o.1 != k.1), "{k:?}");
        }
        // Tequila's own menu.
        assert!(KEYS.iter().all(|k| k.1 != 0x79));
    }
}