//! The arrow keys, held for a moment as if by hand: Tequila makes them into the pad's D-pad.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
};

pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;
/// The key, and its place on the keyboard.
const KEYS: [(u16, u16); 2] = [(0x25, 0x4B), (0x27, 0x4D)];

/// Until when each is held.
static UNTIL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static AT_WORK: AtomicBool = AtomicBool::new(false);

/// Holds the key for `ms` from now. A thread of its own lets it go, whatever becomes of the game's frames.
pub fn hold(key: usize, ms: u64) {
    UNTIL[key].store(super::now_ms() + ms, Ordering::Release);
    if !AT_WORK.swap(true, Ordering::AcqRel) && std::thread::Builder::new().name("toji-keys".into()).spawn(work).is_err() {
        AT_WORK.store(false, Ordering::Release);
    }
}

fn work() {
    let mut down = [false; 2];
    loop {
        // (Never into another program's window.)
        let front = toji_ui::game_in_front();
        for (i, is) in down.iter_mut().enumerate() {
            let wanted = front && super::now_ms() < UNTIL[i].load(Ordering::Acquire);
            if wanted != *is {
                send(i, wanted);
                *is = wanted;
            }
        }
        std::thread::sleep(Duration::from_millis(if down == [false; 2] { 15 } else { 5 }));
    }
}

fn send(key: usize, down: bool) {
    let (vk, scan) = KEYS[key];
    let flags = KEYEVENTF_EXTENDEDKEY | if down { 0 } else { KEYEVENTF_KEYUP };
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    // SAFETY: one input of the size given.
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}