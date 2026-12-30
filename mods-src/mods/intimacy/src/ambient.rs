use crate::math::Vec3;
use crate::rva::{
    ActiveProtagonist, entity_handle, for_each_live_ped, get_interior_at_coords,
    is_ped_dead_or_dying, ped_current_vehicle,
};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

mod guard;

static ENABLED: AtomicBool = AtomicBool::new(false);

// Renewed only while the same live actor remains eligible. Let these expire
// instead of resetting the NPC's entire task tree when the interaction ends.
pub(super) const COMMAND_MS: i32 = 2_000;

/// So near somebody comes who wants to talk: as near as those who dance along.
pub(super) const CLOSE_M: f32 = 1.5;

/// Somebody was drawn by a dance in the street: he may come although the switch is off.
static BY_DANCE: AtomicBool = AtomicBool::new(false);

pub(super) fn set_by_dance(on: bool) {
    BY_DANCE.store(on, Ordering::Relaxed);
}

/// Also while nobody would come: the log then tells when a mission begins and ends.
pub(super) fn watch(now: u64) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if now >= NEXT.load(Ordering::Relaxed) {
        NEXT.store(now + 1_000, Ordering::Relaxed);
        guard::free_roam();
    }
}

/// No mission goes on. False too while nobody can tell.
pub fn in_free_roam() -> bool {
    guard::free_roam()
}

pub(super) fn allowed() -> bool {
    (enabled() || BY_DANCE.load(Ordering::Relaxed)) && guard::free_roam()
}

fn same_unowned_actor(
    handle: u32,
    mut current: impl FnMut() -> Option<u32>,
    unowned: impl FnOnce() -> bool,
) -> bool {
    handle != 0 && current() == Some(handle) && unowned() && current() == Some(handle)
}

/// No mission and no script has a hold on them. Script thread, with the native lock held.
pub(super) unsafe fn unowned_locked(ped: usize) -> bool {
    unsafe { guard::unowned_locked(ped) }
}

/// Only the script pump may run the two entity queries. Recheck the generation
/// both before and after resolving the entity reference.
pub(super) unsafe fn eligible_locked(who: ActiveProtagonist, ped: usize, handle: u32) -> bool {
    if !allowed() || !crate::is_enabled() || crate::rva::active_protagonist() != Some(who) {
        return false;
    }
    let Some(player) = crate::rva::local_player_ped() else {
        return false;
    };
    player != ped
        && crate::rva::is_ped_live(player)
        && !is_ped_dead_or_dying(player)
        && ped_current_vehicle(player).is_none()
        && !crate::rva::is_cellphone_active()
        && crate::bootycall::active_companion_ped().is_none()
        && same_unowned_actor(
            handle,
            || {
                crate::rva::is_ped_live(ped)
                    .then(|| entity_handle(ped))
                    .flatten()
            },
            || {
                !is_ped_dead_or_dying(ped)
                    && ped_current_vehicle(ped).is_none()
                    && crate::flirt::is_flirt_target(who, ped)
                    && unsafe { guard::unowned_locked(ped) }
            },
        )
}

pub(super) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(super) fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    tracing::info!("intimacy/ambient: automatic offers enabled={on}");
}

pub(super) struct Candidate {
    pub ped: usize,
    pub handle: u32,
    pub pos: Vec3,
    pub club: Option<&'static str>,
}

/// So near two people stay who belong together. (Not asked in a club, where all stand close.)
const TOGETHER_M: f32 = 2.5;
/// Between two looks at the people around, and how old a look may be.
const LOOK_MS: u64 = 1_200;
const LOOK_OLD_MS: u64 = 5_000;
const LOOK_M: f32 = 22.0;

type People = Vec<(u32, Vec3)>;

/// Who stood where around the player, twice: whoever is beside the same person both times is with them,
/// and not alone. Two who only pass each other are apart by then.
struct Crowd {
    before: (u64, People),
    last: (u64, People),
}

impl Crowd {
    const fn new() -> Self {
        Self { before: (0, Vec::new()), last: (0, Vec::new()) }
    }

    fn look(&mut self, now: u64, people: impl FnOnce() -> People) {
        if self.last.0 != 0 && now.saturating_sub(self.last.0) < LOOK_MS {
            return;
        }
        self.before = std::mem::replace(&mut self.last, (now, people()));
    }

    fn accompanied(&self, now: u64, people: &People, who: u32, within: f32) -> bool {
        let beside = |all: &People| -> Vec<u32> {
            let Some(&(_, at)) = all.iter().find(|p| p.0 == who) else { return Vec::new() };
            all.iter().filter(|p| p.0 != who && p.1.dist_2d(at) <= within && (p.1.z - at.z).abs() < 1.5).map(|p| p.0).collect()
        };
        let here = beside(people);
        if here.is_empty() {
            return false;
        }
        let earlier = [&self.last, &self.before].into_iter().find(|(at, all)| {
            *at != 0 && (LOOK_MS / 2..=LOOK_OLD_MS).contains(&now.saturating_sub(*at)) && all.iter().any(|p| p.0 == who)
        });
        match earlier {
            Some((_, all)) => beside(all).iter().any(|h| here.contains(h)),
            // (Not seen before: somebody beside them is enough.)
            None => true,
        }
    }
}

fn people_around(player: usize, pos: Vec3) -> People {
    let mut all = Vec::new();
    for_each_live_ped(player, |ped, at, _| {
        if pos.dist_2d(at) <= LOOK_M
            && (crate::rva::is_ped_female_human(ped) || crate::rva::is_ped_male_human(ped))
            && !is_ped_dead_or_dying(ped)
            && let Some(handle) = entity_handle(ped)
        {
            all.push((handle, at));
        }
    });
    all
}

pub(super) struct Schedule {
    next_ms: u64,
    crowd: Crowd,
    rolls: u64,
    // Skip protected candidates on subsequent automatic scans without
    // changing the player's manual interaction cooldowns.
    skipped: crate::flirt::CooldownList,
}

/// How likely it is that somebody comes within a minute, in percent.
pub(super) const CHANCE_MIN: i32 = 10;
pub(super) const CHANCE_MAX: i32 = 75;
const CHANCE_DEFAULT: i32 = 25;
static CHANCE: AtomicI32 = AtomicI32::new(CHANCE_DEFAULT);

pub(super) fn chance() -> i32 {
    CHANCE.load(Ordering::Relaxed)
}

pub(super) fn set_chance(pct: i32) {
    CHANCE.store(pct.clamp(CHANCE_MIN, CHANCE_MAX), Ordering::Relaxed);
}

/// Time between two rolls.
const ROLL_MS: u64 = 1_500;

/// Whether anybody would come to the player here at all.
fn comes_here(player: ActiveProtagonist, in_club: bool, outdoors: bool) -> bool {
    in_club || (player == ActiveProtagonist::Lucia && outdoors)
}

/// The chance of one roll, in 1/10000, so that those of a minute together make `pct` percent.
fn chance_of_a_roll(pct: i32) -> u32 {
    let rolls = 60_000.0 / ROLL_MS as f64;
    ((1.0 - (1.0 - f64::from(pct) / 100.0).powf(1.0 / rolls)) * 10_000.0).round() as u32
}

pub(super) fn walk_target(
    player: Vec3,
    npc: Vec3,
    floor_at: impl Fn(f32, f32, f32) -> Option<Vec3>,
) -> Option<(Vec3, f32)> {
    let dist = player.dist_2d(npc);
    if !dist.is_finite() || dist < 0.05 || !player.z.is_finite() {
        return None;
    }
    let dir = npc.sub(player).scale(1.0 / dist);
    // The street ray can hit a low club ceiling. Check headroom and stay near the player's feet.
    for offset in [CLOSE_M, 1.0, 0.0] {
        let point = player.add(dir.scale(offset));
        if let Some(hit) = floor_at(point.x, point.y, player.z)
            && (0.45..=1.45).contains(&(player.z - hit.z))
        {
            return Some((hit, dir.x.atan2(-dir.y)));
        }
    }
    None
}

impl Schedule {
    pub const fn new() -> Self {
        Self {
            next_ms: 0,
            crowd: Crowd::new(),
            rolls: 0,
            skipped: crate::flirt::CooldownList::new(),
        }
    }

    fn due(&mut self, now: u64) -> bool {
        if self.next_ms == 0 {
            self.next_ms = now.saturating_add(8_000);
        }
        if now < self.next_ms {
            return false;
        }
        self.next_ms = now.saturating_add(ROLL_MS);
        true
    }

    pub fn defer(&mut self, now: u64, delay: u64) {
        self.next_ms = self.next_ms.max(now.saturating_add(delay));
    }

    pub fn skip(&mut self, handle: u32, now: u64) {
        self.skipped.record(handle, now);
    }

    /// Often, while somebody could come: ind needs to know who belongs together.
    pub fn look_around(&mut self, now: u64, player: usize, pos: Vec3) {
        self.crowd.look(now, || people_around(player, pos));
    }

    pub fn poll(
        &mut self,
        now: u64,
        who: ActiveProtagonist,
        player: usize,
        pos: Vec3,
        cooldowns: &mut crate::flirt::CooldownList,
    ) -> Option<Candidate> {
        if !enabled() || crate::focus::held() {
            return None;
        }
        self.look_around(now, player, pos);
        if !self.due(now) || !guard::free_roam() {
            return None;
        }
        let club = crate::flirt::detect_club_context(pos);
        if !comes_here(who, club.is_some(), get_interior_at_coords(pos) == 0) {
            return None;
        }
        self.rolls = self.rolls.wrapping_add(1);
        let handle = entity_handle(player)?;
        let roll = |salt| crate::flirt::roll_0_99(now, handle, self.rolls ^ salt);
        if roll(0) * 100 + roll(0xA5_0000) >= chance_of_a_roll(chance()) {
            return None;
        }
        self.find(now, who, player, pos, cooldowns)
    }

    /// Somebody on foot near the player who could come, and in the street only who is alone. Never anybody in a vehicle.
    pub fn find(
        &mut self,
        now: u64,
        who: ActiveProtagonist,
        player: usize,
        pos: Vec3,
        cooldowns: &mut crate::flirt::CooldownList,
    ) -> Option<Candidate> {
        if crate::focus::held() || !guard::free_roam() {
            return None;
        }
        let club = crate::flirt::detect_club_context(pos);
        let interior = get_interior_at_coords(pos);
        let (min_dist, max_dz) = match who {
            ActiveProtagonist::Lucia => (4.0, 2.2),
            ActiveProtagonist::Jason => (3.5, 2.0),
        };
        let people = if club.is_some() { Vec::new() } else { people_around(player, pos) };
        let mut best = None;
        let mut best_score = f32::INFINITY;
        for_each_live_ped(player, |ped, target, _| {
            let distance = pos.dist_2d(target);
            let score = (distance - 9.0).abs();
            if !(min_dist..=18.0).contains(&distance)
                || (pos.z - target.z).abs() > max_dz
                || score >= best_score
                || is_ped_dead_or_dying(ped)
                || ped_current_vehicle(ped).is_some()
                || !crate::flirt::is_flirt_target(who, ped)
            {
                return;
            }
            let Some(handle) = entity_handle(ped) else {
                return;
            };
            if cooldowns.is_cooled_down(handle, now)
                || self.skipped.is_cooled_down(handle, now)
                || crate::bootycall::is_dismissing_ped(ped, handle)
                || get_interior_at_coords(target) != interior
                || (club.is_none() && self.crowd.accompanied(now, &people, handle, TOGETHER_M))
            {
                return;
            }
            best_score = score;
            best = Some(Candidate {
                ped,
                handle,
                pos: target,
                club,
            });
        });
        best
    }

    // Don't spend the global cooldown on a protected actor.
    pub fn started(&mut self, now: u64, who: ActiveProtagonist) {
        let normal = match who {
            ActiveProtagonist::Jason => 240_000,
            ActiveProtagonist::Lucia => 90_000,
        };
        self.defer(now, normal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ActiveProtagonist::{Jason, Lucia};

    #[test]
    fn replacement_or_missing_actor_never_qualifies() {
        for current in [None, Some(17)] {
            assert!(!same_unowned_actor(42, || current, || unreachable!()));
        }
        let mut ids = [42, 17].into_iter();
        assert!(!same_unowned_actor(42, || ids.next(), || true));
        assert!(!same_unowned_actor(42, || Some(42), || false));
        assert!(same_unowned_actor(42, || Some(42), || true));
    }

    #[test]
    fn normal_cooldowns_start_only_on_confirmed_approach() {
        for (who, delay) in [(Lucia, 90_000), (Jason, 240_000)] {
            let mut schedule = Schedule::new();
            schedule.skip(42, 10);
            assert_eq!(schedule.next_ms, 0);
            schedule.started(1000, who);
            assert!(!schedule.due(1000 + delay - 1));
            assert!(schedule.due(1000 + delay));
        }
    }

    #[test]
    fn only_people_who_are_alone_come() {
        let at = |x: f32, y: f32| Vec3::new(x, y, 0.0);
        // 1 and 2 walk together; 3 and 4 pass each other; 5 stands alone.
        let first = vec![(1, at(0.0, 0.0)), (2, at(1.0, 0.0)), (3, at(10.0, 0.0)), (4, at(10.0, 4.0)), (5, at(-9.0, 0.0))];
        let then = vec![(1, at(0.0, 2.0)), (2, at(1.0, 2.1)), (3, at(10.0, 1.8)), (4, at(10.0, 2.2)), (5, at(-9.0, 0.0)), (6, at(-9.0, 9.0)), (7, at(-8.0, 9.0))];
        let mut crowd = Crowd::new();
        crowd.look(1_000, || first);
        crowd.look(1_500, || panic!("too soon"));
        let with = |who| crowd.accompanied(2_300, &then, who, TOGETHER_M);
        assert!(with(1) && with(2), "a couple");
        assert!(!with(3) && !with(4), "they only pass");
        assert!(!with(5));
        assert!(with(6), "just arrived, and somebody is beside them");
        // An old look says nothing any more.
        assert!(crowd.accompanied(60_000, &then, 3, TOGETHER_M));
    }

    #[test]
    fn automatic_offers_require_explicit_opt_in() {
        assert!(!enabled());
        assert!(!allowed());
    }

    #[test]
    fn club_walk_rejects_overhead_hits_and_missing_floors() {
        let player = Vec3::new(-674.8, 473.1, 3.67);
        let npc = Vec3::new(-680.3, 468.6, 3.7);
        for z in [5.9, 3.65, 0.0, f32::NAN] {
            assert!(walk_target(player, npc, |x, y, _| Some(Vec3::new(x, y, z))).is_none());
        }
        assert!(walk_target(player, npc, |_, _, _| None).is_none());
        assert!(walk_target(player, player, |_, _, _| unreachable!()).is_none());
    }

    #[test]
    fn club_walk_uses_nearest_clear_alternative_and_faces_player() {
        let player = Vec3::new(0.0, 0.0, 3.67);
        let npc = Vec3::new(7.2, 0.0, 3.7);
        for limit in [CLOSE_M, 1.0, 0.0] {
            let (goal, yaw) = walk_target(player, npc, |x, y, z| {
                assert_eq!(z, player.z);
                (x <= limit + 0.001).then_some(Vec3::new(x, y, 2.72))
            })
            .unwrap();
            assert!(goal.dist(Vec3::new(limit, 0.0, 2.72)) < 0.001);
            assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 0.001);
        }
    }

    #[test]
    fn only_lucia_gets_street_offers_and_private_interiors_are_excluded() {
        for who in [Jason, Lucia] {
            assert!(!comes_here(who, false, false) && comes_here(who, true, false));
        }
        assert!(!comes_here(Jason, false, true) && comes_here(Lucia, false, true));
        // A minute of rolls makes the chosen chance.
        for pct in [CHANCE_MIN, CHANCE_DEFAULT, CHANCE_MAX] {
            let none = (1.0 - f64::from(chance_of_a_roll(pct)) / 10_000.0).powi(40);
            assert!((100.0 * (1.0 - none) - f64::from(pct)).abs() < 1.0, "{pct}");
        }
    }

    #[test]
    fn approach_timing_has_a_grace_period_and_never_shortens_a_cooldown() {
        let mut schedule = Schedule::new();
        assert!(!schedule.due(500));
        assert!(!schedule.due(8_499));
        assert!(schedule.due(8_500));
        assert!(!schedule.due(9_999));
        assert!(schedule.due(10_000));
        schedule.defer(10_000, 90_000);
        schedule.defer(15_000, 45_000);
        assert!(!schedule.due(99_999));
        assert!(schedule.due(100_000));
    }
}
