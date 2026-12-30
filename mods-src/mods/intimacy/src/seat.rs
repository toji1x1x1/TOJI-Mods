//! Whoever sits, lies or leans somewhere as the player talks to them gets up in their own time,
//! and goes back to it when the talk leads to nothing.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bbc_mods::natives;

use crate::math::Vec3;
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, entity_handle, entity_to_ref16_locked, entity_world_pos, entity_yaw, for_each_live_ped, is_ped_dead_or_dying,
    is_ped_female_human, is_ped_male_human, local_player_ped, task_follow_nav_mesh_to_coord_locked, task_stand_still_locked,
    is_ped_live, ped_current_vehicle, task_wander_standard_locked,
};

/// Getting up never takes longer.
const RISE_MS: u64 = 10_000;
/// By then they have begun to, or never will.
const BEGIN_MS: u64 = 5_000;
/// The order needs a moment before it shows.
const ORDER_MS: u64 = 250;
/// Within this of where they were there is something to do for them.
const BACK_M: f32 = 1.8;
const AGAIN_MS: u64 = 2_500;
/// So long they may walk back and settle down.
const WALK_MS: u64 = 15_000;
const LOOK_MS: u64 = 250;
/// So near stood whoever they were with.
const WITH_M: f32 = 2.5;
/// So near their old place they are back at it.
const HOME_M: f32 = 0.7;
const STAY_MS: i32 = 120_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rise {
    Wait,
    Done,
    /// They stay where they are: only the hard way helps.
    Stuck,
}

/// `at`: still at their place. `leaving`: getting up.
fn rise(at: bool, leaving: bool, since_ms: u64) -> Rise {
    if since_ms < ORDER_MS {
        Rise::Wait
    } else if !at && !leaving {
        Rise::Done
    } else if since_ms >= RISE_MS || (!leaving && since_ms >= BEGIN_MS) {
        Rise::Stuck
    } else {
        Rise::Wait
    }
}

/// Where somebody was busy with something.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    at: Vec3,
    yaw: f32,
    /// The game's own name for it.
    point: Option<natives::Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// They may still be getting up.
    Rising,
    First,
    Second,
    /// Only back to whoever they were with.
    Beside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Wait,
    Try(Step),
    Back,
    /// There is nothing left for them there: they walk on.
    Leave,
}

/// `on_the_way`: told to do something there, and not done with it.
fn next(step: Step, at: bool, leaving: bool, on_the_way: bool, since_ms: u64) -> Next {
    match step {
        Step::Rising => match rise(at, leaving, since_ms) {
            Rise::Wait => Next::Wait,
            Rise::Done => Next::Try(Step::First),
            // (They never got up.)
            Rise::Stuck if at && !leaving => Next::Back,
            Rise::Stuck => Next::Leave,
        },
        _ if at && !leaving && since_ms >= ORDER_MS => Next::Back,
        _ if since_ms < if on_the_way { WALK_MS } else { AGAIN_MS } => Next::Wait,
        Step::First => Next::Try(Step::Second),
        Step::Second | Step::Beside => Next::Leave,
    }
}

struct Return {
    ped: usize,
    handle: u32,
    home: Place,
    step: Step,
    since_ms: u64,
    looked_ms: u64,
}

static RETURNS: Mutex<Vec<Return>> = Mutex::new(Vec::new());
static ANY: AtomicBool = AtomicBool::new(false);

/// Script thread under `RVA_NATIVES_LOCK`.
unsafe fn busy(ped: usize) -> (bool, bool) {
    unsafe { entity_to_ref16_locked(ped).map_or((false, false), |r| (natives::at_scenario(r.0), natives::leaving_scenario(r.0))) }
}

/// Where they go back to after a talk, if they are busy with something now or on the way back to it.
/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn place_of(ped: usize) -> Option<Place> {
    let handle = entity_handle(ped)?;
    if ANY.load(Ordering::Acquire)
        && let Ok(all) = RETURNS.lock()
        && let Some(r) = all.iter().find(|r| (r.ped, r.handle) == (ped, handle))
    {
        return Some(r.home);
    }
    if !unsafe { busy(ped) }.0 {
        return None;
    }
    let point = unsafe { entity_to_ref16_locked(ped).and_then(|r| natives::scenario_point_of(r.0)) };
    Some(Place { at: entity_world_pos(ped)?, yaw: entity_yaw(ped), point })
}

/// They are to get up. Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn get_up(ped: usize) {
    unsafe {
        let gently = entity_to_ref16_locked(ped).is_some_and(|r| natives::leave_scenario_gently(r.0));
        // (Not only the secondary task: sitting is the main one.)
        let told = entity_to_ref16_locked(ped).is_some_and(|r| natives::end_tasks(r.0));
        tracing::info!("intimacy[seat]: ped={ped:#x} is to get up (gently={gently}, told={told})");
    }
}

/// How far they are with it. Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn rising(ped: usize, since_ms: u64) -> Rise {
    let (at, leaving) = unsafe { busy(ped) };
    rise(at, leaving, since_ms)
}

/// The talk is over: they take up again what they did.
pub(crate) fn go_back(ped: usize, handle: u32, home: Place, now: u64) {
    if !is_ped_live(ped) || entity_handle(ped) != Some(handle) || is_ped_dead_or_dying(ped) {
        return;
    }
    if let Ok(mut all) = RETURNS.lock() {
        all.retain(|r| r.ped != ped);
        all.push(Return { ped, handle, home, step: Step::Rising, since_ms: now, looked_ms: 0 });
        ANY.store(true, Ordering::Release);
    }
}

/// Another part of the mod needs this person now.
pub(crate) fn let_go(ped: usize) {
    if ANY.load(Ordering::Acquire)
        && let Ok(mut all) = RETURNS.lock()
    {
        all.retain(|r| r.ped != ped);
        ANY.store(!all.is_empty(), Ordering::Release);
    }
}

pub(crate) fn has_script_work() -> bool {
    ANY.load(Ordering::Acquire)
}

/// Whether somebody is still there with whom they were.
fn somebody_at(home: Vec3, but: usize) -> bool {
    let mut any = false;
    for_each_live_ped(local_player_ped().unwrap_or(0), |ped, pos, _| {
        any |= ped != but && pos.dist(home) <= WITH_M && (is_ped_female_human(ped) || is_ped_male_human(ped)) && !is_ped_dead_or_dying(ped);
    });
    any
}

/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now: u64) {
    let Ok(mut all) = RETURNS.lock() else { return };
    all.retain_mut(|r| {
        if now.saturating_sub(r.looked_ms) < LOOK_MS {
            return true;
        }
        r.looked_ms = now;
        let there = is_ped_live(r.ped) && entity_handle(r.ped) == Some(r.handle) && !is_ped_dead_or_dying(r.ped);
        // SAFETY: on the script thread, as said.
        if !there || ped_current_vehicle(r.ped).is_some() || unsafe { crate::emotes::fights(r.ped) } {
            return false;
        }
        // SAFETY: as above.
        unsafe {
            if r.step == Step::Beside {
                let near = entity_world_pos(r.ped).is_some_and(|p| p.dist_2d(r.home.at) <= HOME_M);
                if !near && now.saturating_sub(r.since_ms) < WALK_MS {
                    return true;
                }
                let stands = task_stand_still_locked(r.ped, STAY_MS);
                tracing::info!("intimacy[seat]: handle={:#x} is back with whoever they were with (near={near}, stands={stands})", r.handle);
                return false;
            }
            let (at, leaving) = busy(r.ped);
            let on_the_way = entity_to_ref16_locked(r.ped).is_some_and(|e| natives::has_scenario_task(e.0));
            match next(r.step, at, leaving, on_the_way, now.saturating_sub(r.since_ms)) {
                Next::Wait => true,
                Next::Try(step) => {
                    let again = step == Step::Second;
                    let begun = entity_to_ref16_locked(r.ped).is_some_and(|e| {
                        // (Exactly there first; then whatever there is close by.)
                        (!again && r.home.point.is_some_and(|p| natives::use_scenario_point(e.0, p)))
                            || natives::use_scenario_near(e.0, [r.home.at.x, r.home.at.y, r.home.at.z], if again { BACK_M * 1.7 } else { BACK_M }, again)
                    });
                    tracing::info!("intimacy[seat]: handle={:#x} goes back to what they did ({step:?}, {begun}, point known={})", r.handle, r.home.point.is_some());
                    (r.step, r.since_ms) = (step, now);
                    true
                }
                Next::Back => {
                    tracing::info!("intimacy[seat]: handle={:#x} does again what they did ({:?})", r.handle, r.step);
                    false
                }
                Next::Leave => {
                    if somebody_at(r.home.at, r.ped) && task_follow_nav_mesh_to_coord_locked(r.ped, r.home.at, 1.0, -1, 0.3, r.home.yaw) {
                        tracing::info!("intimacy[seat]: handle={:#x} does not get back to it and goes to whoever they were with", r.handle);
                        (r.step, r.since_ms) = (Step::Beside, now);
                        return true;
                    }
                    tracing::info!("intimacy[seat]: handle={:#x} does not get back to it and walks on", r.handle);
                    task_wander_standard_locked(r.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                    false
                }
            }
        }
    });
    ANY.store(!all.is_empty(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_gets_up_is_given_the_time_for_it() {
        assert_eq!(rise(false, false, 50), Rise::Wait, "the order does not show yet");
        assert_eq!(rise(true, false, 900), Rise::Wait);
        assert_eq!(rise(true, true, 4_000), Rise::Wait, "under way");
        assert_eq!(rise(false, false, 2_600), Rise::Done);
        assert_eq!(rise(true, false, BEGIN_MS), Rise::Stuck);
        assert_eq!(rise(true, true, RISE_MS), Rise::Stuck);
    }

    #[test]
    fn who_was_left_goes_back_or_walks_on() {
        assert_eq!(next(Step::Rising, true, true, false, 1_000), Next::Wait);
        assert_eq!(next(Step::Rising, false, false, false, 1_000), Next::Try(Step::First));
        assert_eq!(next(Step::Rising, true, false, false, BEGIN_MS), Next::Back, "never got up");
        assert_eq!(next(Step::First, false, false, false, 1_000), Next::Wait);
        assert_eq!(next(Step::First, true, false, false, 1_000), Next::Back);
        assert_eq!(next(Step::First, false, false, false, AGAIN_MS), Next::Try(Step::Second));
        assert_eq!(next(Step::First, false, false, true, AGAIN_MS), Next::Wait, "still walks there");
        assert_eq!(next(Step::First, false, false, true, WALK_MS), Next::Try(Step::Second));
        assert_eq!(next(Step::Second, false, false, false, AGAIN_MS), Next::Leave);
    }
}