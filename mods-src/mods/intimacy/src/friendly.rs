//! While the player dances, people nearby take it kindly: nobody gets angry about it, and every few
//! seconds somebody looks over and says something nice; whoever walks by may stop for a gesture.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bbc_mods::natives;

use crate::flirt::{Gesture, detect_club_context, roll_0_99};
use crate::math::{Vec3, joaat32};
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, WORLD_PROBE_FLAGS_MAP_AND_PROPS, entity_bone_world_pos, entity_handle, entity_to_ref16_locked,
    entity_world_pos, entity_yaw, for_each_live_ped, has_current_script_handler_locked, is_in_uniform, is_jason_ped, is_lucia_ped,
    is_mandy_ped, is_ped_dead_or_dying, is_ped_female_human, is_ped_live, is_ped_male_human, local_player_ped, ped_current_vehicle,
    probe_world_ray, task_wander_standard_locked,
};
use crate::skeleton::gaze;

const LOOK_EVERY_MS: u64 = 5_000;
const RANGE_M: f32 = 8.0;
/// Heads turned at once. (The people who dance along need theirs too.)
const MOST: usize = 2;
const WATCH_MS: u64 = 6_000;
/// By then it shows whether they were walking.
const NOTICE_MS: u64 = 700;
const WALKED_M: f32 = 0.35;
const GESTURE_MS: u64 = 3_000;
const GESTURE_PCT: u32 = 50;
/// The same person does it once in this time.
const AGAIN_MS: u64 = 60_000;
/// So many of the nearest are looked at closely each time.
const TRIES: usize = 4;

struct Fan {
    ped: usize,
    handle: u32,
    from: Vec3,
    since_ms: u64,
    noticed: bool,
    gesture: Option<Gesture>,
}

struct Crowd {
    fans: Vec<Fan>,
    rest: Vec<(u32, u64)>,
    looked_ms: u64,
    rolls: u64,
}

static CROWD: Mutex<Crowd> = Mutex::new(Crowd { fans: Vec::new(), rest: Vec::new(), looked_ms: 0, rolls: 0 });
static WATCHED: AtomicBool = AtomicBool::new(false);

fn dancing() -> bool {
    crate::emotes::dancing() || crate::escort::is_dancing_fast()
}

pub(crate) fn has_script_work() -> bool {
    WATCHED.load(Ordering::Acquire) || dancing()
}

/// Another part of the mod needs this person now.
pub(crate) fn let_go(ped: usize) {
    if WATCHED.load(Ordering::Acquire)
        && let Ok(mut crowd) = CROWD.lock()
    {
        crowd.fans.retain(|f| f.ped != ped);
    }
}

/// Only who was walking by and has the player in front of them stops: whoever sits, works or leans
/// on something goes on with it.
fn may_stop(walked: f32, at_work: bool, in_club: bool, sees: bool, roll: u32) -> bool {
    walked >= WALKED_M && !at_work && !in_club && sees && roll < GESTURE_PCT
}

/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now: u64) {
    if !unsafe { has_current_script_handler_locked() } {
        return;
    }
    let Ok(mut crowd) = CROWD.lock() else { return };
    let crowd = &mut *crowd;
    let place = local_player_ped().and_then(|p| Some((p, entity_world_pos(p)?)));
    let Some((player, here)) = place.filter(|_| !bbc_mods::ostim::scene() && !crate::is_scene_active()) else {
        crowd.fans.clear();
        WATCHED.store(false, Ordering::Release);
        return;
    };
    if dancing() {
        unsafe { natives::keep_calm() };
        if now.saturating_sub(crowd.looked_ms) >= LOOK_EVERY_MS {
            crowd.looked_ms = now;
            crowd.rest.retain(|r| now < r.1);
            // (Not while a client is there or asks: that one has the player's attention.)
            if crowd.fans.len() < MOST && !crate::asks() && !crate::escort::with_client_fast() {
                unsafe { find(crowd, player, here, now) };
            }
        }
    }
    let face = entity_bone_world_pos(player, joaat32("SKEL_Head"));
    let rolls = crowd.rolls;
    crowd.fans.retain_mut(|f| unsafe { turn(f, here, face, now, rolls) });
    WATCHED.store(!crowd.fans.is_empty(), Ordering::Release);
}

unsafe fn find(crowd: &mut Crowd, player: usize, here: Vec3, now: u64) {
    let mut near = Vec::new();
    for_each_live_ped(player, |ped, pos, _| {
        let far = pos.dist_2d(here);
        if (0.8..=RANGE_M).contains(&far) && (pos.z - here.z).abs() < 1.5 {
            near.push((far, ped, pos));
        }
    });
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let fresh = near.into_iter().filter_map(|(far, ped, pos)| {
        let handle = entity_handle(ped)?;
        (!crowd.rest.iter().any(|r| r.0 == handle)).then_some((far, ped, pos, handle))
    });
    let found = fresh.take(TRIES).find(|&(_, ped, pos, handle)| unsafe { is_free(player, here, ped, pos, handle) });
    let Some((far, ped, pos, handle)) = found else { return };
    crowd.rolls = crowd.rolls.wrapping_add(1);
    crowd.rest.push((handle, now + AGAIN_MS));
    crowd.fans.push(Fan { ped, handle, from: pos, since_ms: now, noticed: false, gesture: None });
    crate::audio::request_ambient_speech(ped, &[crate::audio::CTX_GREET_FRIENDLY]);
    tracing::info!("intimacy[friendly]: somebody likes the dance from {far:.1} m");
}

/// Script thread under `RVA_NATIVES_LOCK`.
unsafe fn is_free(player: usize, here: Vec3, ped: usize, pos: Vec3, handle: u32) -> bool {
    let high = |v: Vec3| Vec3::new(v.x, v.y, v.z + 0.5);
    ped != player
        && (is_ped_male_human(ped) || is_ped_female_human(ped))
        && !(is_lucia_ped(ped) || is_jason_ped(ped) || is_mandy_ped(ped))
        && !is_in_uniform(ped)
        && !is_ped_dead_or_dying(ped)
        && ped_current_vehicle(ped).is_none()
        && !crate::undress::is_ped_pos_locked(ped)
        && crate::bootycall::active_companion_ped() != Some(ped)
        && !crate::emotes::dances_along(handle)
        && unsafe { crate::ambient::unowned_locked(ped) && !crate::emotes::fights(ped) }
        && probe_world_ray(high(pos), high(here), WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none()
}

/// `false`: they are on their own again.
unsafe fn turn(f: &mut Fan, here: Vec3, face: Option<Vec3>, now: u64, rolls: u64) -> bool {
    if !is_ped_live(f.ped) || entity_handle(f.ped) != Some(f.handle) || is_ped_dead_or_dying(f.ped) || ped_current_vehicle(f.ped).is_some() {
        return false;
    }
    if let Some(face) = face {
        gaze::watch(f.ped, face);
    }
    let gone = now.saturating_sub(f.since_ms);
    if let Some(gesture) = &mut f.gesture {
        if gone < NOTICE_MS + GESTURE_MS {
            unsafe { gesture.pump() };
            return true;
        }
        // The gesture took the place of their walk.
        if gesture.began() && unsafe { !crate::emotes::fights(f.ped) && crate::ambient::unowned_locked(f.ped) } {
            unsafe { task_wander_standard_locked(f.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0) };
        }
        return false;
    }
    if !f.noticed && gone >= NOTICE_MS {
        f.noticed = true;
        let Some(pos) = entity_world_pos(f.ped) else { return false };
        let sees = crate::emotes::in_view(pos, entity_yaw(f.ped), here);
        let at_work = unsafe { entity_to_ref16_locked(f.ped).is_none_or(|r| natives::at_scenario(r.0)) };
        let roll = roll_0_99(now, f.handle, rolls);
        if may_stop(pos.dist_2d(f.from), at_work, detect_club_context(here).is_some(), sees, roll)
            && unsafe { !crate::emotes::fights(f.ped) }
        {
            f.gesture = Some(Gesture::kind(f.ped, f.handle, now));
        }
    }
    gone < WATCH_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_somebody_walking_by_stops_for_a_gesture() {
        assert!(may_stop(0.9, false, false, true, 0));
        assert!(!may_stop(0.1, false, false, true, 0), "stands there");
        assert!(!may_stop(0.9, true, false, true, 0), "is at work");
        assert!(!may_stop(0.9, false, true, true, 0), "in a club they dance along instead");
        assert!(!may_stop(0.9, false, false, false, 0), "looks the other way");
        assert!(!may_stop(0.9, false, false, true, GESTURE_PCT), "not everybody");
    }

    #[test]
    fn a_look_ends_after_the_gesture_and_heads_are_left_for_the_partners() {
        assert!(NOTICE_MS + GESTURE_MS <= WATCH_MS);
        assert!(AGAIN_MS > WATCH_MS && MOST + 6 <= 8);
    }
}
