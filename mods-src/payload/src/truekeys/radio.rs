//! The radio station by the wheel, as TrueKeys 0.6.3 does it (its `truekeys.ini`, `[vehicle]`
//! Comma and Period): the game only steps stations while the car's radio menu is open. So the menu
//! is held open for a moment (the D-pad's left), the station stepped, and the menu let go.

use super::keys;

/// `HUD_QUICK_SELECT_AUDIO_SELECTION_PREV` and `_NEXT`.
const PREVIOUS: u32 = 0xB8CF_12DE;
const NEXT: u32 = 0x4649_3F28;

/// The menu needs so long to open, and is kept open so long after the last step.
const OPENING: u64 = 350;
const PRESSED: u64 = 120;
const BETWEEN: u64 = 80;
const AFTER: u64 = 250;
/// How long the key stays down if no further frame comes.
const HELD: u64 = 200;

#[derive(Default)]
pub struct Radio {
    part: i32,
    left: i32,
    /// When the menu was opened; 0: it is not.
    opened: u64,
    /// The step under way, and until when.
    step: Option<(u32, u64)>,
    free_at: u64,
    close_at: u64,
}

/// What to do in this frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Do {
    pub hold: bool,
    pub press: Option<u32>,
}

impl Radio {
    pub const fn new() -> Self {
        Self { part: 0, left: 0, opened: 0, step: None, free_at: 0, close_at: 0 }
    }

    pub fn turn(&mut self, turned: i32, now: u64) -> Do {
        self.part += turned;
        self.left = (self.left + self.part / 120).clamp(-6, 6);
        self.part %= 120;
        if self.opened == 0 {
            if self.left == 0 {
                return Do::default();
            }
            (self.opened, self.free_at) = (now, now + OPENING);
            self.close_at = self.free_at + PRESSED + AFTER;
        }
        if self.step.is_some_and(|(_, until)| now >= until) {
            (self.step, self.free_at) = (None, now + BETWEEN);
        }
        if self.step.is_none() && self.left != 0 && now >= self.free_at {
            self.step = Some((if self.left > 0 { PREVIOUS } else { NEXT }, now + PRESSED));
            self.left -= self.left.signum();
            self.close_at = now + PRESSED + AFTER;
        }
        if self.step.is_none() && self.left == 0 && now >= self.close_at {
            *self = Self::new();
            return Do::default();
        }
        Do { hold: true, press: self.step.map(|(control, _)| control) }
    }
}

/// One script frame in a vehicle.
///
/// # Safety
/// On the script thread.
pub unsafe fn on_frame(radio: &mut Radio, turned: i32) {
    let now = super::now_ms();
    let what = radio.turn(turned, now);
    if what.hold {
        keys::hold(keys::LEFT, HELD);
    }
    if let Some(control) = what.press {
        if radio.close_at == now + PRESSED + AFTER {
            super::say(if control == NEXT { "the next radio station" } else { "the radio station before" });
        }
        // SAFETY: the caller's promise.
        unsafe { bbc_mods::natives::press(control) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_opens_first_and_closes_after_the_last_step() {
        let mut r = Radio::new();
        assert_eq!(r.turn(0, 1000), Do::default());
        assert_eq!(r.turn(-240, 1010), Do { hold: true, press: None });
        assert_eq!(r.turn(0, 1300), Do { hold: true, press: None }, "still opening");
        assert_eq!(r.turn(0, 1360), Do { hold: true, press: Some(NEXT) });
        assert_eq!(r.turn(0, 1480), Do { hold: true, press: None }, "between two steps");
        assert_eq!(r.turn(0, 1560), Do { hold: true, press: Some(NEXT) });
        assert_eq!(r.turn(0, 1680), Do { hold: true, press: None });
        // A notch the other way while it is still open needs no new opening.
        assert_eq!(r.turn(120, 1760), Do { hold: true, press: Some(PREVIOUS) });
        assert_eq!(r.turn(0, 1880), Do { hold: true, press: None });
        assert_eq!(r.turn(0, 2130), Do::default());
        assert_eq!(r.turn(0, 2140), Do::default());
    }
}