//! Who was with somebody the player talks to: a partner, a dog. A talk stops the walk they had
//! together, and the game does not take it up again. So whoever walked beside them stays beside
//! them: stands there during the talk, and is led along after it until both are far away.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::math::Vec3;
use crate::rva::{
    entity_handle, entity_world_pos, entity_yaw, for_each_live_ped, is_jason_ped, is_lucia_ped, is_mandy_ped, is_ped_dead_or_dying,
    is_ped_female_human, is_ped_live, is_ped_male_human, local_player_ped, ped_current_vehicle, task_follow_nav_mesh_to_coord_locked,
    DEFAULT_NAVMESH_FINAL_HEADING, TASK_ID_WANDER, is_script_task_active_locked, task_stand_still_locked, task_wander_standard_locked,
};

/// So close they are together, if they also look the same way.
const BESIDE_M: f32 = 3.0;
const SAME_WAY: f32 = 0.9;
/// Whoever does not look the same way has to stay for so long: others only pass by.
const STAYS_MS: u64 = 4_000;
/// Nobody farther than this waited for them.
const WAITED_M: f32 = 7.0;
const MOST: usize = 3;

const ORDER_MS: u64 = 700;
/// No new order as long as the last one leads to almost the same place.
const MOVED_M: f32 = 0.8;
const AHEAD_M: f32 = 1.2;
const LAGS_M: f32 = 4.5;
/// Whoever moved less than this between two orders stands.
const STANDS_M: f32 = 0.25;
/// So near the place beside somebody who stands, the other one stands too.
const THERE_M: f32 = 1.2;
const STAND_MS: i32 = 4_000;
const STAND_AGAIN_MS: u64 = 2_000;
/// The one who leads stands for so long without a walk to go on with: they are sent on.
const IDLE_MS: u64 = 1_400;
/// With one it may be a red light; after so long it is not.
const STUCK_MS: u64 = 8_000;
const SENT_ON: u8 = 6;
/// The two have lost each other.
const LOST_M: f32 = 30.0;
/// Out here nobody sees them any more.
const AWAY_M: f32 = 70.0;
const LONGEST_MS: u64 = 240_000;

#[derive(Clone, Copy)]
struct Who {
    ped: usize,
    handle: u32,
}

impl Who {
    /// Where they are, as long as they are there and on foot.
    fn at(self) -> Option<Vec3> {
        (is_ped_live(self.ped)
            && entity_handle(self.ped) == Some(self.handle)
            && !is_ped_dead_or_dying(self.ped)
            && ped_current_vehicle(self.ped).is_none())
        .then(|| entity_world_pos(self.ped))
        .flatten()
    }
}

struct Beside {
    who: Who,
    same_way: bool,
    /// On which side of the other, in metres (more than 0: right).
    side: f32,
}

struct Walk {
    leader: Who,
    who: Who,
    side: f32,
    begun_ms: u64,
    looked_ms: u64,
    /// Where the leader was then.
    led_at: Option<Vec3>,
    to: Option<Vec3>,
    stood_ms: u64,
    /// Since when the leader stands, and how often they were sent on.
    idle_since: Option<u64>,
    sent_on: u8,
}

/// Whether the leader has to be told to walk again. The game sometimes ends the walk they were
/// given after the talk, and then both would wait for each other.
fn sends_on(stands_for: u64, walk: bool, sent: u8) -> bool {
    sent < SENT_ON && stands_for >= if walk { STUCK_MS } else { IDLE_MS }
}

impl Walk {
    fn new(leader: Who, b: &Beside, now: u64) -> Self {
        Self { leader, who: b.who, side: b.side, begun_ms: now, looked_ms: 0, led_at: None, to: None, stood_ms: 0, idle_since: None, sent_on: 0 }
    }
}

struct Company {
    /// The one the player talks to, since when, and who was beside them.
    met: Option<(Who, u64, Vec<Beside>)>,
    walks: Vec<Walk>,
}

static COMPANY: Mutex<Company> = Mutex::new(Company { met: None, walks: Vec::new() });
static WALKS: AtomicBool = AtomicBool::new(false);

fn off_by(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    d.min(std::f32::consts::TAU - d)
}

/// How far to the right of somebody at `at` who looks along `yaw` the place `other` is.
fn side_of(at: Vec3, yaw: f32, other: Vec3) -> f32 {
    yaw.cos() * (other.x - at.x) + yaw.sin() * (other.y - at.y)
}

/// The place beside the one who leads, a little ahead, so that nobody stops at every order.
fn place_beside(at: Vec3, yaw: f32, side: f32, ahead: f32) -> Vec3 {
    let side = side.abs().clamp(0.8, 1.3).copysign(side);
    Vec3::new(
        at.x - yaw.sin() * ahead + yaw.cos() * side,
        at.y + yaw.cos() * ahead + yaw.sin() * side,
        at.z,
    )
}

/// Whether they belong together, by how the talk began and where they are at its end.
fn belongs(same_way: bool, talked_ms: u64, apart: f32) -> bool {
    apart <= WAITED_M && (same_way || talked_ms >= STAYS_MS)
}

/// Before a talk of the player with `ped` changes where they go. Script thread.
pub(crate) fn meet(ped: usize, player: usize, now: u64) {
    let Ok(mut all) = COMPANY.lock() else { return };
    all.met = None;
    let (Some(handle), Some(at)) = (entity_handle(ped), entity_world_pos(ped)) else { return };
    let yaw = entity_yaw(ped);
    let mut beside = Vec::new();
    for_each_live_ped(player, |other, pos, _| {
        if other == ped
            || pos.dist_2d(at) > BESIDE_M
            || (pos.z - at.z).abs() > 1.5
            || is_jason_ped(other) || is_lucia_ped(other) || is_mandy_ped(other)
            || crate::bootycall::active_companion_ped() == Some(other)
        {
            return;
        }
        let Some(handle) = entity_handle(other) else { return };
        let who = Who { ped: other, handle };
        if who.at().is_some() {
            beside.push((pos.dist_2d(at), Beside { who, same_way: off_by(entity_yaw(other), yaw) <= SAME_WAY, side: side_of(at, yaw, pos) }));
        }
    });
    beside.sort_by(|a, b| a.0.total_cmp(&b.0));
    beside.truncate(MOST);
    for (dist, b) in &beside {
        let human = is_ped_female_human(b.who.ped) || is_ped_male_human(b.who.ped);
        tracing::info!("intimacy[company]: {dist:.1} m beside the target: handle={:#x}, human={human}, same way={}", b.who.handle, b.same_way);
    }
    if !beside.is_empty() {
        let leader = Who { ped, handle };
        for (_, b) in beside.iter().filter(|(_, b)| b.same_way) {
            all.walks.retain(|w| w.who.ped != b.who.ped);
            all.walks.push(Walk::new(leader, b, now));
        }
        all.met = Some((leader, now, beside.into_iter().map(|b| b.1).collect()));
        WALKS.store(!all.walks.is_empty(), Ordering::Release);
    }
}

/// The talk is over. `leaves`: the target goes their own way, not with the player. Script thread.
pub(crate) fn part(ped: usize, leaves: bool, now: u64) {
    let Ok(mut all) = COMPANY.lock() else { return };
    let met = all.met.take_if(|m| m.0.ped == ped);
    if !leaves {
        // (The others go their own way then.)
        for w in all.walks.iter_mut().filter(|w| w.leader.ped == ped) {
            w.leader.ped = 0;
        }
        return;
    }
    let Some((leader, since, beside)) = met else { return };
    let Some(at) = leader.at() else { return };
    for b in beside {
        let Some(pos) = b.who.at() else { continue };
        let apart = pos.dist(at);
        let goes = belongs(b.same_way, now.saturating_sub(since), apart);
        tracing::info!("intimacy[company]: after the talk handle={:#x} is {apart:.1} m away, goes along: {goes}", b.who.handle);
        all.walks.retain(|w| w.who.ped != b.who.ped);
        if goes {
            all.walks.push(Walk::new(leader, &b, now));
        }
    }
    WALKS.store(!all.walks.is_empty(), Ordering::Release);
}

/// Another part of the mod needs this person now.
pub(crate) fn let_go(ped: usize) {
    if !WALKS.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut all) = COMPANY.lock() {
        all.walks.retain(|w| w.who.ped != ped && w.leader.ped != ped);
        WALKS.store(!all.walks.is_empty(), Ordering::Release);
    }
}

pub(crate) fn has_script_work() -> bool {
    WALKS.load(Ordering::Acquire)
}

/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now: u64) {
    let Ok(mut all) = COMPANY.lock() else { return };
    let player = local_player_ped().and_then(entity_world_pos);
    let talks = all.met.as_ref().map(|m| m.0.handle);
    all.walks.retain_mut(|w| {
        if now.saturating_sub(w.looked_ms) < ORDER_MS {
            return true;
        }
        w.looked_ms = now;
        let why = match (w.leader.at(), w.who.at(), player) {
            (Some(at), Some(pos), Some(here)) => {
                let apart = pos.dist(at);
                // SAFETY: on the script thread, as said.
                if unsafe { crate::emotes::fights(w.leader.ped) || crate::emotes::fights(w.who.ped) } {
                    "somebody fights or flees"
                } else if apart > LOST_M {
                    "they lost each other"
                } else if at.dist(here) > AWAY_M || now.saturating_sub(w.begun_ms) > LONGEST_MS {
                    "far enough"
                } else {
                    let stands = w.led_at.replace(at).is_some_and(|last| last.dist_2d(at) < STANDS_M);
                    if !stands || talks == Some(w.leader.handle) {
                        w.idle_since = None;
                    } else {
                        let stands_for = now.saturating_sub(*w.idle_since.get_or_insert(now));
                        // SAFETY: as above.
                        unsafe {
                            let walk = is_script_task_active_locked(w.leader.ped, TASK_ID_WANDER);
                            if sends_on(stands_for, walk, w.sent_on) {
                                let begun = task_wander_standard_locked(w.leader.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                                w.sent_on += 1;
                                w.idle_since = None;
                                tracing::info!(
                                    "intimacy[company]: the leader handle={:#x} stood for {stands_for} ms (had a walk={walk}) and is sent on ({begun}), time {}",
                                    w.leader.handle, w.sent_on
                                );
                            }
                        }
                    }
                    let to = place_beside(at, entity_yaw(w.leader.ped), w.side, if stands { 0.0 } else { AHEAD_M });
                    if stands && (pos.dist_2d(to) <= THERE_M || pos.dist_2d(at) <= THERE_M) {
                        if now.saturating_sub(w.stood_ms) >= STAND_AGAIN_MS {
                            // SAFETY: as above.
                            let begun = unsafe { task_stand_still_locked(w.who.ped, STAND_MS) };
                            if w.stood_ms == 0 {
                                tracing::info!("intimacy[company]: handle={:#x} waits beside them ({begun}, {apart:.1} m apart)", w.who.handle);
                            }
                            w.stood_ms = now;
                        }
                        // (Whatever comes next is a new order.)
                        w.to = None;
                        return true;
                    }
                    w.stood_ms = 0;
                    if w.to.is_none_or(|last| last.dist_2d(to) >= MOVED_M) {
                        let speed = if apart > LAGS_M { 2.0 } else { 1.0 };
                        // SAFETY: as above.
                        let begun = unsafe { task_follow_nav_mesh_to_coord_locked(w.who.ped, to, speed, -1, 0.4, entity_yaw(w.leader.ped)) };
                        if w.to.is_none() {
                            tracing::info!("intimacy[company]: handle={:#x} walks along again ({begun}, {apart:.1} m apart)", w.who.handle);
                        }
                        w.to = Some(to);
                    }
                    return true;
                }
            }
            _ => "somebody is gone",
        };
        tracing::info!("intimacy[company]: handle={:#x} is on their own again after {} s: {why}", w.who.handle, now.saturating_sub(w.begun_ms) / 1_000);
        // SAFETY: as above.
        if w.who.at().is_some() && (is_ped_female_human(w.who.ped) || is_ped_male_human(w.who.ped)) && !unsafe { crate::emotes::fights(w.who.ped) } {
            unsafe { task_wander_standard_locked(w.who.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0) };
        }
        false
    });
    WALKS.store(!all.walks.is_empty(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_only_passes_by_does_not_belong_to_them() {
        assert!(belongs(true, 500, 1.5), "walked beside them");
        assert!(!belongs(false, 1_500, 2.0), "came the other way");
        assert!(belongs(false, 9_000, 2.0), "stood there all the time");
        assert!(!belongs(true, 9_000, 12.0), "went on alone");
    }

    #[test]
    fn who_leads_is_sent_on_but_not_at_a_red_light() {
        assert!(!sends_on(700, false, 0) && sends_on(1_400, false, 0));
        assert!(!sends_on(5_000, true, 0) && sends_on(8_000, true, 0));
        assert!(!sends_on(60_000, false, SENT_ON), "they want to stand there");
    }

    #[test]
    fn they_walk_on_the_side_where_they_were() {
        let at = Vec3::new(10.0, 5.0, 1.0);
        for yaw in [0.0_f32, 1.0, 2.5, -2.0] {
            for side in [1.0_f32, -1.0] {
                let to = place_beside(at, yaw, side, AHEAD_M);
                assert!((side_of(at, yaw, to) - side).abs() < 0.01);
                let ahead = -yaw.sin() * (to.x - at.x) + yaw.cos() * (to.y - at.y);
                assert!((ahead - AHEAD_M).abs() < 0.01);
            }
        }
        // Never inside each other, and not across the street.
        assert!(side_of(at, 0.0, place_beside(at, 0.0, 0.1, 0.0)) >= 0.79);
        assert!(side_of(at, 0.0, place_beside(at, 0.0, -2.9, 0.0)) >= -1.31);
    }
}