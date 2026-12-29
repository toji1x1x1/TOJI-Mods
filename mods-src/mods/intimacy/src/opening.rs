//! The start key with OStimGTA: whoever the player looks at is talked to in the window of the flirt,
//! and after a yes OStimGTA begins with one of its quiet poses. From there on its own menu decides.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bbc_mods::lang::tr;
use bbc_mods::ostim;

use crate::math::Vec3;
use crate::rva;

static WORK: AtomicBool = AtomicBool::new(false);
/// So long the one who said yes may take to come along.
const COME_ALONG_MS: u64 = 8_000;
/// So long both may take to get out of a car.
const GET_OUT_MS: u64 = 30_000;
/// So long after the request the scene must run.
const BEGIN_MS: u64 = 4_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Waits,
    Asked,
}

struct Next {
    ped: usize,
    handle: u32,
    since_ms: u64,
    step: Step,
    kiss: bool,
    /// They were told to get out of the car.
    told: bool,
    /// Where the car was last, and since when: once it stands they get out.
    car_at: Option<(Vec3, u64)>,
    asked_ms: u64,
    /// The free place both walk to, and since when.
    aside: Option<(Vec3, u64)>,
    /// Nothing of a car is in the way (or no better place was found).
    clear: bool,
}

/// What lies on the ground around the player needs this much room beside a car.
const ROOM_M: f32 = 2.3;
/// So long both may take to walk to the free place.
const ASIDE_MS: u64 = 9_000;

/// A car seen from above.
#[derive(Clone, Copy)]
struct Car {
    at: Vec3,
    right: Vec3,
    fwd: Vec3,
    min: Vec3,
    max: Vec3,
}

impl Car {
    /// From its outline to the point; 0 inside.
    fn gap(&self, p: Vec3) -> f32 {
        let (x, y) = (p.x - self.at.x, p.y - self.at.y);
        let out = |along: Vec3, min: f32, max: f32| {
            let v = x * along.x + y * along.y;
            (min - v).max(v - max).max(0.0)
        };
        out(self.right, self.min.x, self.max.x).hypot(out(self.fwd, self.min.y, self.max.y))
    }
}

fn is_clear(cars: &[Car], p: Vec3) -> bool {
    cars.iter().all(|c| c.gap(p) >= ROOM_M)
}

/// Clear places around, the best first: near, and rather on the right of the car, where the pavement is.
fn places(cars: &[Car], from: Vec3) -> Vec<Vec3> {
    let nearest = cars.iter().min_by(|a, b| a.gap(from).total_cmp(&b.gap(from)));
    let mut all: Vec<(f32, Vec3)> = (2..=12)
        .flat_map(|r| (0..16).map(move |i| (r as f32, i as f32 * std::f32::consts::TAU / 16.0)))
        .map(|(r, a)| (r, Vec3::new(from.x + r * a.cos(), from.y + r * a.sin(), from.z)))
        .filter(|&(_, p)| is_clear(cars, p))
        .map(|(r, p)| {
            let left = nearest.is_some_and(|c| (p.x - c.at.x) * c.right.x + (p.y - c.at.y) * c.right.y < 0.0);
            (r + if left { 4.0 } else { 0.0 }, p)
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, p)| p).collect()
}

/// Where both go before it begins. None: they can stay, or there is nothing better.
fn away_from_cars(from: Vec3) -> Option<Vec3> {
    let mut cars = Vec::new();
    rva::for_each_live_vehicle(|veh, at| {
        if at.dist_2d(from) < 25.0
            && (at.z - from.z).abs() < 4.0
            && let (Some((right, fwd, _, at)), Some((_, min, max))) = (rva::entity_basis_and_pos(veh), rva::entity_model_key64_and_aabb(veh))
        {
            cars.push(Car { at, right, fwd, min, max });
        }
    });
    if is_clear(&cars, from) {
        return None;
    }
    let found = places(&cars, from).into_iter().take(60).find_map(|p| {
        let stand = rva::probe_floor_stand_pos(p.x, p.y, from.z)?;
        ((stand.z - from.z).abs() < 0.8 && rva::probe_world_ray(from, stand, rva::WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none()).then_some(stand)
    });
    if found.is_none() {
        tracing::info!("velvet: no free place beside the car, it begins here");
    }
    found
}

/// Where the partner stands there: a step from the player, on the side they come from.
fn beside(place: Vec3, from: Vec3) -> Vec3 {
    let far = place.dist_2d(from).max(0.1);
    Vec3::new(place.x + (from.x - place.x) / far, place.y + (from.y - place.y) / far, place.z)
}

#[cfg(test)]
#[test]
fn a_free_place_is_beside_the_car_and_not_in_it() {
    let v = Vec3::new;
    let car = Car { at: v(0.0, 0.0, 0.0), right: v(1.0, 0.0, 0.0), fwd: v(0.0, 1.0, 0.0), min: v(-1.0, -2.4, -0.5), max: v(1.0, 2.4, 1.2) };
    assert_eq!(car.gap(v(0.5, 1.0, 0.0)), 0.0);
    assert!((car.gap(v(3.0, 0.0, 0.0)) - 2.0).abs() < 1e-5);
    let out = v(1.5, 0.5, 0.0);
    assert!(!is_clear(&[car], out));
    let all = places(&[car], out);
    assert!(all.iter().all(|&p| is_clear(&[car], p)));
    assert!(all[0].x > 0.0 && all[0].dist_2d(out) <= 3.1, "near, on the right");
    // Got out on the left: around the car if that is not much farther, else away from it.
    assert!(!places(&[car], v(-1.5, 0.5, 0.0)).is_empty());
    assert!((beside(all[0], out).dist_2d(all[0]) - 1.0).abs() < 1e-4);
}

static NEXT: Mutex<Option<Next>> = Mutex::new(None);

/// Whether OStimGTA plays the scenes, and Velvet none.
pub(crate) fn takes_over() -> bool {
    ostim::can_begin()
}

/// A scene of Velvet was asked for while OStimGTA plays them.
pub(crate) fn instead(partner: Option<usize>) {
    match partner.filter(|&ped| crate::bootycall::active_companion_ped() == Some(ped)) {
        Some(ped) => begin(ped),
        None => say("OStimGTA is switched on, so the animations of Velvet rest. It can be switched off in its tab"),
    }
}

fn say(text: &str) {
    crate::undress::request_toast("VELVET", text, 4.0);
}

/// Its own menu is where one goes on, or can be alone.
fn with_key(text: &str) -> String {
    match ostim::menu_key_name() {
        Some(key) => format!("{} ({key})", tr(text)),
        None => tr(text).into_owned(),
    }
}

/// The start key was pressed.
pub(crate) fn pressed(keep_outfit: bool) {
    let Some(place) = rva::local_player_ped().and_then(rva::entity_world_pos) else { return };
    if let Some(ped) = crate::bootycall::active_companion_ped() {
        // (They have said yes before; only this once more.)
        if rva::entity_world_pos(ped).is_some_and(|p| crate::quick::in_reach(place, p)) {
            crate::quick::ask(ped, keep_outfit, true);
        } else {
            say("Your companion is too far away");
        }
    } else if !crate::flirt::request_talk() {
        say("Flirting is switched off");
    }
}

pub(crate) fn nobody_near() {
    say(&with_key("Nobody to talk to near you. Alone: hold the menu key of OStimGTA"));
}

/// This person has said yes.
pub(crate) fn begin(ped: usize) {
    begin_with(ped, false);
}

/// `kiss`: with a kiss instead of a quiet pose.
pub(crate) fn begin_with(ped: usize, kiss: bool) {
    let Some(handle) = rva::entity_handle(ped) else { return };
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Next { ped, handle, since_ms: crate::now_ms(), step: Step::Waits, kiss, told: false, car_at: None, asked_ms: 0, aside: None, clear: false });
    WORK.store(true, Ordering::Release);
}

pub(crate) fn has_script_work() -> bool {
    WORK.load(Ordering::Acquire)
}

/// # Safety
/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now_ms: u64) {
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    let done = match next.as_mut() {
        None => true,
        // SAFETY: as said.
        Some(n) => unsafe { step(n, now_ms) },
    };
    if done {
        *next = None;
        WORK.store(false, Ordering::Release);
    }
}

unsafe fn step(n: &mut Next, now_ms: u64) -> bool {
    let waited = now_ms.saturating_sub(n.since_ms);
    if n.step == Step::Asked {
        if ostim::scene() {
            say(&with_key("What comes next is chosen in the menu of OStimGTA"));
            return true;
        }
        if waited >= BEGIN_MS {
            tracing::warn!("velvet: OStimGTA did not begin");
            say("OStimGTA could not begin here");
            return true;
        }
        return false;
    }
    let here = rva::is_ped_live(n.ped) && rva::entity_handle(n.ped) == Some(n.handle) && !rva::is_ped_dead_or_dying(n.ped);
    if !here || waited >= if n.told { GET_OUT_MS } else { COME_ALONG_MS } || rva::is_on_mission() {
        tracing::info!("velvet: nothing begins with OStimGTA (here={here}, after {waited} ms)");
        return true;
    }
    // (First they are a companion: then they stay during the scene, and can go home after it.)
    if crate::bootycall::active_companion_ped() != Some(n.ped) || crate::native_ui::is_modal_open() {
        return false;
    }
    let Some(player) = rva::local_player_ped() else { return false };
    let cars = [player, n.ped].map(rva::ped_current_vehicle);
    if cars.iter().any(Option::is_some) {
        if !n.told {
            (n.told, n.since_ms) = (true, now_ms);
            say("You are both getting out of the car");
        }
        // Both at once, as soon as the car stands: whoever goes with the player stays seated as long
        // as the player does.
        if let Some(at) = cars[0].or(cars[1]).and_then(rva::entity_world_pos) {
            let stands = match n.car_at {
                Some((was, since)) if was.dist(at) < 0.12 => now_ms.saturating_sub(since) >= 500,
                _ => {
                    n.car_at = Some((at, now_ms));
                    false
                }
            };
            if stands && now_ms.saturating_sub(n.asked_ms) >= 3_500 {
                n.asked_ms = now_ms;
                for (who, car) in [player, n.ped].into_iter().zip(cars) {
                    if let Some(car) = car {
                        // SAFETY: on the script thread, as said.
                        let ok = unsafe { rva::task_leave_vehicle_locked(who, car, 0) };
                        tracing::info!("velvet: first out of the car (player={}, asked={ok})", who == player);
                    }
                }
            }
        }
        return false;
    }
    if !n.clear {
        let (Some(at), Some(theirs)) = (rva::entity_world_pos(player), rva::entity_world_pos(n.ped)) else { return false };
        match n.aside {
            None => match away_from_cars(at) {
                None => n.clear = true,
                Some(place) => {
                    (n.told, n.since_ms, n.aside) = (true, now_ms, Some((place, now_ms)));
                    // SAFETY: on the script thread, as said.
                    let ok = unsafe {
                        rva::task_follow_nav_mesh_to_coord_locked(player, place, 1.25, -1, 0.3, rva::DEFAULT_NAVMESH_FINAL_HEADING)
                            && rva::task_follow_nav_mesh_to_coord_locked(n.ped, beside(place, theirs), 1.25, -1, 0.3, rva::DEFAULT_NAVMESH_FINAL_HEADING)
                    };
                    tracing::info!("velvet: first away from the car, {:.1} m (asked={ok})", at.dist_2d(place));
                    return false;
                }
            },
            Some((place, since)) => {
                let (near, theirs_near) = (at.dist_2d(place) <= 0.8, theirs.dist_2d(place) <= 2.0);
                if !(near && theirs_near) {
                    if now_ms.saturating_sub(since) < ASIDE_MS {
                        return false;
                    }
                    tracing::info!("velvet: put at the free place (player={}, partner={})", !near, !theirs_near);
                    // SAFETY: on the script thread, as said.
                    unsafe {
                        if !near {
                            rva::set_entity_coords_detached_locked(player, place, 0.0);
                        }
                        if !theirs_near {
                            rva::set_entity_coords_detached_locked(n.ped, beside(place, theirs), 0.0);
                        }
                    }
                }
                n.clear = true;
                // (The next turn begins it, with both where they are now.)
                return false;
            }
        }
    }
    // SAFETY: on the script thread, as said.
    let Some(other) = (unsafe { rva::entity_to_ref16_locked(n.ped) }) else { return false };
    let women = [player, n.ped].into_iter().filter(|&p| rva::is_ped_female_human(p)).count();
    let chance = (now_ms ^ (now_ms >> 7) ^ n.handle as u64) as usize;
    match ostim::begin_light(other.0, women, n.kiss, chance) {
        Some(name) => {
            tracing::info!("velvet: OStimGTA is asked to begin with {name}");
            (n.step, n.since_ms) = (Step::Asked, now_ms);
            false
        }
        None => {
            tracing::warn!("velvet: OStimGTA does not take the request");
            say("OStimGTA could not begin here");
            true
        }
    }
}