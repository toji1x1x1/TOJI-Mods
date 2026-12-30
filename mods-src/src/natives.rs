//! Calls of the game's own script functions, by their place in this version of the title.
//!
//! Each place is checked once against the function's number before it is ever called, so another
//! version of the title only makes these calls do nothing. Script thread only.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A script function: its number and where its handler is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native {
    pub hash: u64,
    pub rva: usize,
}

const fn native(hash: u64, rva: usize) -> Native {
    Native { hash, rva }
}

pub const PLAYER_PED_ID: Native = native(0x6471_F11F_F69D_8A77, 0x0450_4480);
pub const IS_PED_IN_COMBAT: Native = native(0x9959_D871_B7A6_0E03, 0x03CD_46A0);
pub const IS_PED_FLEEING: Native = native(0xC7E0_7B7D_4433_1FF4, 0x04BD_05E0);
pub const IS_PED_USING_ANY_SCENARIO: Native = native(0x7F07_AEBC_A854_B5CF, 0x0445_FC30);
pub const TASK_USE_NEAREST_SCENARIO_TO_COORD: Native = native(0x9991_D4F1_CDD4_0215, 0x044C_8AD0);
pub const IS_PED_IN_MELEE_COMBAT: Native = native(0xE152_AEA6_B1DF_64D3, 0x04BD_0AF0);
pub const IS_PED_IN_ANY_VEHICLE: Native = native(0xE2DA_35F4_6685_4298, 0x04BF_5E90);
pub const SET_CONTROL_VALUE_NEXT_FRAME: Native = native(0x045C_4FA1_175D_A798, 0x04BD_5E70);
pub const SET_ENTITY_ALPHA: Native = native(0xE261_8458_F208_96D4, 0x03C1_2E30);
pub const IS_PED_ARMED: Native = native(0xF5C1_568E_3496_F097, 0x04A8_9230);
pub const SUPPRESS_AGITATION_EVENTS_NEXT_FRAME: Native = native(0xAC6D_FA7D_490B_7DAE, 0x03C1_77C0);
pub const RESET_ENTITY_ALPHA: Native = native(0xB886_2654_8BB4_610B, 0x03C1_1D20);
pub const IS_WAYPOINT_ACTIVE: Native = native(0x3954_A11B_DFD4_E440, 0x044C_0DE0);
pub const GET_WAYPOINT_COORDS: Native = native(0x3C08_78C4_D64C_F2F8, 0x044B_E440);

pub const IS_PED_USING_ACTION_MODE: Native = native(0x2F7A_08BA_FF18_CB97, 0x04BD_1C70);
pub const SET_PED_USING_ACTION_MODE: Native = native(0x1F04_AC98_28A5_330A, 0x04BD_A960);
pub const IS_PED_STRAFING: Native = native(0xD21B_81F6_1BA4_80DD, 0x044C_1530);

pub const IS_PED_EXITING_SCENARIO: Native = native(0xFF37_6882_F3C3_4D19, 0x0445_FB30);
pub const SET_PED_SHOULD_PLAY_NORMAL_SCENARIO_EXIT: Native = native(0xB0D5_2467_5C56_D663, 0x0446_24F0);
pub const CLEAR_PED_TASKS: Native = native(0xE950_0D32_1E10_C3ED, 0x044B_D630);
pub const PED_HAS_USE_SCENARIO_TASK: Native = native(0x3786_3328_D6A1_C331, 0x0446_0AF0);
pub const GET_SCENARIO_POINT_PED_IS_USING: Native = native(0x90AD_CA65_2086_6CCA, 0x0445_F080);
pub const DOES_SCENARIO_POINT_EXIST: Native = native(0x6918_6B2E_7BEB_8A53, 0x0446_1EF0);
pub const TASK_USE_SCENARIO_POINT: Native = native(0xB495_7DE3_3325_19CD, 0x044C_8B70);
pub const STOP_PED_SPEAKING: Native = native(0xAADF_1C2C_629B_28BF, 0x04BF_8B40);
pub const IS_AMBIENT_SPEECH_PLAYING: Native = native(0x66F8_4052_6F8D_374B, 0x04BF_5270);

pub const GET_IS_LOADING_SCREEN_ACTIVE: Native = native(0x6F9A_64F3_8E2B_40A7, 0x03CC_E040);
pub const IS_SCREEN_FADED_IN: Native = native(0x0430_B50D_C806_5BD9, 0x03CD_48C0);
pub const IS_PLAYER_SWITCH_IN_PROGRESS: Native = native(0xAD68_86E2_12DF_34E0, 0x0445_FE00);

/// A person or thing as the scripts name it.
pub type Entity = [u64; 2];

static BASE: AtomicUsize = AtomicUsize::new(0);

pub fn set_base(base: usize) {
    BASE.store(base, Ordering::Release);
}

#[repr(C, align(16))]
struct Context {
    args_at: *mut u64,
    ret_at: *mut u64,
    count: i32,
    reserved: u32,
    pad: u64,
    args: [u64; 32],
    ret: [u64; 4],
}

/// The number a handler gives itself when it is called with too few arguments.
fn number_of(code: &[u8]) -> Option<u64> {
    let test = code.get(..64)?.windows(4).position(|w| w == [0x83, 0x79, 0x10, 0x00])? + 4;
    let near = code.get(test..test + 16)?;
    let jump = (0..near.len()).find_map(|i| match near[i..] {
        [0x78, by, ..] => Some(test + i + 2 + usize::from(by)),
        [0x0F, 0x88, a, b, c, d, ..] => {
            (test + i + 6).checked_add_signed(i32::from_le_bytes([a, b, c, d]) as isize)
        }
        _ => None,
    })?;
    let there = code.get(jump..)?;
    (0..16).find_map(|i| match there.get(i..i + 10)? {
        [0x48, 0xB8..=0xBF, number @ ..] => Some(u64::from_le_bytes(number.try_into().ok()?)),
        _ => None,
    })
}

/// The handler, if the code there is what it should be.
fn handler(n: Native) -> Option<usize> {
    static KNOWN: Mutex<Option<HashMap<usize, bool>>> = Mutex::new(None);
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let good = *known.get_or_insert_default().entry(n.rva).or_insert_with(|| {
        // SAFETY: inside the title's code, which stays mapped and is far longer than this.
        let code = unsafe { std::slice::from_raw_parts((base + n.rva) as *const u8, 4096) };
        let good = number_of(code) == Some(n.hash);
        if !good {
            tracing::warn!("natives: {:#018x} is not at {:#x}; it will not be called", n.hash, n.rva);
        }
        good
    });
    good.then_some(base + n.rva)
}

/// Whether the function is where it should be.
pub fn known(n: Native) -> bool {
    handler(n).is_some()
}

/// Calls it and gives its result; none if the title is another version.
///
/// # Safety
/// On the script thread, with the arguments this function takes.
pub unsafe fn call(n: Native, args: &[u64]) -> Option<[u64; 4]> {
    let at = handler(n)?;
    let mut context = Context {
        args_at: std::ptr::null_mut(),
        ret_at: std::ptr::null_mut(),
        count: args.len() as i32,
        reserved: 0,
        pad: 0,
        args: [0; 32],
        ret: [0; 4],
    };
    context.args.get_mut(..args.len())?.copy_from_slice(args);
    context.args_at = context.args.as_mut_ptr();
    context.ret_at = context.ret.as_mut_ptr();
    // SAFETY: the code there was checked to be this function; the rest is the caller's promise.
    unsafe {
        let f: extern "system" fn(*mut Context) = std::mem::transmute(at);
        f(&raw mut context);
    }
    Some(context.ret)
}

fn yes(ret: Option<[u64; 4]>) -> bool {
    ret.is_some_and(|r| r[0] as u32 != 0)
}

/// The player's person.
///
/// # Safety
/// On the script thread, as all of the following.
pub unsafe fn player() -> Option<Entity> {
    let r = unsafe { call(PLAYER_PED_ID, &[]) }?;
    (r[0] != 0).then_some([r[0], r[1]])
}

/// # Safety
/// See [`player`].
pub unsafe fn in_combat_with(ped: Entity, other: Entity) -> bool {
    yes(unsafe { call(IS_PED_IN_COMBAT, &[ped[0], ped[1], other[0], other[1]]) })
}

/// # Safety
/// See [`player`].
pub unsafe fn fleeing(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_FLEEING, &ped) })
}

/// # Safety
/// See [`player`].
pub unsafe fn in_melee(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_IN_MELEE_COMBAT, &ped) })
}

/// Whether they stand and move as if a fight was about to begin.
///
/// # Safety
/// See [`player`].
pub unsafe fn on_guard(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_USING_ACTION_MODE, &ped) })
}

/// They stand and move as usual again.
///
/// # Safety
/// See [`player`].
pub unsafe fn at_ease(ped: Entity) {
    unsafe { call(SET_PED_USING_ACTION_MODE, &[ped[0], ped[1], 0, u64::from(u32::MAX)]) };
}

/// Whether they step sideways, their eyes on somebody.
///
/// # Safety
/// See [`player`].
pub unsafe fn strafing(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_STRAFING, &ped) })
}

/// With anything but the bare hands (1 for striking, 2 for throwing, 4 for shooting).
///
/// # Safety
/// See [`player`].
pub unsafe fn armed(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_ARMED, &[ped[0], ped[1], 7]) })
}

/// Nobody gets angry only because somebody looks at them or stands too close, until the next frame.
///
/// # Safety
/// See [`player`].
pub unsafe fn keep_calm() {
    unsafe { call(SUPPRESS_AGITATION_EVENTS_NEXT_FRAME, &[]) };
}

/// # Safety
/// See [`player`].
pub unsafe fn in_vehicle(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0]) })
}

/// Makes it see-through (0 is gone, 255 is whole); false if the title is another version.
///
/// # Safety
/// See [`player`].
pub unsafe fn set_alpha(entity: Entity, alpha: u8) -> bool {
    unsafe { call(SET_ENTITY_ALPHA, &[entity[0], entity[1], u64::from(alpha), 0]) }.is_some()
}

/// # Safety
/// See [`player`].
pub unsafe fn reset_alpha(entity: Entity) {
    unsafe { call(RESET_ENTITY_ALPHA, &entity) };
}

/// Whether this person is busy with something at a place the game has for it (dancing, sitting,
/// leaning at a bar).
///
/// # Safety
/// See [`player`].
pub unsafe fn at_scenario(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_USING_ANY_SCENARIO, &[ped[0], ped[1], 0]) })
}

/// Whether they are getting up from it, or putting away what they had for it.
///
/// # Safety
/// See [`player`].
pub unsafe fn leaving_scenario(ped: Entity) -> bool {
    yes(unsafe { call(IS_PED_EXITING_SCENARIO, &[ped[0], ped[1], 0]) })
}

/// When their tasks are taken from them they get up as people do, and not at once.
/// False if the title is another version.
///
/// # Safety
/// See [`player`].
pub unsafe fn leave_scenario_gently(ped: Entity) -> bool {
    unsafe { call(SET_PED_SHOULD_PLAY_NORMAL_SCENARIO_EXIT, &ped) }.is_some()
}

/// What they do is taken from them, the main thing too; they end it in their own way.
/// False if the title is another version.
///
/// # Safety
/// See [`player`].
pub unsafe fn end_tasks(ped: Entity) -> bool {
    unsafe { call(CLEAR_PED_TASKS, &[ped[0], ped[1], 0, 0]) }.is_some()
}

/// Whether they are told to do something at a place for it, also while they still walk there.
///
/// # Safety
/// See [`player`].
pub unsafe fn has_scenario_task(ped: Entity) -> bool {
    yes(unsafe { call(PED_HAS_USE_SCENARIO_TASK, &ped) })
}

/// The place they are busy at, if they are.
///
/// # Safety
/// See [`player`].
pub unsafe fn scenario_point_of(ped: Entity) -> Option<Entity> {
    let r = unsafe { call(GET_SCENARIO_POINT_PED_IS_USING, &[ped[0], ped[1], 0]) }?;
    (r[0] != 0).then_some([r[0], r[1]])
}

/// They go to this place and do what there is to do there. False if it is gone.
///
/// # Safety
/// See [`player`]; `point` is from [`scenario_point_of`].
pub unsafe fn use_scenario_point(ped: Entity, point: Entity) -> bool {
    let none = u64::from((-1.0_f32).to_bits());
    let args = [
        ped[0], ped[1], point[0], point[1], 0,
        u64::from(u32::MAX), // no end
        1, 0, 0, 0, none, 0, 0,
    ];
    unsafe { yes(call(DOES_SCENARIO_POINT_EXIST, &point)) && call(TASK_USE_SCENARIO_POINT, &args).is_some() }
}

/// Whether they say nothing of their own from now on.
///
/// # Safety
/// See [`player`].
pub unsafe fn hush(ped: Entity, silent: bool) {
    unsafe { call(STOP_PED_SPEAKING, &[ped[0], ped[1], u64::from(silent)]) };
}

/// # Safety
/// See [`player`].
pub unsafe fn speaks(ped: Entity) -> bool {
    yes(unsafe { call(IS_AMBIENT_SPEECH_PLAYING, &ped) })
}

/// They take up what there is to do within `range` of `at`; nothing happens if there is nothing.
/// `first`: the first of four switches whose meaning is not known for certain.
/// False if the title is another version.
///
/// # Safety
/// See [`player`].
pub unsafe fn use_scenario_near(ped: Entity, at: [f32; 3], range: f32, first: bool) -> bool {
    let two = |a: f32, b: f32| u64::from(a.to_bits()) | u64::from(b.to_bits()) << 32;
    let args = [
        ped[0], ped[1], two(at[0], at[1]), two(at[2], 0.0), u64::from(range.to_bits()),
        u64::from(u32::MAX), // no end
        u64::from(first), 0, 0, 0,
    ];
    unsafe { call(TASK_USE_NEAREST_SCENARIO_TO_COORD, &args) }.is_some()
}

/// The player stands in the world and sees it: nothing loads, the picture is not dark. False too if nobody can tell.
///
/// # Safety
/// See [`player`].
pub unsafe fn in_the_world() -> bool {
    let no = |n| unsafe { call(n, &[]) }.is_some_and(|r| r[0] as u8 == 0);
    unsafe { player() }.is_some()
        && no(GET_IS_LOADING_SCREEN_ACTIVE)
        && no(IS_PLAYER_SWITCH_IN_PROGRESS)
        && unsafe { call(IS_SCREEN_FADED_IN, &[]) }.is_some_and(|r| r[0] as u8 != 0)
}

/// The place the player marked on the map, if there is one.
///
/// # Safety
/// See [`player`].
pub unsafe fn waypoint() -> Option<[f32; 2]> {
    if !yes(unsafe { call(IS_WAYPOINT_ACTIVE, &[]) }) {
        return None;
    }
    let r = unsafe { call(GET_WAYPOINT_COORDS, &[]) }?;
    Some([f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32)])
}

/// Presses one of the game's controls for the next frame.
///
/// # Safety
/// See [`player`].
pub unsafe fn press(control: u32) {
    unsafe { call(SET_CONTROL_VALUE_NEXT_FRAME, &[0, u64::from(control), u64::from(1.0f32.to_bits())]) };
}

#[cfg(test)]
mod tests {
    use super::number_of;

    fn stub(jump: &[u8], at: usize) -> Vec<u8> {
        let mut code = vec![0x90u8; 4096];
        code[10..14].copy_from_slice(&[0x83, 0x79, 0x10, 0x00]);
        code[14..14 + jump.len()].copy_from_slice(jump);
        code[at] = 0x48;
        code[at + 1] = 0xB9;
        code[at + 2..at + 10].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
        code
    }

    #[test]
    fn a_handler_is_known_by_its_number() {
        assert_eq!(number_of(&stub(&[0x78, 40], 56)), Some(0x1122_3344_5566_7788));
        assert_eq!(number_of(&stub(&[0x0F, 0x88, 0, 4, 0, 0], 20 + 1024 + 3)), Some(0x1122_3344_5566_7788));
        assert_eq!(number_of(&vec![0x90; 4096]), None);
        // A jump that leaves the piece looked at.
        assert_eq!(number_of(&stub(&[0x0F, 0x88, 0, 0, 0, 0x7F], 60)), None);
        assert_eq!(number_of(&stub(&[0x0F, 0x88, 0, 0, 0, 0xFF], 60)), None);
    }
}