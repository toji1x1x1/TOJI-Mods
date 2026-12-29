//! native in-game 3D World-Space Floating `CUiPrompt` (`"Wardrobe"` on `INPUT_CONTEXT_X`).
//!
//! Uses the game's exact 3D floating world-space prompt pipeline — the SAME system that floats
//! `[Tab] LOADOUT`, `[R] STORAGE (0/4)`, and `[F] CLOSE` directly on the back of your vehicle:
//! - `FLAG_WORLD_SPACE = 26` (`[prompt + 0xC3] |= 0x04`)
//! - `FLAG_USE_WORLD_POINT = 73` (`[prompt + 0xC8]` bit 9 -> `CWorldPoint::GetPos(prompt + 0x60)`)
//! - `CWorldPoint` (`type = 4`, entity handle `0x1FFFF`, world `[x, y, z, 0.0]`) at `params + 0x10` / `prompt + 0x60`
//! - `RVA_UIPROMPT_SET_WORLD_POINT` (`0x0050_ACD0`) at `prompt + 0xCD0`
//! - Registered on `CWorldPromptManager` (`RVA_GET_WORLD_PROMPT_MGR = 0x0050_8C80`) via
//!   `RVA_WORLD_PROMPT_REGISTER` (`0x0050_A010`), updated live via `RVA_WORLD_PROMPT_UPDATE_POS` (`0x0050_B590`).
//! - Input activation read directly from `CStandardPromptMode` (`[prompt + 0xC40]`), working natively
//!   on KB+M, Xbox, and DualSense.

use std::ffi::CString;
use std::sync::Mutex;

use crate::rva::{
    ENTRY_CONTROL_HASH_TO_INPUT, ENTRY_GET_WORLD_PROMPT_MGR, ENTRY_RAGE_ALLOC,
    ENTRY_UIPROMPT_ADD_CONTROL, ENTRY_UIPROMPT_AFTER_SET_TEXT, ENTRY_UIPROMPT_CTOR,
    ENTRY_UIPROMPT_PARAMS_CTOR, ENTRY_UIPROMPT_SET_ENABLED, ENTRY_UIPROMPT_SET_FLAG,
    ENTRY_UIPROMPT_SET_ID, ENTRY_UIPROMPT_SET_STD_MODE, ENTRY_UIPROMPT_SET_TEXT_CSTR,
    ENTRY_UIPROMPT_SET_WORLD_POINT, ENTRY_WORLD_PROMPT_ON_CHANGE, ENTRY_WORLD_PROMPT_REGISTER,
    ENTRY_WORLD_PROMPT_UPDATE_POS, RVA_CONTROL_HASH_MAP, RVA_CONTROL_HASH_TO_INPUT,
    RVA_GET_WORLD_PROMPT_MGR, RVA_PROMPT_SYSTEM_PTR, RVA_RAGE_ALLOC, RVA_UIPROMPT_ADD_CONTROL,
    RVA_UIPROMPT_AFTER_SET_TEXT, RVA_UIPROMPT_CTOR, RVA_UIPROMPT_PARAMS_CTOR,
    RVA_UIPROMPT_SET_ENABLED, RVA_UIPROMPT_SET_FLAG, RVA_UIPROMPT_SET_ID,
    RVA_UIPROMPT_SET_STD_MODE, RVA_UIPROMPT_SET_TEXT_CSTR, RVA_UIPROMPT_SET_WORLD_POINT,
    RVA_WORLD_PROMPT_ON_CHANGE, RVA_WORLD_PROMPT_REGISTER, RVA_WORLD_PROMPT_UPDATE_POS, Vec3, base,
    check_bytes, is_valid_ptr, log, now_ms, rd,
};

const PROMPT_ID_CAR_WARDROBE: u64 = 0x0000_0000_BEBE_7101;
const UIPROMPT_SIZE: usize = 0xD00;
const UIPROMPT_WORLD_POINT_OFF: usize = 0x60;
const UIPROMPT_DIRTY_OFF: usize = 0x124;
const UIPROMPT_TEXT_OFF: usize = 0xB50;
const UIPROMPT_MODE_OFF: usize = 0xC40;
const UIPROMPT_WORLD_MODE_OFF: usize = 0xCC0;
const UIPROMPT_ANCHOR_OFF: usize = 0xCD0;
const STD_MODE_PRESSED_BITS_OFF: usize = 0x10;
const STD_MODE_PROGRESS_OFF: usize = 0x14;

const FLAG_VISIBLE: u32 = 0;
const FLAG_SCRIPT: u32 = 1;
/// Verified in `CheckDistance` (`0x142237FE1: bt ecx, 0x10`): skips the Z-cone reject (`0x26`)
/// so tall trucks/SUVs or sloped driveways never suppress the trunk prompt.
const FLAG_IGNORE_Z_RANGE: u32 = 16;
/// Verified in `0x140507846: test byte ptr [rdx + 0xc3], 4` (byte +3, bit 2 = flag 26) and
/// `0x1422D5060` (`Is3DWorldPrompt` mask `[26, 41, 68, 76]`): routes to `CWorldPromptManager` + 3D widget.
const FLAG_WORLD_SPACE: u32 = 26;
/// Verified in `CWorldPromptManager::SyncToPromptSystem` (`0x1454D72D6: bt r14, 0x38`):
/// MUST be `true` for `CWorldPromptManager` to register the prompt into `CPromptSystem` (`0x14050A080`),
/// create the 3D floating widget (`0x1427F4C90`), and poll `CStandardPromptMode`. Clearing it automatically
/// unregisters the prompt from `CPromptSystem` while keeping its world-blip registration intact!
const FLAG_WORLD_PROMPT_ACTIVE: u32 = 56;
/// Verified in `0x1427F52B3` & `0x1406AD495`: `false` = visible prompt blip, `true` = suppressed/hidden blip.
const FLAG_WORLD_BLIP_HIDDEN: u32 = 57;
const FLAG_IGNORE_DISABLED_CONTROL: u32 = 61;
/// Verified in `0x141BBCABA: bt eax, 9` on `[prompt + 0xC8]` (64 + 9 = flag 73): uses `CWorldPoint` at `prompt + 0x60`.
const FLAG_USE_WORLD_POINT: u32 = 73;

/// Activation range in meters written to `params + 0x5C` / `0x60` (`prompt + 0xAC` / `0xB0`).
/// Verified in `GetPromptRange` (`0x142237E47: vmovss xmm0, [rsi + 0xac]`) -> `CheckDistance` (`0x142237EC0`):
/// `CUiPromptParams::ctor` leaves this at `0.0f`, which caused `CheckDistance` to reject the 3D prompt (`0x10`).
const WORLD_PROMPT_RANGE_M: f32 = 5.0;

const WARDROBE_CONTROL_HASHES: &[(&str, u32)] = &[
    ("INPUT_CONTEXT_X", 0xE3BF_959B),
    ("INPUT_CONTEXT_B", 0x3B24_C470),
    ("INPUT_FRONTEND_X", 0x6DB8_C62F),
];

#[repr(C, align(16))]
struct AlignedPromptParams {
    bytes: [u8; 0xC0],
}

#[repr(C, align(16))]
struct AlignedVec4([f32; 4]);

const WARDROBE_HOLD_MS: u64 = 450;
const HOLD_MAX_POLL_GAP_MS: u64 = 150;
#[derive(Default)]
struct HoldGate {
    target: usize,
    armed: bool,
    held_since: Option<u64>,
    last_poll: Option<u64>,
    fired: bool,
}
impl HoldGate {
    const fn new() -> Self { Self { target:0, armed:false, held_since:None, last_poll:None, fired:false } }
    fn cancel(&mut self) { *self = Self::new(); }
    fn poll(&mut self, target: usize, down: bool, now: u64) -> bool {
        let stale = self.last_poll.is_some_and(|last| now.checked_sub(last).is_none_or(|gap| gap > HOLD_MAX_POLL_GAP_MS));
        if target == 0 || target != self.target || stale {
            self.cancel();
            self.target = target;
        }
        self.last_poll = Some(now);
        if !down {
            self.armed = target != 0;
            self.held_since = None;
            self.fired = false;
            return false;
        }
        if !self.armed || self.fired { return false; }
        let since = *self.held_since.get_or_insert(now);
        if now.saturating_sub(since) < WARDROBE_HOLD_MS { return false; }
        self.fired = true;
        true
    }
}
fn game_focused() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() { return false; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == GetCurrentProcessId()
    }
}
// Same verified 1.0.2.1 native UIApp lookup used by vi-body/rva.rs.
// Only inspect active state; never close or consume any game's input/menu.
fn other_menu_active(b: usize) -> Option<bool> {
    let mgr = rd::<usize>(b + 0x0999_ABD8).filter(|&p| is_valid_ptr(p))?;
    let entries = rd::<usize>(mgr + 0x20).filter(|&p| is_valid_ptr(p))?;
    let count = rd::<u16>(mgr + 0x28)?;
    if count == 0 || count > 4096 { return None; }
    let f: unsafe extern "system" fn(usize, u16, u32) -> u8 = unsafe { std::mem::transmute(b + 0x0006_E5D0) };
    let apps = [0x01C4_6AD2, 0x8646_B488, 0xC44A_10D7, 0x4CE0_2008, 0x2848_F83F];
    Some(apps.into_iter().any(|h| unsafe { f(entries, count, h) != 0 }))
}
struct PromptState {
    init_attempted: bool,
    prologues_ok: bool,
    ptr: usize,
    visible: bool,
    shown_at_ms: u64,
    logged_active_state: bool,
    hold: HoldGate,

    last_pos: Vec3,
}

static STATE: Mutex<PromptState> = Mutex::new(PromptState {
    init_attempted: false,
    prologues_ok: false,
    ptr: 0,
    visible: false,
    shown_at_ms: 0,
    logged_active_state: false,
    hold: HoldGate::new(),

    last_pos: Vec3::ZERO,
});

fn verify_prologues(b: usize) -> bool {
    let checks: &[(&str, usize, &[u8])] = &[
        ("RAGE_ALLOC", RVA_RAGE_ALLOC, ENTRY_RAGE_ALLOC),
        ("UIPROMPT_PARAMS_CTOR", RVA_UIPROMPT_PARAMS_CTOR, ENTRY_UIPROMPT_PARAMS_CTOR),
        ("UIPROMPT_CTOR", RVA_UIPROMPT_CTOR, ENTRY_UIPROMPT_CTOR),
        ("UIPROMPT_SET_FLAG", RVA_UIPROMPT_SET_FLAG, ENTRY_UIPROMPT_SET_FLAG),
        ("UIPROMPT_SET_ENABLED", RVA_UIPROMPT_SET_ENABLED, ENTRY_UIPROMPT_SET_ENABLED),
        ("UIPROMPT_SET_ID", RVA_UIPROMPT_SET_ID, ENTRY_UIPROMPT_SET_ID),
        ("UIPROMPT_ADD_CONTROL", RVA_UIPROMPT_ADD_CONTROL, ENTRY_UIPROMPT_ADD_CONTROL),
        ("UIPROMPT_SET_STD_MODE", RVA_UIPROMPT_SET_STD_MODE, ENTRY_UIPROMPT_SET_STD_MODE),
        ("UIPROMPT_SET_TEXT_CSTR", RVA_UIPROMPT_SET_TEXT_CSTR, ENTRY_UIPROMPT_SET_TEXT_CSTR),
        ("UIPROMPT_AFTER_SET_TEXT", RVA_UIPROMPT_AFTER_SET_TEXT, ENTRY_UIPROMPT_AFTER_SET_TEXT),
        ("GET_WORLD_PROMPT_MGR", RVA_GET_WORLD_PROMPT_MGR, ENTRY_GET_WORLD_PROMPT_MGR),
        ("WORLD_PROMPT_REGISTER", RVA_WORLD_PROMPT_REGISTER, ENTRY_WORLD_PROMPT_REGISTER),
        ("WORLD_PROMPT_UPDATE_POS", RVA_WORLD_PROMPT_UPDATE_POS, ENTRY_WORLD_PROMPT_UPDATE_POS),
        ("WORLD_PROMPT_ON_CHANGE", RVA_WORLD_PROMPT_ON_CHANGE, ENTRY_WORLD_PROMPT_ON_CHANGE),
        ("UIPROMPT_SET_WORLD_POINT", RVA_UIPROMPT_SET_WORLD_POINT, ENTRY_UIPROMPT_SET_WORLD_POINT),
        ("CONTROL_HASH_TO_INPUT", RVA_CONTROL_HASH_TO_INPUT, ENTRY_CONTROL_HASH_TO_INPUT),
    ];
    let mut ok = true;
    for &(name, rva, expected) in checks {
        if !check_bytes(b + rva, expected) {
            log(&format!("prompt: prologue mismatch at {name} (+{rva:#x})"));
            ok = false;
        }
    }
    ok
}

fn get_world_prompt_mgr(b: usize) -> Option<usize> {
    let sys = rd::<usize>(b + RVA_PROMPT_SYSTEM_PTR)?;
    if !is_valid_ptr(sys) || rd::<u8>(sys + 0xE8) != Some(1) {
        return None;
    }
    let get_mgr: unsafe extern "win64" fn() -> usize =
        unsafe { core::mem::transmute(b + RVA_GET_WORLD_PROMPT_MGR) };
    let mgr = unsafe { get_mgr() };
    is_valid_ptr(mgr).then_some(mgr)
}

unsafe fn resolve_control_input(b: usize) -> Option<(&'static str, u16, u8)> {
    let lookup: unsafe extern "win64" fn(usize, *mut [u8; 4], u32) =
        unsafe { core::mem::transmute(b + RVA_CONTROL_HASH_TO_INPUT) };
    let map_ptr = b + RVA_CONTROL_HASH_MAP;
    for &(name, hash) in WARDROBE_CONTROL_HASHES {
        let mut out = [0u8; 4];
        unsafe { lookup(map_ptr, &mut out, hash) };
        let input_id = u16::from_le_bytes([out[0], out[1]]);
        let input_flag = out[2];
        if input_id != 0 && input_flag != 0 {
            return Some((name, input_id, input_flag));
        }
    }
    None
}

unsafe fn set_flag(b: usize, prompt: usize, flag_idx: u32, val: bool) {
    let f: unsafe extern "win64" fn(usize, u32, u8) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_FLAG) };
    unsafe { f(prompt, flag_idx, u8::from(val)) };
}

unsafe fn set_enabled(b: usize, prompt: usize, enabled: bool) {
    let f: unsafe extern "win64" fn(usize, u8) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_ENABLED) };
    unsafe { f(prompt, u8::from(enabled)) };
}

unsafe fn set_text_cstr(b: usize, prompt: usize, text: &str) {
    let Ok(cs) = CString::new(crate::sdk::language::tr(text).as_ref()) else { return };
    let set_cstr: unsafe extern "win64" fn(usize, *const i8) -> u8 =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_TEXT_CSTR) };
    let after: unsafe extern "win64" fn(usize, usize) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_AFTER_SET_TEXT) };
    let changed = unsafe { set_cstr(prompt + UIPROMPT_TEXT_OFF, cs.as_ptr()) };
    if changed != 0 {
        unsafe {
            let dirty = (prompt + UIPROMPT_DIRTY_OFF) as *mut u8;
            *dirty |= 2;
        }
    }
    unsafe { after(prompt, 0) };
}

/// Writes a direct 3D world-space `CWorldPoint` (`type = 4`, entity handle `0x1FFFF`, `[x, y, z, 0.0]`)
/// verified in `0x144FA06B0` -> `0x144FA0790`.
unsafe fn write_world_point(dst: *mut u8, pos: Vec3) {
    unsafe {
        std::ptr::write_bytes(dst, 0, 0x40);
        std::ptr::write_unaligned(dst as *mut [f32; 4], [pos.x, pos.y, pos.z, 0.0]);
        std::ptr::write_unaligned(dst.add(0x10) as *mut u32, 4u32);
        std::ptr::write_unaligned(dst.add(0x28) as *mut u32, 0x1FFFFu32);
    }
}

unsafe fn notify_world_prompt_change(b: usize, world_mgr: usize, prompt: usize) {
    let on_change: unsafe extern "win64" fn(usize, usize) =
        unsafe { core::mem::transmute(b + RVA_WORLD_PROMPT_ON_CHANGE) };
    unsafe { on_change(world_mgr, prompt) };
}

unsafe fn update_3d_anchor(b: usize, world_mgr: usize, prompt: usize, pos: Vec3) {
    let set_pt: unsafe extern "win64" fn(usize, u32, *const AlignedVec4, u8) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_WORLD_POINT) };
    let update_pos: unsafe extern "win64" fn(usize, usize, usize) =
        unsafe { core::mem::transmute(b + RVA_WORLD_PROMPT_UPDATE_POS) };
    let v = AlignedVec4([pos.x, pos.y, pos.z, 0.0]);
    unsafe {
        write_world_point((prompt + UIPROMPT_WORLD_POINT_OFF) as *mut u8, pos);
        set_pt(prompt + UIPROMPT_ANCHOR_OFF, 0, &v, 0);
        update_pos(world_mgr, prompt, prompt + UIPROMPT_WORLD_POINT_OFF);
        let dirty = (prompt + UIPROMPT_DIRTY_OFF) as *mut u8;
        *dirty |= 2;
    }
}

fn ensure_init(st: &mut PromptState, b: usize, initial_pos: Vec3) -> bool {
    if st.init_attempted {
        return st.prologues_ok && st.ptr != 0;
    }
    let Some(world_mgr) = get_world_prompt_mgr(b) else {
        return false;
    };
    st.init_attempted = true;
    st.prologues_ok = verify_prologues(b);
    if !st.prologues_ok {
        return false;
    }

    let Some((ctrl_name, input_id, input_flag)) = (unsafe { resolve_control_input(b) }) else {
        log("prompt: failed to resolve INPUT_CONTEXT_X control");
        return false;
    };

    let rage_alloc: unsafe extern "win64" fn(usize) -> usize =
        unsafe { core::mem::transmute(b + RVA_RAGE_ALLOC) };
    let prompt = unsafe { rage_alloc(UIPROMPT_SIZE) };
    if !is_valid_ptr(prompt) {
        log("prompt: rage_alloc(0xD00) failed");
        return false;
    }

    let mut params = AlignedPromptParams { bytes: [0u8; 0xC0] };
    let params_ctor: unsafe extern "win64" fn(*mut AlignedPromptParams) -> *mut AlignedPromptParams =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_PARAMS_CTOR) };
    let prompt_ctor: unsafe extern "win64" fn(usize, *const AlignedPromptParams) -> usize =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_CTOR) };
    let set_id: unsafe extern "win64" fn(usize, u64) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_ID) };
    let set_std_mode: unsafe extern "win64" fn(usize) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_STD_MODE) };
    let add_ctrl: unsafe extern "win64" fn(usize, u16, u8) -> u32 =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_ADD_CONTROL) };
    let set_pt: unsafe extern "win64" fn(usize, u32, *const AlignedVec4, u8) =
        unsafe { core::mem::transmute(b + RVA_UIPROMPT_SET_WORLD_POINT) };
    let register_world: unsafe extern "win64" fn(usize, usize, u32, u8) =
        unsafe { core::mem::transmute(b + RVA_WORLD_PROMPT_REGISTER) };

    unsafe {
        params_ctor(&mut params);
        // Pre-populate `params + 0x10` (`CWorldPoint`, copied to `prompt + 0x60` by `CUiPrompt::ctor`)
        write_world_point(params.bytes.as_mut_ptr().add(0x10), initial_pos);
        // Set activation range (`params + 0x5C` & `+0x60` -> `prompt + 0xAC` & `+0xB0`, read by `0x142237E47`).
        std::ptr::write_unaligned(params.bytes.as_mut_ptr().add(0x5C) as *mut f32, WORLD_PROMPT_RANGE_M);
        std::ptr::write_unaligned(params.bytes.as_mut_ptr().add(0x60) as *mut f32, WORLD_PROMPT_RANGE_M);
        prompt_ctor(prompt, &params);
        set_flag(b, prompt, FLAG_VISIBLE, false);
        set_flag(b, prompt, FLAG_SCRIPT, true);
        set_flag(b, prompt, FLAG_IGNORE_Z_RANGE, true);
        set_flag(b, prompt, FLAG_WORLD_SPACE, true);
        set_flag(b, prompt, FLAG_WORLD_PROMPT_ACTIVE, false);
        set_flag(b, prompt, FLAG_WORLD_BLIP_HIDDEN, true);
        set_flag(b, prompt, FLAG_IGNORE_DISABLED_CONTROL, true);
        set_flag(b, prompt, FLAG_USE_WORLD_POINT, true);
        set_id(prompt, PROMPT_ID_CAR_WARDROBE);
        set_std_mode(prompt);
        let ctrl_idx = add_ctrl(prompt, input_id, input_flag);
        set_text_cstr(b, prompt, "Wardrobe");
        set_enabled(b, prompt, false);
        let v = AlignedVec4([initial_pos.x, initial_pos.y, initial_pos.z, 0.0]);
        set_pt(prompt + UIPROMPT_ANCHOR_OFF, 0, &v, 0);
        std::ptr::write_volatile((prompt + UIPROMPT_WORLD_MODE_OFF) as *mut u32, 0u32);
        register_world(world_mgr, prompt, 0, 0);
        log(&format!(
            "prompt: registered 3D world-space CUiPrompt @ {prompt:#x} world_mgr={world_mgr:#x} ctrl={ctrl_name} (id={input_id:#x}, flag={input_flag:#x}, idx={ctrl_idx}) pos=({:.2},{:.2},{:.2})",
            initial_pos.x, initial_pos.y, initial_pos.z
        ));
    }

    st.ptr = prompt;
    st.last_pos = initial_pos;
    true
}

/// Shows or hides the 3D floating `"Wardrobe"` prompt at `world_pos` on the back of the car
/// and returns `true` once a continuous 450 ms hold completes.
/// Must be called on the Xbox title's script thread under `RVA_NATIVES_LOCK`.
pub fn update_and_poll(world_pos: Option<(usize, Vec3)>) -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    let Ok(mut st) = STATE.lock() else {
        return false;
    };

    let world_pos = world_pos.filter(|_| game_focused() && other_menu_active(b) == Some(false));
    match world_pos {
        Some((target, pos)) => {
            if !ensure_init(&mut st, b, pos) {
                return false;
            }
            if pos.dist(st.last_pos) > 0.03 {
                if let Some(world_mgr) = get_world_prompt_mgr(b) {
                    unsafe { update_3d_anchor(b, world_mgr, st.ptr, pos) };
                    st.last_pos = pos;
                }
            }
            if !st.visible {
                unsafe {
                    set_flag(b, st.ptr, FLAG_WORLD_BLIP_HIDDEN, false);
                    set_flag(b, st.ptr, FLAG_WORLD_PROMPT_ACTIVE, true);
                    set_flag(b, st.ptr, FLAG_VISIBLE, true);
                    set_enabled(b, st.ptr, true);
                    if let Some(world_mgr) = get_world_prompt_mgr(b) {
                        notify_world_prompt_change(b, world_mgr, st.ptr);
                    }
                }
                st.visible = true;
                st.shown_at_ms = now_ms();
                st.hold.cancel();

            }
            if !st.logged_active_state && now_ms().saturating_sub(st.shown_at_ms) >= 350 {
                st.logged_active_state = true;
                let rej = rd::<u32>(st.ptr + 0xBD8).unwrap_or(0xFFFF);
                let c7c = rd::<u8>(st.ptr + 0xC7C).unwrap_or(0);
                let wdg = rd::<u64>(st.ptr + 0xBF0).unwrap_or(0);
                let rng = rd::<f32>(st.ptr + 0xAC).unwrap_or(-1.0);
                log(&format!(
                    "prompt: live state rej={rej:#x} c7c={c7c:#x} widget={wdg:#x} range={rng:.1}m"
                ));
            }
            let down = rd::<usize>(st.ptr + UIPROMPT_MODE_OFF).filter(|&m| is_valid_ptr(m)).and_then(|mode| {
                let bits = rd::<u8>(mode + STD_MODE_PRESSED_BITS_OFF)?;
                let prog = rd::<f32>(mode + STD_MODE_PROGRESS_OFF)?;
                Some((bits & 1) != 0 || (prog.is_finite() && prog >= 0.95))
            });
            let Some(down) = down else { st.hold.cancel(); return false; };
            st.hold.poll(target, down, now_ms())
        }
        None => {
            st.hold.cancel();
            if st.ptr != 0 && st.visible {
                unsafe {
                    set_enabled(b, st.ptr, false);
                    set_flag(b, st.ptr, FLAG_VISIBLE, false);
                    set_flag(b, st.ptr, FLAG_WORLD_PROMPT_ACTIVE, false);
                    set_flag(b, st.ptr, FLAG_WORLD_BLIP_HIDDEN, true);
                    if let Some(world_mgr) = get_world_prompt_mgr(b) {
                        notify_world_prompt_change(b, world_mgr, st.ptr);
                    }
                }
                st.visible = false;
                st.hold.cancel();

            }
            false
        }
    }
}

pub fn hide() {
    let _ = update_and_poll(None);
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    #[test]
    fn tap_is_ignored_and_hold_fires_once_until_release() {
        let mut g = HoldGate::new();
        assert!(!g.poll(1,false,0));
        assert!(!g.poll(1,true,10));
        assert!(!g.poll(1,false,50));
        assert!(!g.poll(1,true,100));
        for t in [200,300,400,500,549] { assert!(!g.poll(1,true,t)); }
        assert!(g.poll(1,true,550));
        assert!(!g.poll(1,true,600));
        assert!(!g.poll(1,false,650));
        assert!(!g.poll(1,true,700));
        for t in [800,900,1000,1100] { assert!(!g.poll(1,true,t)); }
        assert!(g.poll(1,true,1150));
    }
    #[test]
    fn context_switch_focus_cancel_or_poll_gap_requires_new_release() {
        let mut g = HoldGate::new();
        assert!(!g.poll(1,true,0));
        assert!(!g.poll(1,false,10));
        assert!(!g.poll(1,true,20));
        assert!(!g.poll(2,true,30));
        assert!(!g.poll(2,true,130));
        g.cancel();
        assert!(!g.poll(2,true,140));
        assert!(!g.poll(2,false,150));
        assert!(!g.poll(2,true,160));
        assert!(!g.poll(2,true,600));
        assert!(!g.poll(2,true,700));
        assert!(!g.poll(2,false,750));
        assert!(!g.poll(2,true,800));
    }
}