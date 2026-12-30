//! The keys the player gave the buttons that the game's hints stand for. Tequila keeps them in its
//! `bindings.ini` and tells the game where that is. It is only ever read here.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

use crate::keybinds;

const EVERY_MS: u64 = 1500;
const CAPS_LOCK: i32 = 0x14;

/// The first key of each button, or none where the player left it without one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Keys {
    y: Option<i32>,
    x: Option<i32>,
    b: Option<i32>,
    /// All that walk, in any direction. Empty: W, A, S, D.
    walk: Vec<i32>,
}

/// As they are until somebody changes them: F, Space, R.
const USUAL: Keys = Keys { y: Some(0x46), x: Some(0x20), b: Some(0x52), walk: Vec::new() };

struct Known {
    keys: Keys,
    file: Option<PathBuf>,
    written: Option<SystemTime>,
    look_again: u64,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { keys: USUAL, file: None, written: None, look_again: 0 });

/// The key for `button` (`Y`, `X`, `B`) as it is now.
pub fn of(button: char) -> Option<i32> {
    now(|keys| match button {
        'Y' => keys.y,
        'X' => keys.x,
        'B' => keys.b,
        _ => None,
    })
}

/// The keys that walk, as they are now.
pub fn walk() -> Vec<i32> {
    let keys = now(|keys| keys.walk.clone());
    if keys.is_empty() { vec![0x57, 0x41, 0x53, 0x44] } else { keys }
}

fn now<T>(ask: impl FnOnce(&Keys) -> T) -> T {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let now = crate::now_ms();
    if now >= known.look_again {
        known.look_again = now + EVERY_MS;
        look(&mut known);
    }
    ask(&known.keys)
}

/// Reads the file again if it was written since. While it cannot be read, the keys stay as they are.
fn look(known: &mut Known) {
    if known.file.is_none() {
        known.file = keybinds::find_bindings_ini_path();
    }
    let Some(file) = known.file.as_deref() else { return };
    let Ok(written) = std::fs::metadata(file).and_then(|m| m.modified()) else { return };
    if known.written == Some(written) {
        return;
    }
    let Ok(text) = std::fs::read(file) else { return };
    known.written = Some(written);
    known.keys = read(&String::from_utf8_lossy(&text));
    tracing::info!("intimacy: the keys of the game's hints are {:?}", known.keys);
}


/// By the rules of Tequila: the first key counts, a second line for a button adds to the first one, and
/// a button without a line has no key, unless the file gives none of them any.
fn read(text: &str) -> Keys {
    let mut keys = Keys { y: None, x: None, b: None, walk: Vec::new() };
    let mut any = false;
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let line = line.split('#').next().unwrap_or("");
        let Some((button, given)) = line.split_once('=') else { continue };
        let slot = match button.trim().to_ascii_uppercase().as_str() {
            "Y" => &mut keys.y,
            "X" => &mut keys.x,
            "B" => &mut keys.b,
            "MOVEUP" | "MOVEDOWN" | "MOVELEFT" | "MOVERIGHT" => {
                keys.walk.extend(given.split(',').filter_map(key).filter(|vk| (1..0xFF).contains(vk)));
                continue;
            }
            _ => continue,
        };
        any = true;
        if slot.is_none() {
            *slot = given.split(',').find_map(key);
        }
    }
    if any { keys } else { Keys { walk: keys.walk, ..USUAL } }
}

/// The names Tequila has for keys and ours has not, and the rest by ours.
fn key(name: &str) -> Option<i32> {
    let name = name.trim().to_ascii_uppercase();
    let digit = name.strip_prefix("NUMPAD").or_else(|| name.strip_prefix("NUM"));
    if let Some(digit) = digit.and_then(|d| d.parse::<i32>().ok()).filter(|d| (0..=9).contains(d)) {
        return Some(0x60 + digit);
    }
    let vk = match name.as_str() {
        "CAPSLOCK" | "CAPS" => CAPS_LOCK,
        "LEFTMOUSE" => 1,
        "RIGHTMOUSE" => 2,
        "RETURN" => 0x0D,
        "SPACEBAR" => 0x20,
        "LEFTSHIFT" | "LEFT_SHIFT" | "RIGHTSHIFT" | "RIGHT_SHIFT" => 0x10,
        "LEFTCTRL" | "LEFT_CTRL" | "LCONTROL" | "RIGHTCTRL" | "RIGHT_CTRL" | "RCONTROL" => 0x11,
        "LEFTALT" | "LEFT_ALT" | "LMENU" | "RIGHTALT" | "RIGHT_ALT" | "RMENU" => 0x12,
        "ARROW_LEFT" => 0x25,
        "ARROW_UP" => 0x26,
        "ARROW_RIGHT" => 0x27,
        "ARROW_DOWN" => 0x28,
        "EQUALS" => 0xBB,
        "DOT" => 0xBE,
        "GRAVE" => 0xC0,
        "LBRACKET" => 0xDB,
        "RBRACKET" => 0xDD,
        "APOSTROPHE" => 0xDE,
        other => keybinds::name_to_vk(other)?,
    };
    match vk {
        0 => None,
        0xA0 | 0xA1 => Some(0x10),
        0xA2 | 0xA3 => Some(0x11),
        0xA4 | 0xA5 => Some(0x12),
        vk => Some(vk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_own_keys_are_read() {
        let keys = read("\u{FEFF}# X = K\r\nSwitchShoulder = X\r\nb = CapsLock, R # stop\r\nX = Num5\r\nY = G, F\r\n");
        assert_eq!(keys, Keys { y: Some(0x47), x: Some(0x65), b: Some(CAPS_LOCK), walk: vec![] });
        assert_eq!(read("B = R, Backspace\nX = Space, X\nY = F\n"), USUAL);
        assert_eq!(read("B = LeftShift\nX = 0xA2\nY = Mouse4"), Keys { y: Some(5), x: Some(0x11), b: Some(0x10), walk: vec![] });
    }

    #[test]
    fn the_keys_that_walk_are_all_there_are() {
        assert_eq!(read("MoveUp = Z, Up\nMoveLeft = Q\nMoveDown = S\nMoveRight = none\n").walk, [0x5A, 0x26, 0x51, 0x53]);
        assert!(read("Y = G\n").walk.is_empty());
    }

    #[test]
    fn a_button_without_a_key_has_none() {
        assert_eq!(read("Y = none\nX = \nX = T\n"), Keys { y: None, x: Some(0x54), b: None, walk: vec![] });
        assert_eq!(read("Sensitivity = 0.1\n"), USUAL);
        assert_eq!(read(""), USUAL);
    }

    #[test]
    fn a_change_is_noticed_and_a_missing_file_changes_nothing() {
        let file = std::env::temp_dir().join(format!("toji-bindings-{}.ini", std::process::id()));
        std::fs::write(&file, "Y = G\nX = T\nB = P\n").unwrap();
        let mut known = Known { keys: USUAL, file: Some(file.clone()), written: None, look_again: 0 };
        look(&mut known);
        let first = Keys { y: Some(0x47), x: Some(0x54), b: Some(0x50), walk: vec![] };
        assert_eq!(known.keys, first);
        std::fs::remove_file(&file).unwrap();
        look(&mut known);
        assert_eq!(known.keys, first);
        std::fs::write(&file, "Y = H\nX = T\nB = P\n").unwrap();
        known.written = None;
        look(&mut known);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(known.keys.y, Some(0x48));
    }
}