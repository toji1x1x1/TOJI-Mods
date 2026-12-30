//! The quick start (F8) asks first, with a sign above whoever it would be with.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use bbc_mods::lang::tr;

use crate::math::Vec3;
use crate::rva;

const SKEL_HEAD: u32 = 0x34C5_3E77;
/// Further than this from the player, the question is taken back.
const TOO_FAR_M: f32 = 15.0;
/// Up to here a companion is who F8 means; less than the above, so that the question stays.
const REACH_M: f32 = 12.0;

pub(crate) fn in_reach(player: Vec3, other: Vec3) -> bool {
    player.dist(other) <= REACH_M
}

#[derive(Clone, Copy)]
struct Asked {
    ped: usize,
    handle: u32,
    keep_outfit: bool,
    light: bool,
    /// Frames since the window went away without an answer.
    silent: u8,
}

static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

const NONE: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;
static ANSWER: AtomicU8 = AtomicU8::new(NONE);

fn answered(button: usize) {
    ANSWER.store(if button == 0 { YES } else { NO }, Ordering::Release);
}

/// Asks. False if TOJI's own window cannot be shown.
/// `light`: OStimGTA begins, with a quiet pose.
pub fn ask(ped: usize, keep_outfit: bool, light: bool) -> bool {
    let Some(handle) = rva::entity_handle(ped).filter(|_| toji_ui::ready()) else { return false };
    let button = |title: &str, detail: &str| toji_ui::Button { title: tr(title).into_owned(), detail: tr(detail).into_owned() };
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    ANSWER.store(NONE, Ordering::Release);
    let (heading, text, detail) = if light {
        ("TOGETHER", "Do you want to start with the marked person?", "Begins with something light")
    } else {
        ("NSFW ACTS", "Do you really want to start NSFW acts with the marked person?", "The scene begins right here")
    };
    let shown = toji_ui::show_dialog(toji_ui::Dialog {
        heading: tr(heading).into_owned(),
        text: tr(text).into_owned(),
        buttons: vec![button("Yes, start", detail), button("No, go back", "Nothing happens")],
        answer: answered,
        hearts: false, free: false, wait_ms: 0,
    });
    if shown {
        *asked = Some(Asked { ped, handle, keep_outfit, light, silent: 0 });
    }
    shown
}

/// Where the sign goes: over the head, as a place of the picture.
pub(crate) fn over_the_head(ped: usize) -> Option<[f32; 2]> {
    let head = rva::entity_bone_world_pos(ped, SKEL_HEAD)
        .map(|p| p.add(Vec3::new(0.0, 0.0, 0.38)))
        .or_else(|| rva::entity_world_pos(ped).map(|p| p.add(Vec3::new(0.0, 0.0, 1.15))))?;
    let (x, y, _) = crate::camera::live_camera()?.project_world_ndc(head, toji_ui::picture_aspect())?;
    let at = [x * 0.5 + 0.5, 0.5 - y * 0.5];
    at.iter().all(|v| (0.0..=1.0).contains(v)).then_some(at)
}

/// Each frame. The person, and whether the clothes stay on, once the answer is yes.
pub fn tick() -> Option<(usize, bool)> {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let a = asked.as_mut()?;
    let open = toji_ui::dialog_open();
    let answer = ANSWER.swap(NONE, Ordering::AcqRel);
    let here = rva::is_ped_live(a.ped)
        && rva::entity_handle(a.ped) == Some(a.handle)
        && !rva::is_ped_dead_or_dying(a.ped)
        && rva::local_player_ped()
            .and_then(rva::entity_world_pos)
            .zip(rva::entity_world_pos(a.ped))
            .is_some_and(|(p, t)| p.dist(t) <= TOO_FAR_M);
    let (mut result, mut light) = (None, None);
    let done = if !here {
        if open {
            toji_ui::close_dialog();
        }
        true
    } else if answer != NONE {
        if a.light {
            if answer == YES {
                light = Some(a.ped);
            }
        } else {
            result = (answer == YES).then_some((a.ped, a.keep_outfit));
        }
        true
    } else {
        a.silent = if open { 0 } else { a.silent + 1 };
        a.silent > 10
    };
    if done {
        *asked = None;
        toji_ui::set_marker(None);
    } else {
        toji_ui::set_marker(over_the_head(a.ped));
    }
    // (Only now: the script thread asks for the two locks the other way round.)
    drop(asked);
    if let Some(ped) = light {
        crate::opening::begin(ped);
    }
    result
}

pub fn open() -> bool {
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_companion_who_went_off_is_not_who_the_quick_start_means() {
        let me = Vec3::new(-800.9, -299.3, 2.7);
        assert!(in_reach(me, Vec3::new(-795.0, -299.3, 2.7)));
        // As in the log of 2026-12-29: 59.9 m away, and every question closed at once.
        assert!(!in_reach(me, Vec3::new(-742.4, -312.3, 2.6)));
        assert!(REACH_M < TOO_FAR_M);
    }
}
