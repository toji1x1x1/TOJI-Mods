//! People who dance with the player look at them: after the game has posed a body, its neck and
//! head turn a little further. Only a few bodies at a time, and nothing at all while nobody dances.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use super::{SKEL_HEAD_TAG, get_bone_parent, read_live_ped_basis, rebuild_object_matrices_range};
use crate::math::{Quat, Vec3, joaat32};
use crate::rva::{bone_index_from_tag, entity_skeleton, is_valid_ptr, rd};

const MOST: usize = 8;
/// 40 degrees.
pub(crate) const MAX_YAW: f32 = 0.70;
const MAX_PITCH: f32 = 0.38;
/// Whoever has the player beside or behind them looks where the dance looks: no twisted necks.
const BEHIND: f32 = 1.4;
const NECK_PART: f32 = 0.4;

#[derive(Clone, Copy)]
struct Gaze {
    ped: usize,
    target: Vec3,
    told: Option<Instant>,
    posed: Option<Instant>,
    yaw: f32,
    pitch: f32,
}

const NOBODY: Gaze = Gaze { ped: 0, target: Vec3::ZERO, told: None, posed: None, yaw: 0.0, pitch: 0.0 };
static SKELS: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
static GAZES: [Mutex<Gaze>; MOST] = [const { Mutex::new(NOBODY) }; MOST];
static ANY: AtomicBool = AtomicBool::new(false);

pub(crate) fn any() -> bool {
    ANY.load(Ordering::Acquire)
}

/// `ped` looks at `target` now; said again and again as long as it is so.
pub(crate) fn watch(ped: usize, target: Vec3) {
    let Some(skel) = entity_skeleton(ped) else { return };
    let mut free = None;
    for (i, gaze) in GAZES.iter().enumerate() {
        let Ok(mut g) = gaze.lock() else { continue };
        if g.ped == ped {
            (g.target, g.told) = (target, Some(Instant::now()));
            SKELS[i].store(skel, Ordering::Release);
            return;
        }
        if g.ped == 0 && free.is_none() {
            free = Some(i);
        }
    }
    if let Some(i) = free
        && let Ok(mut g) = GAZES[i].lock()
    {
        *g = Gaze { ped, target, told: Some(Instant::now()), ..NOBODY };
        SKELS[i].store(skel, Ordering::Release);
        ANY.store(true, Ordering::Release);
    }
}

/// Forgets whoever has looked away again.
pub(crate) fn tidy() {
    if !any() {
        return;
    }
    let mut left = false;
    for (gaze, skel) in GAZES.iter().zip(&SKELS) {
        let Ok(mut g) = gaze.lock() else { continue };
        if g.ped != 0 && g.told.is_none_or(|t| t.elapsed().as_millis() > 1_800) {
            skel.store(0, Ordering::Release);
            *g = NOBODY;
        }
        left |= g.ped != 0;
    }
    ANY.store(left, Ordering::Release);
}

/// How far a head that faces `fwd` has to turn (left, up) to face `to`.
fn angles(fwd: Vec3, to: Vec3) -> (f32, f32) {
    let (fwd, to) = (fwd.normalize(), to.normalize());
    if fwd.x.hypot(fwd.y) < 0.25 || to.x.hypot(to.y) < 0.25 {
        return (0.0, 0.0);
    }
    let pi = std::f32::consts::PI;
    let yaw = (to.y.atan2(to.x) - fwd.y.atan2(fwd.x) + pi).rem_euclid(2.0 * pi) - pi;
    if yaw.abs() > BEHIND {
        return (0.0, 0.0);
    }
    let pitch = to.z.clamp(-1.0, 1.0).asin() - fwd.z.clamp(-1.0, 1.0).asin();
    (yaw.clamp(-MAX_YAW, MAX_YAW), pitch.clamp(-MAX_PITCH, MAX_PITCH))
}

fn turned(fwd: Vec3, yaw: f32, pitch: f32) -> Quat {
    let up = Vec3::new(0.0, 0.0, 1.0);
    let right = fwd.cross(up).normalize();
    Quat::from_axis_angle(up, yaw).mul(Quat::from_axis_angle(right, pitch)).normalize()
}

/// After the game has posed `skel`, on whichever thread does it.
pub(super) fn after_pose(skel: usize) {
    if !any() || skel == 0 {
        return;
    }
    let Some(i) = SKELS.iter().position(|s| s.load(Ordering::Acquire) == skel) else { return };
    let Ok(mut g) = GAZES[i].lock() else { return };
    if g.ped != 0 && entity_skeleton(g.ped) == Some(skel) {
        let _ = unsafe { pose(&mut g, skel) };
    }
}

unsafe fn pose(g: &mut Gaze, skel: usize) -> Option<()> {
    unsafe {
        let head = bone_index_from_tag(skel, SKEL_HEAD_TAG)?;
        let neck = bone_index_from_tag(skel, joaat32("SKEL_Neck0"))?;
        let buf = rd::<usize>(skel).filter(|&p| is_valid_ptr(p))?;
        let (part0, total, slots) = (rd::<i32>(skel + 0x1D0)?, rd::<i32>(skel + 0x1D4)?, rd::<i32>(skel + 0x1D8)?);
        if slots <= 0 || neck >= head || head >= part0 || part0 > total {
            return None;
        }
        let n = slots as usize;
        let slot = |bone: i32| {
            let s = (0..total).contains(&bone).then(|| rd::<i16>(buf + n * 0x60 + 0x30 + bone as usize * 2)).flatten()?;
            (0..slots).contains(&i32::from(s)).then_some(s as usize)
        };
        let local = |s: usize| buf + s * 0x30;
        let object = |s: usize| buf + n * 0x30 + 0x30 + s * 0x30;
        let quat = |at: usize| {
            let q = rd::<[f32; 4]>(at)?;
            let len: f32 = q.iter().map(|v| v * v).sum();
            (0.5..2.0).contains(&len).then(|| Quat::new(q[0], q[1], q[2], q[3]).normalize())
        };
        let parents = rd::<usize>(skel + 0x18)
            .filter(|&p| is_valid_ptr(p))
            .and_then(|p| rd::<usize>(p + 0x40))
            .filter(|&p| is_valid_ptr(p))?;
        let extra = rd::<usize>(skel + 0x198).unwrap_or(0);
        let above = |bone: i32| slot(get_bone_parent(bone, part0, parents, extra));

        let (head_slot, neck_slot) = (slot(head)?, slot(neck)?);
        let (over_neck, over_head) = (above(neck)?, above(head)?);
        let (head_q, neck_q) = (quat(object(head_slot))?, quat(object(neck_slot))?);
        let over_neck_q = quat(object(over_neck))?;
        let at = rd::<[f32; 3]>(object(head_slot) + 0x10)?;
        let (_, _, _, pos, turn) = read_live_ped_basis(g.ped)?;

        let fwd = head_q.rotate_vec(Vec3::new(0.0, 1.0, 0.0));
        let to = turn.conj().rotate_vec(g.target.sub(pos)).sub(Vec3::new(at[0], at[1], at[2]));
        let looks = g.told.is_some_and(|t| t.elapsed().as_millis() < 300) && (0.3..6.0).contains(&to.len_sq().sqrt());
        let (yaw, pitch) = if looks { angles(fwd, to) } else { (0.0, 0.0) };
        let now = Instant::now();
        let dt = g.posed.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
        let near = 1.0 - (-4.5 * dt).exp();
        g.yaw += (yaw - g.yaw) * near;
        g.pitch += (pitch - g.pitch) * near;
        if !(g.yaw.is_finite() && g.pitch.is_finite()) {
            (g.yaw, g.pitch) = (0.0, 0.0);
        }
        if (g.yaw.abs() + g.pitch.abs() < 0.004) || fwd.x.hypot(fwd.y) < 0.1 {
            return None;
        }

        let all = turned(fwd, g.yaw, g.pitch);
        let write = |s: usize, q: Quat| std::ptr::write_unaligned(local(s) as *mut [f32; 4], [q.x, q.y, q.z, q.w]);
        let part = Quat::IDENTITY.slerp(all, NECK_PART);
        write(neck_slot, over_neck_q.conj().mul(part.mul(neck_q)).normalize());
        let _ = rebuild_object_matrices_range(skel, neck, head);
        // The head makes up for what the neck has not turned.
        if let Some(over) = quat(object(over_head)) {
            write(head_slot, over.conj().mul(all.mul(head_q)).normalize());
        }
        // Face, hair and jewellery follow.
        let _ = rebuild_object_matrices_range(skel, head, part0);
        let _ = rebuild_object_matrices_range(skel, part0, total);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_turns_to_the_player_within_its_limits() {
        let fwd = Vec3::new(0.0, 1.0, 0.0);
        for to in [Vec3::new(-0.5, 1.0, 0.1), Vec3::new(0.6, 1.0, -0.2), Vec3::new(0.0, 1.0, 0.3)] {
            let (yaw, pitch) = angles(fwd, to);
            assert!(turned(fwd, yaw, pitch).rotate_vec(fwd).dist(to.normalize()) < 0.02, "{to:?}");
        }
        // Left is more, and no further than a neck goes.
        assert_eq!(angles(fwd, Vec3::new(-1.0, 0.4, 0.0)).0, MAX_YAW);
        assert_eq!(angles(fwd, Vec3::new(1.0, 0.4, 0.0)).0, -MAX_YAW);
        // Back to the player: nothing is twisted.
        assert_eq!(angles(fwd, Vec3::new(0.1, -1.0, 0.0)), (0.0, 0.0));
        assert_eq!(angles(fwd, Vec3::new(1.0, 0.0, 0.0)), (0.0, 0.0));
        assert_eq!(angles(Vec3::new(0.0, 0.0, 1.0), fwd), (0.0, 0.0));
    }

    #[test]
    fn nobody_is_touched_while_nobody_dances() {
        assert!(!any());
        after_pose(0x1234);
        tidy();
        assert!(!any());
    }
}