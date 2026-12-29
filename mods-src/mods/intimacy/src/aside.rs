//! What is done in the game around OStimGTA: while it is in use the game shows no prompts, and
//! after a scene of it nobody stays under the ground.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bbc_mods::ostim;

use crate::math::Vec3;
use crate::rva;

/// So long after it is closed the prompts come back: its menu closes for a moment before a scene.
const HIDE_MS: u64 = 600;
/// So long after a scene it is looked after those who were in it.
const CARE_MS: u64 = 3_000;
const LOOK_MS: u64 = 100;
/// So near to the player one belongs to the scene.
const NEAR_M: f32 = 2.5;
const MOST_TRIES: u32 = 6;

struct One {
    ped: usize,
    handle: u32,
    tries: u32,
}

struct Around {
    hides: bool,
    busy_ms: u64,
    scene: bool,
    scene_ms: u64,
    looked_ms: u64,
    near: Vec<One>,
}

static IN_USE: AtomicBool = AtomicBool::new(false);
static AROUND: Mutex<Around> = Mutex::new(Around { hides: false, busy_ms: 0, scene: false, scene_ms: 0, looked_ms: 0, near: Vec::new() });

/// On every script frame, after everything that may show a prompt.
///
/// # Safety
/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now: u64) {
    let busy = ostim::busy();
    if !busy && !IN_USE.load(Ordering::Acquire) {
        return;
    }
    let mut a = AROUND.lock().unwrap_or_else(|e| e.into_inner());
    if busy {
        IN_USE.store(true, Ordering::Release);
        (a.busy_ms, a.hides) = (now, true);
    }
    // SAFETY (of all): as said.
    if a.hides {
        if now.saturating_sub(a.busy_ms) < HIDE_MS {
            unsafe { crate::prompt::hide_every_prompt() };
        } else if unsafe { crate::prompt::show_prompts_again() } {
            a.hides = false;
        }
    }
    let scene = ostim::scene();
    if scene {
        if !a.scene {
            a.near.clear();
        }
        a.scene_ms = now;
    }
    a.scene = scene;
    if now.saturating_sub(a.looked_ms) >= LOOK_MS {
        a.looked_ms = now;
        if scene {
            remember(&mut a.near);
        } else {
            unsafe { lift(&mut a.near) };
        }
    }
    if !scene && now.saturating_sub(a.scene_ms) >= CARE_MS {
        a.near.clear();
        if !a.hides {
            IN_USE.store(false, Ordering::Release);
        }
    }
}

fn remember(near: &mut Vec<One>) {
    let Some(player) = rva::local_player_ped() else { return };
    let Some(at) = rva::entity_world_pos(player) else { return };
    rva::for_each_live_ped(player, |ped, pos, _| {
        if near.len() < 8
            && pos.dist(at) <= NEAR_M
            && let Some(handle) = rva::entity_handle(ped)
            && !near.iter().any(|o| o.handle == handle)
        {
            near.push(One { ped, handle, tries: 0 });
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stands {
    Well,
    Under,
    /// Far below the player, and no floor where the player's is.
    Lost,
}

/// Heights: of the person (in the middle of the body), of the player, and of the floor over or under the person.
fn stands(z: f32, player: f32, floor: Option<f32>) -> Stands {
    match floor {
        Some(floor) if z < floor + 0.35 => Stands::Under,
        None if z < player - 1.3 => Stands::Lost,
        _ => Stands::Well,
    }
}

unsafe fn lift(near: &mut [One]) {
    let Some(player) = rva::local_player_ped() else { return };
    let Some(at) = rva::entity_world_pos(player) else { return };
    for one in near.iter_mut().filter(|o| o.tries < MOST_TRIES) {
        if !rva::is_ped_live(one.ped) || rva::entity_handle(one.ped) != Some(one.handle) || rva::is_ped_dead_or_dying(one.ped) {
            continue;
        }
        let Some(p) = rva::entity_world_pos(one.ped) else { continue };
        // (Whoever is as high as the player needs no closer look.)
        if p.z > at.z - 0.3 || rva::ped_current_vehicle(one.ped).is_some() {
            continue;
        }
        let floor = rva::probe_clear_floor(p.x, p.y, at.z);
        let to = match stands(p.z, at.z, floor.map(|f| f.z)) {
            Stands::Well => continue,
            Stands::Under => floor.map(|f| Vec3::new(p.x, p.y, f.z + 0.95)),
            Stands::Lost => beside(at),
        };
        one.tries += 1;
        let Some(to) = to else {
            tracing::warn!("velvet: somebody is under the ground after the scene, and there is no place to stand");
            continue;
        };
        tracing::info!("velvet: lifted out of the ground after the scene ({:.2} -> {:.2}, player {:.2}, try {})", p.z, to.z, at.z, one.tries);
        // SAFETY: on the script thread, as said.
        unsafe { rva::set_entity_coords_detached_locked(one.ped, to, rva::entity_yaw(one.ped)) };
    }
}

fn beside(at: Vec3) -> Option<Vec3> {
    (0..8).find_map(|i| {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        rva::probe_floor_stand_pos(at.x + 0.9 * cos, at.y + 0.9 * sin, at.z)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_who_is_under_the_floor_is_lifted() {
        // Standing, sitting on the ground, on a slope.
        assert_eq!(stands(10.95, 11.0, Some(10.0)), Stands::Well);
        assert_eq!(stands(10.45, 11.0, Some(10.0)), Stands::Well);
        assert_eq!(stands(10.2, 11.0, Some(9.3)), Stands::Well);
        // Half in the ground, and fallen through it.
        assert_eq!(stands(10.2, 11.0, Some(10.0)), Stands::Under);
        assert_eq!(stands(-40.0, 11.0, Some(10.0)), Stands::Under);
        assert_eq!((stands(9.0, 11.0, None), stands(10.5, 11.0, None)), (Stands::Lost, Stands::Well));
    }
}