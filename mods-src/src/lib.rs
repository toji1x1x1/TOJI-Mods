//! bbc-mods: pause-menu entries with native settings screens, and pick-your-own gameplay mods.
//!
//! Every module is opt-in: nothing happens unless the host calls its `install`. Gameplay mods are
//! separate crates in `mods/`. See README.md.

pub mod frame;
pub mod host;
pub mod lang;
pub mod lang_table;
pub mod native_screen;
pub mod ostim;
pub mod shopping;
pub mod natives;
pub mod pause_entries;
pub mod settings;
pub mod switches;

use std::sync::atomic::{AtomicBool, Ordering};

/// Set while the local player is clocked into an interior club stage shift so existing
/// VolumeLock / input hooks lift only the verified jump/climb/vault stage locks (restored on clock-out).
static CLUB_STAGE_UNLOCK: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn set_club_stage_unlock(active: bool) {
    CLUB_STAGE_UNLOCK.store(active, Ordering::Release);
}

/// "Free combat" of Classic Mode: weapons are allowed everywhere.
static FREE_COMBAT: AtomicBool = AtomicBool::new(false);

pub fn set_free_combat(on: bool) {
    FREE_COMBAT.store(on, Ordering::Release);
}

pub fn free_combat() -> bool {
    FREE_COMBAT.load(Ordering::Acquire)
}

#[inline]
pub fn club_stage_unlock_active() -> bool {
    CLUB_STAGE_UNLOCK.load(Ordering::Acquire)
}

/// Set while a mod has dressed the player for something (the lingerie of a shift): the mod that
/// keeps saved wardrobe pieces on leaves the clothes alone until it is over. The same goes for a
/// scene of OStimGTA, which changes the clothes and gives them back by itself.
static PLAYER_CLOTHES_HELD: AtomicBool = AtomicBool::new(false);

pub fn hold_player_clothes(held: bool) {
    PLAYER_CLOTHES_HELD.store(held, Ordering::Release);
}

pub fn player_clothes_held() -> bool {
    PLAYER_CLOTHES_HELD.load(Ordering::Acquire) || ostim::dresses()
}
