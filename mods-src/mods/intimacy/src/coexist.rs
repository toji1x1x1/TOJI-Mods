//! While OStimGTA has its menu open or plays a scene, everything here rests: keys, camera, signs,
//! questions, offers and people who come along. Afterwards it goes on by itself.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use bbc_mods::ostim;

/// So long after it has finished nothing begins here: its last key press is not ours.
const AFTER_MS: u64 = 600;
/// The quick start's key instead of F8 when OStimGTA has that one: F11.
pub(crate) const OTHER_KEY: i32 = 0x7A;

static RESTS: AtomicBool = AtomicBool::new(false);
static ENDED: AtomicBool = AtomicBool::new(false);
/// Who was flirted with goes home after a scene of OStimGTA.
static SEND_HOME: AtomicBool = AtomicBool::new(true);
static LAST_MS: AtomicU64 = AtomicU64::new(0);

pub fn sends_home() -> bool {
    SEND_HOME.load(Ordering::Relaxed)
}

pub fn set_sends_home(on: bool) {
    SEND_HOME.store(on, Ordering::Relaxed);
}

fn rests(busy: bool, scene: bool, own_scene: bool, since_ms: Option<u64>) -> bool {
    // (Its menu alone does not stop a scene of ours; a scene of its own ends ours first.)
    scene || (busy && !own_scene) || (!own_scene && since_ms.is_some_and(|ms| ms < AFTER_MS))
}

/// On every frame, before anything else. `true`: nothing more is done this time.
pub(crate) fn pause(now: u64) -> bool {
    let (busy, scene) = (ostim::busy(), ostim::scene());
    if busy {
        LAST_MS.store(now.max(1), Ordering::Relaxed);
    }
    let last = LAST_MS.load(Ordering::Relaxed);
    let since = (last != 0 && !busy).then(|| now.saturating_sub(last));
    if !rests(busy, scene, crate::is_scene_active(), since) {
        if RESTS.swap(false, Ordering::AcqRel) {
            let played = ENDED.swap(false, Ordering::AcqRel);
            tracing::info!("velvet: OStimGTA has finished, going on");
            if played && sends_home() {
                crate::bootycall::send_flirted_home();
            }
        }
        return false;
    }
    if !RESTS.swap(true, Ordering::AcqRel) {
        tracing::info!("velvet: resting while OStimGTA is in use");
        crate::focus::clear();
        crate::mouse::set_capture(false);
        crate::flirt::request_abort("OStimGTA is in use");
        crate::flirt::tick_marker(true);
        toji_ui::set_marker(None);
        toji_ui::keep_game_out(false);
        toji_ui::reserve_key(0);
    }
    if scene {
        crate::escort::count_scene(now);
    }
    if scene && !ENDED.swap(true, Ordering::AcqRel) {
        // (A companion stays: it may be the very one of that scene.)
        crate::stop_scene("a scene of OStimGTA begins");
        crate::escort::request_abort("a scene of OStimGTA begins");
        crate::strip_club::request_abort("a scene of OStimGTA begins");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rests_for_the_other_mod_and_a_moment_longer() {
        assert!(!rests(false, false, false, None));
        assert!(rests(true, false, false, None) && rests(true, true, false, None) && rests(true, true, true, None));
        // Its menu over one of our scenes: the scene goes on.
        assert!(!rests(true, false, true, None));
        assert!(rests(false, false, false, Some(100)) && !rests(false, false, false, Some(AFTER_MS)));
    }
}