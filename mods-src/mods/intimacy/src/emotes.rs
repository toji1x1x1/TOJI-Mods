//! What the rest of the game does while the player performs an emote of Lucia Emotes: the wheel
//! brings the camera closer, people in a nightclub join in, and by the road a client may stop.
//! Everything here rests as long as no emote plays.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use bbc_mods::natives;

use crate::flirt::{detect_club_context, roll_0_99};
use crate::math::{Vec3, joaat32};
use crate::skeleton::gaze;
use crate::rva::{
    set_entity_coords_locked,
    DEFAULT_NAVMESH_FINAL_HEADING, WORLD_PROBE_FLAGS_MAP_AND_PROPS, clear_ped_tasks_real_locked, does_anim_dict_exist_locked,
    entity_bone_world_pos, entity_handle, entity_to_ref16_locked, entity_world_pos, entity_yaw, for_each_live_ped,
    has_anim_dict_loaded_locked, has_current_script_handler_locked, is_jason_ped, is_lucia_ped, is_mandy_ped, is_ped_dead_or_dying,
    is_ped_female_human, is_ped_live, is_ped_male_human, local_player_ped, ped_current_vehicle, probe_world_ray,
    request_anim_dict_locked, stop_anim_task_locked, task_follow_nav_mesh_to_coord_locked, task_scripted_anim_locked,
    task_turn_ped_to_face_entity_locked, task_wander_standard_locked,
};

/// Slots of the emote wheel (`lucia-emotes`, `catalog.rs`).
const TWERK: usize = 0;
const DANCE: usize = 1;
const STRIP: usize = 2;

static SOURCE: OnceLock<fn() -> Option<usize>> = OnceLock::new();
static CHOOSING: OnceLock<fn() -> bool> = OnceLock::new();

/// Lucia Emotes is in the same DLL and tells which slot of its wheel plays.
pub fn connect(playing: fn() -> Option<usize>, choosing: fn() -> bool) {
    let _ = (SOURCE.set(playing), CHOOSING.set(choosing));
}

/// Whether the wheel of emotes is open: the mouse is its own then.
pub(crate) fn choosing() -> bool {
    CHOOSING.get().is_some_and(|f| f())
}

pub(crate) fn playing() -> Option<usize> {
    SOURCE.get().and_then(|f| f())
}

/// How well this emote draws clients by the road, in percent of the street twerk.
fn pull_of(slot: usize) -> Option<u32> {
    match slot {
        TWERK | STRIP => Some(100),
        DANCE => Some(40),
        _ => None,
    }
}

/// Whether an emote plays that is a dance.
pub(crate) fn dancing() -> bool {
    playing().is_some_and(|slot| slot <= STRIP)
}

pub(crate) fn street_pull() -> Option<u32> {
    playing().and_then(pull_of)
}

// ------------------------------------------------------------------ the camera

/// So close the camera comes.
const CLOSEST_M: f32 = 0.65;
const NOTCH: f32 = 0.11;
/// What the camera looks at, from the hips (0) to the head (1): from afar, and from so near that
/// only the face and the shoulders fit.
const LOOK_AT: (f32, f32) = (0.4, 0.85);

#[derive(Clone, Copy, Debug)]
struct Zoom {
    /// 0: the game's own camera, 1: as close as it goes.
    wanted: f32,
    now: f32,
    focus: Option<Vec3>,
    last: Option<Instant>,
}

static ZOOM: Mutex<Zoom> = Mutex::new(Zoom { wanted: 0.0, now: 0.0, focus: None, last: None });
static ZOOMED: AtomicBool = AtomicBool::new(false);

impl Zoom {
    /// The camera's place and what it looks at, `dt` seconds after the last picture.
    fn step(&mut self, body: Vec3, pos: Vec3, fwd: Vec3, dt: f32) -> Option<(Vec3, Vec3)> {
        let near = |rate: f32| 1.0 - (-rate * dt.clamp(0.0, 0.25)).exp();
        self.now += (self.wanted - self.now) * near(7.0);
        let focus = match self.focus {
            Some(f) if f.dist(body) < 2.0 => f.add(body.sub(f).scale(near(5.0))),
            _ => body,
        };
        self.focus = Some(focus);
        let far = pos.dist(focus);
        // (Seen through the character's own eyes, or something else has the camera.)
        if !(0.9..14.0).contains(&far) {
            return None;
        }
        let w = self.now * self.now * (3.0 - 2.0 * self.now);
        let away = pos.sub(focus).scale(1.0 / far);
        let flat = away.x.hypot(away.y);
        if flat < 0.05 {
            return None;
        }
        let dist = far + (CLOSEST_M.min(far) - far) * w;
        // The closer, the lower: down to the height of the body it looks at.
        let up = away.z.atan2(flat) * (1.0 - 0.85 * w);
        let at_w = Vec3::new(
            focus.x + away.x / flat * up.cos() * dist,
            focus.y + away.y / flat * up.cos() * dist,
            focus.z + up.sin() * dist,
        );
        let looked_at = pos.add(fwd.scale(far));
        Some((at_w, looked_at.add(focus.sub(looked_at).scale(w))))
    }
}

/// The game's own answer to why the player cannot use a weapon now (0: they can).
const WEAPON_BLOCK_RVA: usize = 0x0063_2380;
/// (Behind the entry, which Classic Mode replaces.)
const WEAPON_BLOCK_INSIDE: (usize, [u8; 6]) = (0x23, [0xf6, 0x41, 0x61, 0x04, 0x75, 0x72]);
/// What the area the player stands in forbids: 96 bits, `[CPlayerInfo + 0x1080] + 0x18`. Here: weapons
/// (0x05), violence (0x09), the weapon wheel (0x16) and drawing (0x17).
const AREA_LOCKS_WEAPONS: u32 = 1 << 0x05 | 1 << 0x09 | 1 << 0x16 | 1 << 0x17;
const ASK_EVERY_MS: u64 = 250;
/// A script that forbids weapons for a moment only is not a place: it has to last this long.
const SCRIPT_MS: u64 = 1_000;
/// So long, and so far around, a place stays one while the game names another reason.
const KEEP_MS: u64 = 3_000;
const KEEP_M: f32 = 4.0;

/// Whether the player is in a place without weapons.
#[derive(Clone, Copy, Debug)]
struct Unarmed {
    inside: bool,
    /// Since when a script forbids them (0: none does).
    script_ms: u64,
    /// When and where the place was last sure.
    seen: (u64, Vec3),
    free: u8,
}

impl Unarmed {
    const NONE: Self = Self { inside: false, script_ms: 0, seen: (0, Vec3::ZERO), free: 0 };

    fn hear(&mut self, reason: u32, locked: bool, here: Vec3, now: u64) -> bool {
        let script = matches!(reason, 0x04 | 0x27 | 0x28);
        if !script {
            self.script_ms = 0;
        } else if self.script_ms == 0 {
            self.script_ms = now.max(1);
        }
        self.free = if reason == 0 && !locked { self.free.saturating_add(1) } else { 0 };
        // The area, the venue, the zone, the safe zone. (0x09 is no place: an app like the weapon wheel is open.)
        let place = locked || matches!(reason, 0x14 | 0x15 | 0x26);
        if place || (script && (self.inside || now.saturating_sub(self.script_ms) >= SCRIPT_MS)) {
            self.inside = true;
            self.seen = (now, here);
        } else if reason == 0 {
            // (Twice, so that a single picture in between changes nothing.)
            self.inside &= self.free < 2;
        } else {
            // Seated, falling, drawing: says nothing about the place.
            self.inside &= now.saturating_sub(self.seen.0) < KEEP_MS || here.dist(self.seen.1) < KEEP_M;
        }
        self.inside
    }
}

fn weapon_block(ped: usize) -> Option<u32> {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    let at = crate::rva::base() + WEAPON_BLOCK_RVA;
    let known = *KNOWN.get_or_init(|| {
        let known = crate::rva::check_bytes(at + WEAPON_BLOCK_INSIDE.0, &WEAPON_BLOCK_INSIDE.1);
        if !known {
            tracing::warn!("intimacy[zoom]: the weapon check of the game is another one, no zoom in places without weapons");
        }
        known
    });
    known.then(|| unsafe { std::mem::transmute::<usize, extern "C" fn(usize) -> u32>(at)(ped) })
}

fn area_locks(player: usize) -> Option<[u32; 3]> {
    use crate::rva::{RVA_GET_COMP_33, base, is_valid_ptr, rd};
    let handle = entity_handle(player)?;
    unsafe {
        let info = std::mem::transmute::<usize, extern "C" fn(u32) -> usize>(base() + RVA_GET_COMP_33)(handle);
        let locks = is_valid_ptr(info).then(|| rd::<usize>(info + 0x1080)).flatten().filter(|&p| is_valid_ptr(p))?;
        rd::<[u32; 3]>(locks + 0x18)
    }
}

/// Whether the player is in a place without weapons; `None` while nobody can tell (dead, loading).
/// Asks the game only now and then.
fn unarmed_place(player: usize) -> Option<bool> {
    static ASKED_MS: AtomicU64 = AtomicU64::new(0);
    static PLACE: Mutex<Option<Unarmed>> = Mutex::new(None);
    let now = crate::now_ms();
    let mut place = PLACE.lock().ok()?;
    if now.saturating_sub(ASKED_MS.load(Ordering::Relaxed)) >= ASK_EVERY_MS {
        ASKED_MS.store(now, Ordering::Relaxed);
        let known = (!bbc_mods::free_combat() && is_ped_live(player) && !is_ped_dead_or_dying(player))
            .then(|| Some((weapon_block(player)?, entity_world_pos(player)?)))
            .flatten();
        match known {
            Some((reason, here)) => {
                let locks = area_locks(player).unwrap_or([0; 3]);
                // (No club allows weapons, whatever way it forbids them.)
                let club = detect_club_context(here).is_some();
                place.get_or_insert(Unarmed::NONE).hear(reason, club || locks[0] & AREA_LOCKS_WEAPONS != 0, here, now);
            }
            None => *place = None,
        }
    }
    place.map(|p| p.inside)
}

/// In a place without weapons, with the phone put away.
fn in_unarmed_place(player: usize) -> bool {
    unarmed_place(player) == Some(true) && !crate::rva::is_cellphone_active()
}

/// 0: nobody can tell. 1: weapons are allowed here. 2: they are not.
static PLACE_NOW: AtomicU8 = AtomicU8::new(0);

/// On each frame, for `place_without_weapons`.
pub(crate) fn watch_place() {
    let place = local_player_ped().and_then(unarmed_place);
    PLACE_NOW.store(place.map_or(0, |inside| 1 + u8::from(inside)), Ordering::Release);
}

/// Whether the player is where the game allows no weapons; `None` while nobody can tell.
pub fn place_without_weapons() -> Option<bool> {
    match PLACE_NOW.load(Ordering::Acquire) {
        0 => None,
        n => Some(n == 2),
    }
}

/// The HUD is hidden and the player wants the wheel for the camera then (the tab "Extras" says so on each frame).
static FREE: AtomicBool = AtomicBool::new(false);

pub fn free_zoom(on: bool) {
    FREE.store(on, Ordering::Release);
}

/// Back to the game's own camera, gently.
pub fn end_zoom() {
    if let Ok(mut zoom) = ZOOM.lock() {
        zoom.wanted = 0.0;
    }
}

/// (While aiming, and with the phone in the hand, the camera and the wheel are the game's.)
fn zooms_freely() -> bool {
    const RIGHT_BUTTON: i32 = 0x02;
    FREE.load(Ordering::Acquire) && !toji_ui::real_key(RIGHT_BUTTON) && !crate::rva::is_cellphone_active()
}

/// Whether the wheel is the camera's: during an emote, a dance by the street, as long as a client
/// is there, and on foot wherever the game allows no weapons, or with the HUD hidden if the player
/// wants that. (At the pole and in a scene of
/// OStimGTA there are other cameras.)
pub(crate) fn may_zoom() -> bool {
    use crate::escort::{is_dancing_fast, is_pole_cam_active, with_client_fast};
    playing().is_some()
        || (!is_pole_cam_active()
            && !bbc_mods::ostim::busy()
            && local_player_ped().is_some_and(|p| {
                ped_current_vehicle(p).is_none() && (is_dancing_fast() || with_client_fast() || in_unarmed_place(p) || zooms_freely())
            }))
}
/// Every frame, with `on` from `may_zoom`: `notches` of the wheel (up is more).
pub(crate) fn turn_wheel(on: bool, notches: f32) {
    if !on && !ZOOMED.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut zoom) = ZOOM.lock() else { return };
    zoom.wanted = if on { (zoom.wanted + notches * NOTCH).clamp(0.0, 1.0) } else { 0.0 };
    if zoom.wanted > 0.0 {
        ZOOMED.store(true, Ordering::Release);
    } else if zoom.now < 0.004 {
        *zoom = Zoom { wanted: 0.0, now: 0.0, focus: None, last: None };
        ZOOMED.store(false, Ordering::Release);
    }
}

pub(crate) fn zoomed() -> bool {
    ZOOMED.load(Ordering::Acquire)
}

/// For each picture: where the game's camera at `pos` goes instead, and what it looks at.
pub(crate) fn camera(pos: Vec3, fwd: Vec3) -> Option<(Vec3, Vec3)> {
    let player = local_player_ped()?;
    let root = entity_world_pos(player)?;
    // Between the hips and the head: this way the upper body stays in the picture, and close by the face.
    let hips = entity_bone_world_pos(player, joaat32("SKEL_Pelvis")).unwrap_or(root);
    let head = entity_bone_world_pos(player, joaat32("SKEL_Head")).unwrap_or(Vec3::new(root.x, root.y, root.z + 0.65));
    let mut zoom = ZOOM.lock().ok()?;
    let body = hips.add(head.sub(hips).scale(LOOK_AT.0 + (LOOK_AT.1 - LOOK_AT.0) * zoom.now.clamp(0.0, 1.0)));
    let now = Instant::now();
    let dt = zoom.last.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    let (mut at, look) = zoom.step(body, pos, fwd, dt)?;
    at.z = at.z.max(root.z - 0.70);
    Some((at, look))
}

// ------------------------------------------------------------------ people who dance along

const LOOK_EVERY_MS: u64 = 2_000;
const JOIN_CHANCE_PCT: u32 = 25;
const MOST: usize = 2;
const JOIN_RANGE_M: f32 = 6.0;
const BESIDE_M: f32 = 2.5;
/// Near enough to begin.
const NEAR_M: f32 = 2.75;
/// Nearer than this they do not begin: they step back to their place first.
const TOO_NEAR_M: f32 = 2.2;
/// So much room each of them has.
const APART_M: f32 = 1.2;
/// While they dance they turn to the player and come nearer, as slowly as dancers do.
const TURN_FROM: f32 = 0.35;
const TURN_SPEED: f32 = 1.8;
const GLIDE_FROM_M: f32 = 0.25;
const GLIDE_SPEED: f32 = 0.45;
/// So long they go on after the player has stopped.
const LINGER_MS: u64 = 15_000;
const WALK_MS: u64 = 8_000;
const AGAIN_MS: u64 = 60_000;
/// Each time they have danced so long, one in four has had enough.
const ROUND_MS: u64 = 30_000;
const GO_ON_PCT: u32 = 75;
/// Farther away the player is not with them any more: they stay where they are and look at others.
const WITH_M: f32 = 4.0;
const FOCUS_MS: u64 = 1_500;
const FOCUS_M: (f32, f32) = (0.8, 4.5);
/// They take another dance after 15 to 30 seconds.
const VARY_MS: (u64, u64) = (15_000, 30_000);
/// The end of a dance: slower steps, a moment of standing, and they walk back to where they were.
const CALM_MS: u64 = 3_500;
const STAND_MS: u64 = 1_800;
const HOME_M: f32 = 0.6;
const HOME_TURN_MS: u64 = 2_500;
const HOME_WALK_MS: u64 = 25_000;
/// So near their place there has to be what they were busy with, and so long they have to begin.
const RESUME_M: f32 = 1.8;
const RESUME_MS: u64 = 5_000;
const RESUME_AGAIN_MS: u64 = 2_500;
/// Whoever finds nothing there dances calmly at their place for a while.
const STAY_MS: u64 = 120_000;

const PRIVATE_DANCE: &str = "scripted@non_interactive_events@club@delights@private_dance@dancer_private_dance";

/// A clip: its dictionary and its name.
type Clip = (&'static str, &'static str);

const MALE_DANCES: [Clip; 5] = [
    ("ambient@scenarios@stand@dance@hiphop@med@male_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@med@male_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@techno@med@male_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@low@male_a@average@base", "base"),
    CALM_MALE,
];
const FEMALE_DANCES: [Clip; 4] = [
    ("ambient@scenarios@stand@dance@hiphop@med@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@med@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@low@female_a@average@base", "base"),
    CALM_FEMALE,
];
const CALM_MALE: Clip = ("ambient@scenarios@stand@dance@hiphop@low@male_a@average@base", "base");
const CALM_FEMALE: Clip = ("ambient@scenarios@stand@dance@hiphop@low@female_a@average@base", "base");
/// What women dance most of the time (the same clips as in the wheel of emotes).
const FEMALE_FIRST: [Clip; 11] = [
    ("ambient@scenarios@stand@dance@hiphop@sexy@max@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@hiphop@sexy@high@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@hiphop@sexy@med@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@hiphop@sexy@low@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@sexy@high@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@sexy@handsinair@high@female_a@average@base", "base"),
    ("ambient@scenarios@stand@dance@latin@sexy@low@female_a@average@base", "base"),
    (PRIVATE_DANCE, "flourish_rear_1_1m_1f_ped_00"),
    (PRIVATE_DANCE, "loop_front_1m_1f_ped_00"),
    (PRIVATE_DANCE, "loop_rear_1m_1f_ped_00"),
    ("scripted@businesses@strip_club@delights@cage_dancers@dancer_a", "pose_a_top_down_ped_00"),
];
const FEMALE_FIRST_PCT: u32 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Coming,
    Turning,
    Dancing,
    /// The dance becomes slower.
    Calming,
    /// It ends, and they stand there for a moment.
    Standing,
    /// On the way to where they were before.
    Returning,
    /// They take up again what they were busy with.
    Resuming,
    /// Busy with it: the game has them again.
    Resumed,
    /// There was nothing to take up: they stay at their place.
    Staying,
    /// The game has them again, and they walk around.
    Gone,
}

impl Step {
    /// Still beside the player, or on the way there.
    fn takes_part(self) -> bool {
        matches!(self, Step::Coming | Step::Turning | Step::Dancing | Step::Calming | Step::Standing)
    }
}

/// What a partner sees of the world around them.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    /// From the player, from the place of the dance, and from where they were before.
    away: f32,
    moved: f32,
    from_home: f32,
    /// So far they are turned away from the player, and from how they stood before.
    off: f32,
    off_home: f32,
    /// For how long the player has not danced, or has not been with them.
    quiet: Option<u64>,
}

/// Somebody of the club who dances with the player.
#[derive(Clone, Copy, Debug)]
struct Partner {
    ped: usize,
    handle: u32,
    male: bool,
    /// Where they were before and how they stood there, and whether they were busy with something.
    home: (Vec3, f32),
    was_busy: bool,
    /// Where they dance.
    spot: Vec3,
    /// Since when the player is not with them (0: is), and whom they look at instead.
    apart_ms: u64,
    focus: Option<(usize, u32)>,
    focus_ms: u64,
    /// Turning, gliding, since the last picture, and whether nothing is between them and the player.
    turning: bool,
    gliding: bool,
    moved_ms: u64,
    way_clear: bool,
    /// They ended because the player did, not because they had enough.
    waited: bool,
    asked_again: bool,
    clip: Clip,
    /// The dance that comes next, once the game has loaded it.
    next: Option<Clip>,
    step: Step,
    since_ms: u64,
    checked_ms: u64,
    /// When they think about going, and when they take another dance.
    round_ms: u64,
    vary_ms: u64,
    rolls: u64,
}

struct Party {
    partners: Vec<Partner>,
    looked_ms: u64,
    rolls: u64,
    /// Since when no emote plays.
    quiet_ms: u64,
    /// Whoever danced, or was asked, and until when they are left alone.
    rest: Vec<(u32, u64)>,
}

static PARTY: Mutex<Party> =
    Mutex::new(Party { partners: Vec::new(), looked_ms: 0, rolls: 0, quiet_ms: 0, rest: Vec::new() });
static PARTY_ON: AtomicBool = AtomicBool::new(false);

pub(crate) fn has_script_work() -> bool {
    PARTY_ON.load(Ordering::Acquire) || gaze::any() || playing().is_some_and(|slot| slot <= STRIP)
}
/// Whether this person dances with the player, or is on the way.
pub(crate) fn dances_along(handle: u32) -> bool {
    PARTY_ON.load(Ordering::Acquire) && PARTY.lock().is_ok_and(|party| party.partners.iter().any(|p| p.handle == handle))
}

/// Another part of the mod needs this person now.
pub(crate) fn let_go(ped: usize) {
    crate::friendly::let_go(ped);
    crate::company::let_go(ped);
    crate::seat::let_go(ped);
    if PARTY_ON.load(Ordering::Acquire)
        && let Ok(mut party) = PARTY.lock()
    {
        party.partners.retain(|p| p.ped != ped);
    }
}

/// The heading with which somebody at `from` looks at `to`.
fn yaw_to(from: Vec3, to: Vec3) -> f32 {
    (from.x - to.x).atan2(to.y - from.y)
}

fn off_by(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    d.min(std::f32::consts::TAU - d)
}

/// The next step of a partner, if it is time for one.
/// `stays`: whether they go on when they think about it. `busy`: whether the game has given them
/// something to do again.
fn next_step(p: &Partner, now: u64, s: Seen, stays: impl Fn() -> bool, busy: impl Fn() -> bool) -> Option<Step> {
    let spent = now.saturating_sub(p.since_ms);
    let apart = s.away > WITH_M;
    match p.step {
        Step::Gone | Step::Resumed => None,
        // The player goes on after all.
        Step::Calming if p.waited && s.quiet.is_none() => Some(Step::Dancing),
        Step::Calming => (spent >= CALM_MS).then_some(Step::Standing),
        Step::Standing => (spent >= STAND_MS).then_some(Step::Returning),
        Step::Returning if s.from_home <= HOME_M && (s.off_home < 0.35 || spent >= HOME_TURN_MS) => Some(Step::Resuming),
        Step::Returning => (spent >= HOME_WALK_MS).then_some(Step::Gone),
        Step::Resuming if spent >= 800 && busy() => Some(Step::Resumed),
        Step::Resuming => (spent >= RESUME_MS).then_some(Step::Staying),
        // (Something else of the game has taken them along.)
        Step::Staying if s.from_home > 2.0 => Some(Step::Resumed),
        Step::Staying => (spent >= STAY_MS).then_some(Step::Gone),
        // (Nobody dances yet: nothing to end slowly.)
        Step::Coming if s.away > 9.0 || s.quiet.is_some_and(|q| q >= 1_500) => Some(Step::Returning),
        Step::Coming if (TOO_NEAR_M..=NEAR_M).contains(&s.away) || s.moved <= 0.30 => Some(Step::Turning),
        Step::Coming if spent >= WALK_MS => Some(if s.away <= WITH_M { Step::Turning } else { Step::Returning }),
        Step::Coming => None,
        // Something else of the game made them walk: they go back, and are not called again and again.
        _ if s.moved > 1.3 => Some(Step::Returning),
        _ if s.quiet.is_some_and(|q| q >= LINGER_MS) => Some(Step::Calming),
        Step::Turning if apart || (s.off < 0.30 && spent >= 300) || spent >= 1_600 => Some(Step::Dancing),
        Step::Turning => None,
        Step::Dancing if now >= p.round_ms && !stays() => Some(Step::Calming),
        Step::Dancing => None,
    }
}

/// A dancer at `pos` who faces `yaw`, `dt` seconds later: turned to the player and nearer, unless
/// somebody of `others` is there. None: they stay as they are.
#[allow(clippy::too_many_arguments)]
fn nearer(pos: Vec3, yaw: f32, here: Vec3, others: &[Vec3], dt: f32, turning: &mut bool, gliding: &mut bool) -> Option<(Vec3, f32)> {
    let pi = std::f32::consts::PI;
    let off = (yaw_to(pos, here) - yaw + pi).rem_euclid(2.0 * pi) - pi;
    *turning = off.abs() > if *turning { 0.06 } else { TURN_FROM };
    let far = pos.dist_2d(here);
    *gliding = far > BESIDE_M + if *gliding { 0.04 } else { GLIDE_FROM_M };
    let (mut at, mut to) = (pos, yaw);
    if *turning {
        to = yaw + off.clamp(-TURN_SPEED * dt, TURN_SPEED * dt);
        to = (to + pi).rem_euclid(2.0 * pi) - pi;
    }
    if *gliding {
        let by = (GLIDE_SPEED * dt).min(far - BESIDE_M) / far;
        let next = Vec3::new(pos.x + (here.x - pos.x) * by, pos.y + (here.y - pos.y) * by, pos.z);
        // (Somebody stands there: only away from them.)
        if others.iter().all(|o| o.dist_2d(next) >= APART_M - 0.05 || o.dist_2d(next) > o.dist_2d(pos)) {
            at = next;
        } else {
            *gliding = false;
        }
    }
    (*turning || *gliding).then_some((at, to))
}

/// Whether somebody at `pos` who faces `yaw` can look at `at` without turning around.
pub(crate) fn in_view(pos: Vec3, yaw: f32, at: Vec3) -> bool {
    (FOCUS_M.0..=FOCUS_M.1).contains(&pos.dist_2d(at)) && (at.z - pos.z).abs() < 1.0 && off_by(yaw, yaw_to(pos, at)) <= gaze::MAX_YAW
}

/// Whose face this partner looks at now: the player's, or once the player has walked away that of
/// somebody else in front of them.
fn face_for(p: &mut Partner, player: usize, now: u64) -> Option<Vec3> {
    let head = |ped: usize| entity_bone_world_pos(ped, joaat32("SKEL_Head"));
    if p.apart_ms == 0 {
        p.focus = None;
        return head(player);
    }
    let (pos, yaw) = (entity_world_pos(p.ped)?, entity_yaw(p.ped));
    let good = |ped: usize| is_ped_live(ped) && !is_ped_dead_or_dying(ped) && entity_world_pos(ped).is_some_and(|at| in_view(pos, yaw, at));
    if let Some((ped, handle)) = p.focus
        && entity_handle(ped) == Some(handle)
        && good(ped)
    {
        return head(ped);
    }
    if p.focus.take().is_none() && now.saturating_sub(p.focus_ms) < FOCUS_MS {
        return None;
    }
    p.focus_ms = now;
    let mut nearest: Option<(f32, usize)> = None;
    for_each_live_ped(player, |ped, at, _| {
        let far = at.dist_2d(pos);
        if ped != p.ped && ped != player && in_view(pos, yaw, at) && nearest.is_none_or(|n| far < n.0) {
            nearest = Some((far, ped));
        }
    });
    let (far, ped) = nearest.filter(|n| good(n.1))?;
    p.focus = entity_handle(ped).map(|h| (ped, h));
    tracing::info!("intimacy[emote]: the player has gone, the partner looks at somebody else ({far:.1} m)");
    head(ped)
}
/// Another dance than `last`.
fn pick(male: bool, last: Option<Clip>, now: u64, handle: u32, rolls: u64) -> Clip {
    let first = !male && roll_0_99(now, handle, rolls ^ 0x51) < FEMALE_FIRST_PCT;
    let all: &[Clip] = if male { &MALE_DANCES } else if first { &FEMALE_FIRST } else { &FEMALE_DANCES };
    let i = roll_0_99(now, handle, rolls ^ 0xA7) as usize % all.len();
    if Some(all[i]) == last { all[(i + 1) % all.len()] } else { all[i] }
}

fn vary_after(now: u64, handle: u32, rolls: u64) -> u64 {
    now + VARY_MS.0 + (VARY_MS.1 - VARY_MS.0) * u64::from(roll_0_99(now, handle, rolls ^ 0x1D)) / 99
}

/// A place beside the player for somebody who comes from `from`, away from the others.
fn free_spot(here: Vec3, from: Vec3, taken: &[Vec3], clear: impl Fn(Vec3) -> bool) -> Option<Vec3> {
    let angle = (from.y - here.y).atan2(from.x - here.x);
    (0..29).find_map(|i| {
        // To the left and to the right by turns, farther and farther around.
        let by = 0.22 * ((i + 1) / 2) as f32 * if i % 2 == 0 { 1.0 } else { -1.0 };
        let (sin, cos) = (angle + by).sin_cos();
        let at = Vec3::new(here.x + cos * BESIDE_M, here.y + sin * BESIDE_M, from.z);
        (taken.iter().all(|t| t.dist_2d(at) >= APART_M) && clear(at)).then_some(at)
    })
}
/// Script thread under `RVA_NATIVES_LOCK`.
unsafe fn may_join(player: usize, here: Vec3, ped: usize, pos: Vec3) -> bool {
    let far = pos.dist_2d(here);
    if !(0.8..=JOIN_RANGE_M).contains(&far)
        || (pos.z - here.z).abs() > 0.6
        || ped == player
        || !(is_ped_male_human(ped) || is_ped_female_human(ped))
        || is_lucia_ped(ped) || is_jason_ped(ped) || is_mandy_ped(ped)
        || crate::rva::is_in_uniform(ped)
        || is_ped_dead_or_dying(ped)
        || ped_current_vehicle(ped).is_some()
        || crate::undress::is_ped_pos_locked(ped)
    {
        return false;
    }
    // Whoever sits stays seated.
    let standing = entity_bone_world_pos(ped, joaat32("SKEL_Head"))
        .zip(entity_bone_world_pos(ped, joaat32("SKEL_L_Foot")))
        .is_some_and(|(head, foot)| head.z - foot.z > 1.25);
    // Knee-high: whoever stands behind a bar or on the other side of a sofa does not come.
    let low = |v: Vec3| Vec3::new(v.x, v.y, v.z - 0.45);
    standing && probe_world_ray(low(pos), low(here), WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none() && !unsafe { fights(ped) }
}

pub(crate) unsafe fn fights(ped: usize) -> bool {
    unsafe {
        entity_to_ref16_locked(ped).is_none_or(|r| {
            natives::in_combat_with(r.0, [0, 0]) || natives::in_melee(r.0) || natives::fleeing(r.0)
        })
    }
}

/// Script thread under `RVA_NATIVES_LOCK`.
unsafe fn dance(ped: usize, (dict, clip): Clip, blend: f32) -> bool {
    let hash = joaat32(dict);
    unsafe {
        if !has_anim_dict_loaded_locked(hash) {
            if does_anim_dict_exist_locked(hash) {
                request_anim_dict_locked(hash);
            }
            return false;
        }
        task_scripted_anim_locked(ped, hash, joaat32(clip), -1, 1, 0, blend, 0.9).is_some()
    }
}
/// Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn pump(now: u64) {
    let slot = playing().filter(|&s| s <= STRIP);
    gaze::tidy();
    let Ok(mut party) = PARTY.lock() else { return };
    let party = &mut *party;
    if bbc_mods::ostim::scene() {
        // Whoever danced may be needed there: only the clip ends.
        if unsafe { has_current_script_handler_locked() } {
            for p in party.partners.drain(..).filter(|p| is_ped_live(p.ped) && entity_handle(p.ped) == Some(p.handle)) {
                unsafe { stop_anim_task_locked(p.ped, joaat32(p.clip.0), joaat32(p.clip.1), -0.9) };
            }
            PARTY_ON.store(false, Ordering::Release);
        }
        return;
    }
    if slot.is_some() {
        party.quiet_ms = 0;
    } else if party.quiet_ms == 0 {
        party.quiet_ms = now.max(1);
    }
    let quiet = (party.quiet_ms != 0).then(|| now.saturating_sub(party.quiet_ms));
    let place = local_player_ped().and_then(|p| Some((p, entity_world_pos(p)?)));
    if !unsafe { has_current_script_handler_locked() } {
        return;
    }
    if let Some((player, here)) = place {
        if slot.is_some() && now.saturating_sub(party.looked_ms) >= LOOK_EVERY_MS {
            party.looked_ms = now;
            party.rest.retain(|r| now < r.1);
            unsafe { look_around(party, player, here, now) };
        }
        let places: Vec<(u32, Vec3)> = party.partners.iter().filter_map(|p| Some((p.handle, entity_world_pos(p.ped)?))).collect();
        let rest = &mut party.rest;
        party.partners.retain_mut(|p| {
            let stays = unsafe { turn(p, player, here, now, quiet, &places) };
            if !stays {
                rest.retain(|r| r.0 != p.handle);
                rest.push((p.handle, now + AGAIN_MS));
            }
            stays
        });
        // They keep their eyes on somebody as long as they dance.
        for p in party.partners.iter_mut().filter(|p| matches!(p.step, Step::Turning | Step::Dancing)) {
            if let Some(face) = face_for(p, player, now) {
                gaze::watch(p.ped, face);
            }
        }
    } else {
        party.partners.clear();
    }
    PARTY_ON.store(!party.partners.is_empty(), Ordering::Release);
}

unsafe fn look_around(party: &mut Party, player: usize, here: Vec3, now: u64) {
    let taken: Vec<Vec3> = party.partners.iter().filter(|p| p.step.takes_part()).map(|p| p.spot).collect();
    if taken.len() >= MOST || detect_club_context(here).is_none() {
        return;
    }
    party.rolls = party.rolls.wrapping_add(1);
    if roll_0_99(now, entity_handle(player).unwrap_or(0), party.rolls) >= JOIN_CHANCE_PCT {
        return;
    }
    let mut near = Vec::new();
    for_each_live_ped(player, |ped, pos, _| {
        if pos.dist_2d(here) <= JOIN_RANGE_M {
            near.push((ped, pos));
        }
    });
    near.sort_by(|a, b| a.1.dist_2d(here).total_cmp(&b.1.dist_2d(here)));
    let found = near.into_iter().find_map(|(ped, pos)| {
        let handle = entity_handle(ped)?;
        let free = !party.partners.iter().any(|p| p.handle == handle) && !party.rest.iter().any(|r| r.0 == handle);
        (free && unsafe { may_join(player, here, ped, pos) }).then_some((ped, handle, pos))
    });
    let Some((ped, handle, pos)) = found else { return };
    // Whoever stands at the right distance already stays there.
    let near = (TOO_NEAR_M..=NEAR_M).contains(&pos.dist_2d(here));
    let low = |v: Vec3| Vec3::new(v.x, v.y, v.z - 0.45);
    let spot = if near {
        pos
    } else {
        let clear = |at: Vec3| {
            probe_world_ray(low(at), low(here), WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none()
                && probe_world_ray(low(pos), low(at), WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none()
        };
        let Some(spot) = free_spot(here, pos, &taken, clear) else { return };
        spot
    };
    let male = is_ped_male_human(ped);
    let clip = pick(male, None, now, handle, party.rolls);
    let was_busy = unsafe { entity_to_ref16_locked(ped).is_some_and(|r| natives::at_scenario(r.0)) };
    party.partners.push(Partner {
        ped, handle, male, home: (pos, entity_yaw(ped)), was_busy, spot, apart_ms: 0, focus: None, focus_ms: 0, clip,
        turning: false, gliding: false, moved_ms: now, way_clear: false, waited: false, asked_again: false, next: None, step: Step::Coming, since_ms: now, checked_ms: now,
        round_ms: u64::MAX, vary_ms: u64::MAX, rolls: party.rolls,
    });
    unsafe {
        crate::company::let_go(ped);
        let _ = clear_ped_tasks_real_locked(ped);
        request_anim_dict_locked(joaat32(clip.0));
        if !near {
            task_follow_nav_mesh_to_coord_locked(ped, spot, 1.0, -1, 0.3, yaw_to(spot, here));
        }
    }
    tracing::info!("intimacy[emote]: somebody comes to dance along from {:.1} m (busy before: {was_busy}, {}/{})", pos.dist_2d(here), clip.0, clip.1);
}

/// One partner, once each step of the script thread. `false`: they are on their own again.
unsafe fn turn(p: &mut Partner, player: usize, here: Vec3, now: u64, quiet: Option<u64>, places: &[(u32, Vec3)]) -> bool {
    if !is_ped_live(p.ped) || entity_handle(p.ped) != Some(p.handle) || is_ped_dead_or_dying(p.ped) {
        return false;
    }
    if now.saturating_sub(p.checked_ms) >= 500 {
        p.checked_ms = now;
        if unsafe { fights(p.ped) } {
            return false;
        }
        if p.step == Step::Dancing {
            let low = |v: Vec3| Vec3::new(v.x, v.y, v.z - 0.45);
            p.way_clear = entity_world_pos(p.ped).is_some_and(|at| {
                (at.z - here.z).abs() < 0.25 && probe_world_ray(low(at), low(here), WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_none()
            });
        }
    }
    let Some(pos) = entity_world_pos(p.ped) else { return false };
    if p.step == Step::Dancing {
        unsafe { vary(p, now) };
    }
    let (away, yaw) = (pos.dist_2d(here), entity_yaw(p.ped));
    if away <= WITH_M || p.step == Step::Coming {
        p.apart_ms = 0;
    } else if p.apart_ms == 0 {
        p.apart_ms = now.max(1);
    }
    let apart = (p.apart_ms != 0).then(|| now.saturating_sub(p.apart_ms));
    let seen = Seen {
        away,
        moved: pos.dist_2d(p.spot),
        from_home: pos.dist_2d(p.home.0),
        off: off_by(yaw, yaw_to(pos, here)),
        off_home: off_by(yaw, p.home.1),
        quiet: quiet.max(apart),
    };
    let dt = (now.saturating_sub(p.moved_ms) as f32 / 1000.0).min(0.1);
    p.moved_ms = now;
    if p.step == Step::Dancing && p.apart_ms == 0 && now.saturating_sub(p.since_ms) >= 500 {
        let others: Vec<Vec3> = places.iter().filter(|o| o.0 != p.handle).map(|o| o.1).collect();
        let (mut turning, mut gliding) = (p.turning, p.gliding);
        if let Some((at, to)) = nearer(pos, yaw, here, &others, dt, &mut turning, &mut gliding) {
            let at = if p.way_clear { at } else { pos };
            unsafe { set_entity_coords_locked(p.ped, at, to) };
            if at.dist_2d(pos) > 0.0 {
                p.spot = at;
            }
        }
        (p.turning, p.gliding) = (turning, gliding);
    }
    // The player has stopped or gone: nobody thinks about leaving, they wait. Dancing again gives
    // them a whole round more.
    if seen.quiet.is_some() && p.round_ms != u64::MAX {
        p.round_ms = now + ROUND_MS;
    }
    if p.step == Step::Resuming && !p.asked_again && now.saturating_sub(p.since_ms) >= RESUME_AGAIN_MS {
        p.asked_again = true;
        unsafe { resume(p, true) };
    }
    let stays = || roll_0_99(now, p.handle, p.rolls ^ 0x3B) < GO_ON_PCT;
    let busy = || unsafe { entity_to_ref16_locked(p.ped).is_some_and(|r| natives::at_scenario(r.0)) };
    let Some(step) = next_step(p, now, seen, stays, busy) else {
        if p.step == Step::Dancing && now >= p.round_ms {
            p.round_ms = now + ROUND_MS;
            p.rolls = p.rolls.wrapping_add(1);
            tracing::info!("intimacy[emote]: the partner goes on dancing");
        }
        return true;
    };
    let calm = if p.male { CALM_MALE } else { CALM_FEMALE };
    let begun = unsafe {
        match step {
            Step::Turning => {
                if p.step == Step::Coming {
                    p.spot = pos;
                }
                task_turn_ped_to_face_entity_locked(p.ped, player, 1_600)
            }
            Step::Dancing => dance(p.ped, p.clip, 0.8),
            // (Without that clip they go on as they are, and stop a little later.)
            Step::Calming => {
                p.waited = seen.quiet.is_some();
                if dance(p.ped, calm, 1.4) {
                    p.clip = calm;
                }
                true
            }
            Step::Standing => stop_anim_task_locked(p.ped, joaat32(p.clip.0), joaat32(p.clip.1), -0.9),
            Step::Returning => {
                // (Whoever turns back before the dance has begun has no clip to end.)
                task_follow_nav_mesh_to_coord_locked(p.ped, p.home.0, 1.0, -1, 0.3, p.home.1)
            }
            Step::Resuming => {
                p.asked_again = false;
                resume(p, false);
                true
            }
            Step::Staying => dance(p.ped, calm, 1.2),
            Step::Gone => task_wander_standard_locked(p.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0),
            Step::Coming | Step::Resumed => true,
        }
    };
    if begun {
        tracing::info!(
            "intimacy[emote]: partner {:?} -> {step:?} ({:.1} m from the dance, {:.1} m from before, busy before: {})",
            p.step, seen.moved, seen.from_home, p.was_busy
        );
        if step == Step::Dancing && p.round_ms == u64::MAX {
            p.round_ms = now + ROUND_MS;
            p.vary_ms = vary_after(now, p.handle, p.rolls);
            unsafe { request_anim_dict_locked(joaat32(calm.0)) };
        }
        if step == Step::Resumed {
            tracing::info!("intimacy[emote]: they do again what they did before (second try: {})", p.asked_again);
        }
        (p.step, p.since_ms) = (step, now);
    } else if now.saturating_sub(p.since_ms) >= 6_000 {
        // (Its dance does not come: they do not stand around for ever.)
        unsafe { task_wander_standard_locked(p.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0) };
        return false;
    }
    !matches!(p.step, Step::Gone | Step::Resumed)
}

/// Script thread under `RVA_NATIVES_LOCK`.
unsafe fn resume(p: &Partner, again: bool) {
    let (at, _) = p.home;
    unsafe {
        if let Some(r) = entity_to_ref16_locked(p.ped) {
            natives::use_scenario_near(r.0, [at.x, at.y, at.z], if again { RESUME_M * 1.7 } else { RESUME_M }, again);
        }
    }
}

/// Every now and then another dance, which takes over slowly from the one before.
unsafe fn vary(p: &mut Partner, now: u64) {
    if now < p.vary_ms {
        return;
    }
    p.rolls = p.rolls.wrapping_add(1);
    match p.next {
        None => {
            let clip = pick(p.male, Some(p.clip), now, p.handle, p.rolls);
            unsafe { request_anim_dict_locked(joaat32(clip.0)) };
            p.next = Some(clip);
            p.vary_ms = now + 400;
        }
        Some(clip) => {
            if unsafe { dance(p.ped, clip, 1.2) } {
                tracing::info!("intimacy[emote]: the partner takes another dance ({}/{})", clip.0, clip.1);
                p.clip = clip;
            }
            // (One that is not there after a moment is left out.)
            p.next = None;
            p.vary_ms = if p.clip == clip { vary_after(now, p.handle, p.rolls) } else { now + 3_000 };
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dance_draws_fewer_clients_than_a_twerk() {
        assert_eq!(pull_of(TWERK), Some(100));
        assert!(pull_of(DANCE) < pull_of(TWERK) && pull_of(DANCE) > Some(0));
        assert_eq!(pull_of(5), None);
    }

    #[test]
    fn the_camera_comes_closer_and_lower_and_puts_the_body_in_the_middle() {
        let body = Vec3::new(10.0, 10.0, 1.3);
        let (pos, fwd) = (Vec3::new(10.0, 6.0, 2.8), Vec3::new(0.0, 1.0, -0.2).normalize());
        let mut z = Zoom { wanted: 0.0, now: 0.0, focus: None, last: None };
        let (at, look) = z.step(body, pos, fwd, 0.033).unwrap();
        assert!(at.dist(pos) < 0.01, "untouched without the wheel: {at:?}");
        assert!(look.sub(at).normalize().dist(fwd) < 0.01);
        let mut before = (at.dist(body), at.z);
        for wanted in [0.35, 0.7, 1.0] {
            z.wanted = wanted;
            let mut last = at;
            for _ in 0..90 {
                last = z.step(body, pos, fwd, 0.033).unwrap().0;
            }
            assert!(last.dist(body) < before.0 && last.z < before.1);
            before = (last.dist(body), last.z);
        }
        let (at, look) = z.step(body, pos, fwd, 0.033).unwrap();
        assert!((at.dist(body) - CLOSEST_M).abs() < 0.05 && look.dist(body) < 0.05);
        assert!(z.step(body, body.add(Vec3::new(0.0, 0.3, 0.0)), fwd, 0.033).is_none());
    }

    #[test]
    fn the_wheel_is_the_cameras_only_where_weapons_are_not_allowed() {
        let here = Vec3::ZERO;
        // Every kind of place counts at once, and weapons allowed again end it.
        for (reason, locked) in [(0x14, false), (0x15, false), (0x26, false), (0, true), (0x09, true)] {
            let mut p = Unarmed::NONE;
            assert!(!p.hear(0, false, here, 1_000));
            assert!(p.hear(reason, locked, here, 1_250));
            assert!(p.hear(0, false, here, 1_500), "a single answer in between");
            assert!(p.hear(reason, locked, here, 1_750) && p.hear(0, false, here, 2_000));
            assert!(!p.hear(0, false, here, 2_250));
        }
        // The weapon wheel on the street is no place.
        let mut p = Unarmed::NONE;
        assert!(!p.hear(0x09, false, here, 1_000) && !p.hear(0x09, false, here, 5_000));
        // A script has to forbid them for a while.
        let mut p = Unarmed::NONE;
        assert!(!p.hear(0x28, false, here, 1_000) && !p.hear(0x28, false, here, 1_750) && p.hear(0x28, false, here, 2_000));
        let mut p = Unarmed::NONE;
        assert!(!p.hear(0x27, false, here, 1_000) && !p.hear(0, false, here, 1_500) && !p.hear(0x27, false, here, 2_100));
        // Swimming or falling is no place, but does not end one either while the player stays there.
        let mut p = Unarmed::NONE;
        assert!(!p.hear(0x0c, false, here, 1_000) && !p.hear(0x0c, false, here, 9_000));
        assert!(p.hear(0x14, false, here, 10_000) && p.hear(0x0c, false, here, 60_000));
        let away = Vec3::new(9.0, 0.0, 0.0);
        assert!(p.hear(0x0c, false, away, 10_500) && !p.hear(0x0c, false, away, 60_250));
    }
    #[test]
    fn headings_point_at_the_player() {
        let from = Vec3::new(1.0, 1.0, 0.0);
        for to in [Vec3::new(1.0, 4.0, 0.0), Vec3::new(4.0, 1.0, 0.0), Vec3::new(-2.0, -1.0, 0.0)] {
            let yaw = yaw_to(from, to);
            let ahead = Vec3::new(-yaw.sin(), yaw.cos(), 0.0);
            assert!(ahead.dist(to.sub(from).normalize()) < 0.001);
        }
        assert!(off_by(3.1, -3.1) < 0.1);
    }

    fn partner(step: Step) -> Partner {
        Partner {
            ped: 1, handle: 1, male: true, home: (Vec3::ZERO, 0.0), was_busy: true, spot: Vec3::ZERO,
            apart_ms: 0, focus: None, focus_ms: 0,
            turning: false, gliding: false, moved_ms: 0, way_clear: true, waited: false, asked_again: false, clip: MALE_DANCES[0], next: None, step, since_ms: 0,
            checked_ms: 0, round_ms: ROUND_MS, vary_ms: u64::MAX, rolls: 0,
        }
    }

    fn seen(away: f32, moved: f32, off: f32, quiet: Option<u64>) -> Seen {
        Seen { away, moved, off, quiet, ..Seen::default() }
    }

    fn then(step: Step, now: u64, s: Seen) -> Option<Step> {
        next_step(&partner(step), now, s, || true, || true)
    }

    #[test]
    fn a_partner_comes_turns_and_dances() {
        assert_eq!(then(Step::Coming, 1_000, seen(4.0, 2.5, 0.0, None)), None);
        assert_eq!(then(Step::Coming, 1_000, seen(2.6, 0.9, 0.0, None)), Some(Step::Turning));
        // Too near: on to their own place first.
        assert_eq!(then(Step::Coming, 1_000, seen(1.0, 1.5, 0.0, None)), None);
        assert_eq!(then(Step::Coming, 1_000, seen(1.3, 0.2, 0.0, None)), Some(Step::Turning));
        assert_eq!(then(Step::Coming, WALK_MS, seen(5.0, 3.0, 0.0, None)), Some(Step::Returning));
        assert_eq!(then(Step::Coming, 1_000, seen(4.0, 2.5, 0.0, Some(1_500))), Some(Step::Returning));
        assert_eq!(then(Step::Turning, 200, seen(1.5, 0.0, 0.1, None)), None);
        assert_eq!(then(Step::Turning, 400, seen(1.5, 0.0, 0.1, None)), Some(Step::Dancing));
        // Later on they turn without leaving off.
        assert_eq!(then(Step::Dancing, 5_000, seen(1.5, 0.0, 1.4, None)), None);
    }

    #[test]
    fn nobody_turns_after_a_player_who_walks_away() {
        for away in [4.1, 6.0, 12.0] {
            assert_eq!(then(Step::Dancing, 5_000, seen(away, 0.0, 2.5, Some(3_000))), None);
            assert_eq!(then(Step::Turning, 100, seen(away, 0.0, 2.5, None)), Some(Step::Dancing));
        }
        // They look at others within 40 degrees in front of them, near enough and on the same floor.
        let at = |deg: f32, far: f32| Vec3::new(-deg.to_radians().sin() * far, deg.to_radians().cos() * far, 0.0);
        for deg in [0.0, 39.0, -39.0] {
            assert!(in_view(Vec3::ZERO, 0.0, at(deg, 2.0)), "{deg}");
        }
        for (deg, far) in [(42.0, 2.0), (-42.0, 2.0), (180.0, 2.0), (0.0, 6.0), (0.0, 0.3)] {
            assert!(!in_view(Vec3::ZERO, 0.0, at(deg, far)), "{deg} {far}");
        }
        assert!(!in_view(Vec3::ZERO, 0.0, Vec3::new(0.0, 2.0, 3.0)));
    }

    #[test]
    fn every_thirty_seconds_some_go_and_the_end_takes_its_time() {
        let p = partner(Step::Dancing);
        let with = seen(1.5, 0.0, 0.1, None);
        assert_eq!(next_step(&p, ROUND_MS - 1, with, || false, || true), None);
        assert_eq!(next_step(&p, ROUND_MS, with, || false, || true), Some(Step::Calming));
        assert_eq!(next_step(&p, ROUND_MS, with, || true, || true), None);
        let go_on = (0..4_000u64).filter(|i| roll_0_99(i * 137, 42, i ^ 0x3B) < GO_ON_PCT).count();
        assert!((2_800..3_200).contains(&go_on), "{go_on}");
        // The player stops: they go on for 15 seconds.
        assert_eq!(then(Step::Dancing, 20_000, seen(1.5, 0.0, 0.1, Some(LINGER_MS - 1))), None);
        assert_eq!(then(Step::Dancing, 20_000, seen(1.5, 0.0, 0.1, Some(LINGER_MS))), Some(Step::Calming));
        assert_eq!(then(Step::Calming, CALM_MS - 1, seen(20.0, 3.0, 3.0, Some(99_000))), None);
        assert_eq!(then(Step::Calming, CALM_MS, with), Some(Step::Standing));
        assert_eq!(then(Step::Standing, STAND_MS, with), Some(Step::Returning));
        // Walked away by themselves.
        for step in [Step::Turning, Step::Dancing] {
            assert_eq!(then(step, 5_000, seen(3.0, 1.5, 2.0, None)), Some(Step::Returning));
        }
    }

    #[test]
    fn a_player_who_goes_on_dancing_keeps_those_who_waited() {
        let mut p = partner(Step::Calming);
        let with = seen(1.2, 0.0, 0.1, None);
        assert_eq!(next_step(&p, 1_000, with, || true, || true), None);
        p.waited = true;
        assert_eq!(next_step(&p, 1_000, with, || true, || true), Some(Step::Dancing));
        assert_eq!(next_step(&p, 1_000, seen(1.2, 0.0, 0.1, Some(16_000)), || true, || true), None);
    }

    #[test]
    fn dancers_turn_and_come_nearer_little_by_little() {
        let (mut pos, mut yaw) = (Vec3::new(3.6, 0.0, 1.0), 0.0f32);
        let (mut turning, mut gliding) = (false, false);
        for _ in 0..200 {
            let Some((at, to)) = nearer(pos, yaw, Vec3::ZERO, &[], 0.033, &mut turning, &mut gliding) else { break };
            assert!(at.dist_2d(pos) <= GLIDE_SPEED * 0.034 && off_by(to, yaw) <= TURN_SPEED * 0.034 && at.z == 1.0);
            (pos, yaw) = (at, to);
        }
        assert!((pos.dist_2d(Vec3::ZERO) - BESIDE_M).abs() < 0.06 && off_by(yaw, yaw_to(pos, Vec3::ZERO)) < 0.08);
        assert!(!turning && !gliding);
        // Small differences are left alone, and nobody is pushed into somebody else.
        assert!(nearer(pos, yaw + 0.2, Vec3::ZERO, &[], 0.033, &mut turning, &mut gliding).is_none());
        let at = Vec3::new(3.4, 0.0, 1.0);
        let other = [Vec3::new(2.3, 0.0, 1.0)];
        assert!(nearer(at, yaw_to(at, Vec3::ZERO), Vec3::ZERO, &other, 0.033, &mut turning, &mut gliding).is_none());
    }

    #[test]
    fn afterwards_they_go_back_to_what_they_were_doing() {
        let far = Seen { from_home: 3.0, ..Seen::default() };
        let near = Seen { from_home: 0.4, ..Seen::default() };
        let turned = Seen { off_home: 2.0, ..near };
        assert_eq!(then(Step::Returning, 5_000, far), None);
        assert_eq!(then(Step::Returning, 100, near), Some(Step::Resuming));
        assert_eq!(then(Step::Returning, 100, turned), None);
        assert_eq!(then(Step::Returning, HOME_TURN_MS, turned), Some(Step::Resuming));
        assert_eq!(then(Step::Returning, HOME_WALK_MS, far), Some(Step::Gone));
        let after = |busy: bool| next_step(&partner(Step::Resuming), RESUME_MS, near, || true, || busy);
        assert_eq!((after(true), after(false)), (Some(Step::Resumed), Some(Step::Staying)));
        assert_eq!(then(Step::Resuming, 700, near), None);
        assert_eq!(then(Step::Resuming, 900, near), Some(Step::Resumed));
        assert_eq!(then(Step::Staying, 1_000, near), None);
        assert_eq!(then(Step::Staying, STAY_MS, near), Some(Step::Gone));
        // Those on their way back make room for others.
        assert!(Step::Standing.takes_part() && !Step::Returning.takes_part() && !Step::Staying.takes_part());
    }
    #[test]
    fn women_take_mostly_the_dances_of_the_first_list_and_never_the_same_twice() {
        let mut last = None;
        let mut first = 0;
        for i in 0..2_000u64 {
            let clip = pick(false, last, i * 137, 42, i);
            assert_ne!(Some(clip), last);
            first += usize::from(FEMALE_FIRST.contains(&clip));
            last = Some(clip);
            assert!(MALE_DANCES.contains(&pick(true, None, i * 137, 42, i)));
            let after = vary_after(1_000, 42, i) - 1_000;
            assert!((VARY_MS.0..=VARY_MS.1).contains(&after));
        }
        assert!((1_300..1_900).contains(&first), "{first}");
    }

    #[test]
    fn partners_from_the_same_side_do_not_stand_in_each_other() {
        let here = Vec3::new(3.0, 4.0, 1.0);
        let mut taken = Vec::new();
        for i in 0..MOST {
            let from = Vec3::new(6.0, 4.0 + i as f32 * 0.2, 1.0);
            taken.push(free_spot(here, from, &taken, |_| true).unwrap());
        }
        for (i, a) in taken.iter().enumerate() {
            assert!((a.dist_2d(here) - BESIDE_M).abs() < 0.01);
            assert!(taken[i + 1..].iter().all(|b| a.dist_2d(*b) >= APART_M));
        }
        assert!(free_spot(here, Vec3::new(6.0, 4.0, 1.0), &[], |_| false).is_none());
    }
}