//! Small corrections of the game itself: the tab "Fixes". Each is a switch and stands alone, so
//! another one only needs its own `switches::register` here.

use std::ffi::{CStr, c_char, c_int};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use bbc_mods::natives;
use bbc_mods::switches::{self, Switch};

use crate::truekeys::{self, radio::Radio, weapons::Slots};

pub const GROUP: &str = "Fixes";

/// Of a switch that only counts from the next start of the game: whether it is in effect now.
pub fn in_effect(key: &str) -> Option<bool> {
    (key == "fixes.dlss_hair").then(|| HAIR_NOW.load(Ordering::Relaxed))
}

static HAIR_NOW: AtomicBool = AtomicBool::new(false);

static BASE: AtomicUsize = AtomicUsize::new(0);
static CLICKS: AtomicBool = AtomicBool::new(true);
static RADIO: AtomicBool = AtomicBool::new(false);
static WEAPON: AtomicBool = AtomicBool::new(false);
static MAKEUP: AtomicBool = AtomicBool::new(true);
static HAIR: AtomicBool = AtomicBool::new(false);

pub fn install(base: usize) {
    BASE.store(base, Ordering::Release);
    switches::register(Switch {
        group: GROUP,
        key: "fixes.menu_clicks",
        label: "Click the Options of the Pause Menu with the Mouse (TrueKeys)",
        help: "In the game's own menu (Esc), point at an option and click it. The right button goes back.",
        get: || CLICKS.load(Ordering::Relaxed),
        set: |on| CLICKS.store(on, Ordering::Relaxed),
    });
    switches::register(Switch {
        group: GROUP,
        key: "fixes.radio_wheel",
        label: "Radio by the Mouse Wheel (TrueKeys)",
        help: "In a car the wheel changes the station. Tequila already has this. Turn it on only if that does not work for you.",
        get: || RADIO.load(Ordering::Relaxed),
        set: |on| RADIO.store(on, Ordering::Relaxed),
    });
    switches::register(Switch {
        group: GROUP,
        key: "fixes.weapon_wheel",
        label: "Weapon by the Mouse Wheel (TrueKeys)",
        help: "On foot the wheel changes the weapon. Tequila already has this. Turn it on only if that does not work for you.",
        get: || WEAPON.load(Ordering::Relaxed),
        set: |on| WEAPON.store(on, Ordering::Relaxed),
    });
    switches::register(Switch {
        group: GROUP,
        key: "fixes.dlss_hair",
        label: "Steadier Hair with DLSS (Experimental)",
        help: "For hair that flickers or breaks up with DLSS. Needs a restart of the game, and may leave trails behind sparks and smoke. FSR has no such setting: there, a higher quality mode helps most.",
        get: || HAIR.load(Ordering::Relaxed),
        set: |on| {
            HAIR.store(on, Ordering::Relaxed);
            hair(on);
        },
    });
    // (Tequila asks for it a little later, as DLSS starts, and never again.)
    HAIR_NOW.store(std::env::var(MASK).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false")), Ordering::Relaxed);
}

// ------------------------------------------------------------------ the makeup

unsafe extern "C" {
    fn toji_makeup(game: u64, on: c_int, log: extern "C" fn(*const c_char)) -> c_int;
}

extern "C" fn makeup_says(text: *const c_char) {
    if !text.is_null() {
        // SAFETY: a text of its own, for the time of this call.
        tracing::info!("makeup: {}", unsafe { CStr::from_ptr(text) }.to_string_lossy());
    }
}

/// The switch, in the tab "Extras". (Its key is from when it was among the fixes: the saved choice stays.)
pub fn register_makeup(base: usize) {
    BASE.store(base, Ordering::Release);
    switches::register(Switch {
        group: crate::extras::GROUP,
        key: "fixes.makeup",
        label: "Lucia's Makeup Stays",
        help: "Her makeup no longer wears off with water, sweat or time, nor comes off in the shower or in bed. Persistent Makeup by Vausito.",
        get: || MAKEUP.load(Ordering::Relaxed),
        set: |on| {
            MAKEUP.store(on, Ordering::Relaxed);
            makeup(on);
        },
    });
    // (A setting that was never saved is not set by `register`.)
    makeup(MAKEUP.load(Ordering::Relaxed));
}

/// OStimGTA has a scene, or puts the clothes back on after it.
static MAKEUP_RESTS: AtomicBool = AtomicBool::new(false);

/// 0: off. 1: on. 2: at rest: the correction itself never changes her. The game may not wear the
/// makeup down even then: it tries every few seconds, and would load her anew for it.
fn makeup_mode(on: bool, rests: bool) -> c_int {
    match (on, rests) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }
}

fn makeup(on: bool) {
    let base = BASE.load(Ordering::Acquire);
    if base != 0 {
        let mode = makeup_mode(on, MAKEUP_RESTS.load(Ordering::Relaxed));
        // SAFETY: it checks the code it finds there before it changes anything.
        unsafe { toji_makeup(base as u64, mode, makeup_says) };
    }
}

fn rest_makeup(rests: bool) {
    if MAKEUP_RESTS.swap(rests, Ordering::Relaxed) != rests && MAKEUP.load(Ordering::Relaxed) {
        tracing::info!("makeup: {}", if rests { "at rest while OStimGTA plays" } else { "at work again" });
        makeup(true);
    }
}

// ------------------------------------------------------------------ the hair

const MASK: &str = "LARP_DLSS_BIAS_MASK";

/// Tequila asks for this once, when DLSS starts.
fn hair(on: bool) {
    static OURS: AtomicBool = AtomicBool::new(false);
    // SAFETY: on Windows the environment may be changed at any time.
    unsafe {
        if on && std::env::var_os(MASK).is_none() {
            std::env::set_var(MASK, "off");
            OURS.store(true, Ordering::Relaxed);
        } else if !on && OURS.swap(false, Ordering::Relaxed) {
            std::env::remove_var(MASK);
        }
    }
}

// ------------------------------------------------------------------ the mouse in the game's menus

/// Whether the game shows its own menu or its map now, and the mouse is to work there.
pub fn menus_need_the_mouse() -> bool {
    const FRONTEND: usize = 0x0984_8C01;
    const PAUSED: [usize; 3] = [0x0ABB_E2E0, 0x0ABB_E2E1, 0x0744_6278];
    let base = BASE.load(Ordering::Acquire);
    // (The places belong to one version of the title: that in which the script functions are where they should be.)
    if base == 0 || !CLICKS.load(Ordering::Relaxed) || !natives::known(natives::PLAYER_PED_ID) {
        return false;
    }
    // SAFETY: bytes among the title's own data, which stays mapped.
    [FRONTEND, PAUSED[0], PAUSED[1], PAUSED[2]].iter().any(|at| unsafe { ((base + at) as *const u8).read_volatile() } != 0)
}

// ------------------------------------------------------------------ the wheel

struct Wheel {
    weapons: Slots,
    radio: Radio,
}

static WHEEL: Mutex<Wheel> = Mutex::new(Wheel { weapons: Slots::new(), radio: Radio::new() });

/// On each script frame.
pub fn on_frame() {
    rest_makeup(bbc_mods::ostim::dresses());
    bbc_mods::shopping::tell(vi_body::wardrobe_open());
    // (Taken in any case: what was turned in the wardrobe must not change the weapon after it.)
    let turned = toji_ui::take_wheel();
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !truekeys::there() {
        return;
    }
    let busy = toji_ui::blocking() || intimacy::scene_running() || bbc_mods::ostim::busy() || bbc_mods::shopping::open();
    let mut wheel = WHEEL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: this is the script thread.
    unsafe {
        let player = if busy { None } else { natives::player() };
        let driving = player.is_some_and(|p| natives::in_vehicle(p));
        if driving && RADIO.load(Ordering::Relaxed) {
            truekeys::radio::on_frame(&mut wheel.radio, turned);
            return;
        }
        // (Left the car, or switched off: the radio menu closes by itself.)
        wheel.radio = Radio::new();
        // With the weapon wheel open, or through a scope, the wheel is the game's.
        if player.is_some()
            && !driving
            && turned != 0
            && WEAPON.load(Ordering::Relaxed)
            && !truekeys::quick_select_open(base)
            && !truekeys::zoomed(base)
        {
            truekeys::weapons::on_wheel(&mut wheel.weapons, base, turned);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_makeup_rests_only_while_it_is_on() {
        assert_eq!([(false, false), (false, true), (true, false), (true, true)].map(|(on, rests)| makeup_mode(on, rests)), [0, 0, 1, 2]);
    }

    #[test]
    fn the_hair_setting_leaves_a_choice_of_the_players_alone() {
        // SAFETY: only this test uses it.
        unsafe { std::env::set_var(MASK, "title") };
        hair(true);
        hair(false);
        assert_eq!(std::env::var(MASK).unwrap(), "title");
        unsafe { std::env::remove_var(MASK) };
        hair(true);
        assert_eq!(std::env::var(MASK).unwrap(), "off");
        hair(false);
        assert!(std::env::var_os(MASK).is_none());
    }
}