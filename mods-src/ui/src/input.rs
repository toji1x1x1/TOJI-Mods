//! While a window of ours is open, neither the game nor a mod reads the keyboard, the mouse or a pad.
//!
//! Tequila asks each frame which window is in front and reads nothing if there is none of the
//! game's. So for its library, and for this DLL, the question is answered with "none" meanwhile.
//! Only the addresses in their import tables change; no code does.
//!
//! During a scene ([`keep_game_out`]) only the mod that asked reads the keys, by [`real_key`]. The
//! game still knows that its window is in front, so that it keeps the mouse, but no key is down.

use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW, GetModuleHandleW,
    GetProcAddress, LoadLibraryW,
};
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowThreadProcessId, HHOOK, MSG, PM_REMOVE, SetWindowsHookExW, UnhookWindowsHookEx, WH_GETMESSAGE, WM_CHAR,
    GetClientRect, GetClassNameW, GetCursorPos, PostMessageW, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NULL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WindowFromPoint,
};
use windows::core::{PCSTR, PCWSTR, w};

static BLOCK: AtomicBool = AtomicBool::new(false);
static FOREGROUND: AtomicUsize = AtomicUsize::new(0);
static KEY: AtomicUsize = AtomicUsize::new(0);
static PAD: AtomicUsize = AtomicUsize::new(0);

/// Whether a window of ours has the input now.
pub fn blocking() -> bool {
    BLOCK.load(Ordering::Acquire)
}

pub(crate) fn block(on: bool) {
    BLOCK.store(on, Ordering::Release);
}

/// Until when (Windows' clock) only the mod that asked reads the keys.
static ALONE: AtomicU64 = AtomicU64::new(0);

fn alone() -> bool {
    let until = ALONE.load(Ordering::Acquire);
    // SAFETY: a plain question.
    until != 0 && unsafe { GetTickCount64() } < until
}

/// Keeps the keys and the pad from the game and from every other mod. To be said again all the
/// time: half a second after the last call the game has everything back, whatever happened.
pub fn keep_game_out(on: bool) {
    // SAFETY: a plain question.
    let now = unsafe { GetTickCount64() };
    ALONE.store(if on { now + 500 } else { 0 }, Ordering::Release);
}

/// Until when the menu's key does not open our menu.
static CLOSED: AtomicU64 = AtomicU64::new(0);

/// Another mod has all the keys now, the menu's too. To be said again all the time, like [`keep_game_out`].
pub fn keep_menu_closed(on: bool) {
    CLOSED.store(if on { tick() + 500 } else { 0 }, Ordering::Release);
}

pub(crate) fn menu_kept_closed() -> bool {
    let until = CLOSED.load(Ordering::Acquire);
    until != 0 && tick() < until
}

/// A question is shown while the game goes on: the keys that answer it are not the game's meanwhile.
static ANSWERS: AtomicBool = AtomicBool::new(false);
/// Those of the pad: to the left, to the right and down.
pub(crate) const PAD_ANSWERS: u16 = 0x000E;

pub(crate) fn keep_answers(on: bool) {
    ANSWERS.store(on, Ordering::Release);
}

/// 1 and 2, those of the number pad too, and Esc.
fn answers(vk: u32) -> bool {
    matches!(vk, 0x31 | 0x32 | 0x61 | 0x62 | 0x1B) && ANSWERS.load(Ordering::Acquire)
}

/// Until when the left and right mouse buttons, and the wheel, are not the game's.
static BUTTONS_KEPT: AtomicU64 = AtomicU64::new(0);
static WHEEL_KEPT: AtomicU64 = AtomicU64::new(0);

/// While the character dances nothing is hit or aimed at with the mouse, and the wheel may move the
/// camera instead of changing the weapon. The game's own menus keep both. To be said again all the
/// time, like [`keep_game_out`].
pub fn keep_mouse(buttons: bool, wheel: bool) {
    let until = tick() + 500;
    BUTTONS_KEPT.store(if buttons { until } else { 0 }, Ordering::Release);
    WHEEL_KEPT.store(if wheel { until } else { 0 }, Ordering::Release);
}

fn kept_now(until: &AtomicU64) -> bool {
    let until = until.load(Ordering::Acquire);
    until != 0 && !MENUS.load(Ordering::Acquire) && tick() < until
}

/// Whether the left and right mouse buttons are kept from the game now.
pub fn buttons_kept() -> bool {
    kept_now(&BUTTONS_KEPT)
}

/// Whether the key is down, for the mod that keeps the others out.
pub fn real_key(vk: i32) -> bool {
    // (Before the thread has begun nothing is redirected, and the plain function is right.)
    // SAFETY: a plain question.
    !blocking() && if KEY.load(Ordering::Acquire) != 0 { key(vk) } else { unsafe { GetAsyncKeyState(vk) < 0 } }
}

/// Whether the game's window is in front, for the mod that keeps the others out.
pub fn game_in_front() -> bool {
    if FOREGROUND.load(Ordering::Acquire) == 0 {
        // SAFETY: a plain question.
        return is_ours(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() });
    }
    !blocking() && is_ours(foreground())
}

type Foreground = unsafe extern "system" fn() -> *mut c_void;
type Key = unsafe extern "system" fn(i32) -> i16;
type PadState = unsafe extern "system" fn(u32, *mut Pad) -> u32;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Pad {
    pub packet: u32,
    pub buttons: u16,
    pub triggers: [u8; 2],
    pub left: [i16; 2],
    pub right: [i16; 2],
}

/// The window really in front.
pub(crate) fn foreground() -> HWND {
    let f = FOREGROUND.load(Ordering::Acquire);
    if f == 0 {
        return HWND::default();
    }
    // SAFETY: user32's own function.
    HWND(unsafe { std::mem::transmute::<usize, Foreground>(f)() })
}

pub(crate) fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: plain questions; no window has no process.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

/// Whether the key is really down.
pub(crate) fn key(vk: i32) -> bool {
    let f = KEY.load(Ordering::Acquire);
    // SAFETY: user32's own function.
    f != 0 && unsafe { std::mem::transmute::<usize, Key>(f)(vk) } < 0
}

/// The figure of the menu's key with Alt was pressed with it and is not up again yet.
static FIGURE: AtomicBool = AtomicBool::new(false);

/// The same for the key that hides the HUD.
static HUD_FIGURE: AtomicBool = AtomicBool::new(false);

/// Whether the menu's key is really down, Alt too if it goes with that. Asked again and again.
pub(crate) fn menu_key_down() -> bool {
    chord_down(crate::menu_key(), &FIGURE)
}

/// Whether the key that hides the HUD is really down, and not meant for a window of ours.
pub fn hud_key_down() -> bool {
    let chord = crate::hud_key();
    chord != 0 && !blocking() && KEY.load(Ordering::Acquire) != 0 && chord_down(chord, &HUD_FIGURE)
}

fn chord_down(chord: u32, figure: &AtomicBool) -> bool {
    let down = key((chord & 0xFF) as i32);
    if chord & crate::WITH_ALT == 0 {
        figure.store(false, Ordering::Release);
        return down;
    }
    let with = down && key(0x12);
    if with || !down {
        figure.store(with, Ordering::Release);
    }
    with
}

/// That figure is not the game's until it is up again, or the weapon would change.
fn figure_kept(vk: i32) -> bool {
    [(crate::menu_key(), &FIGURE), (crate::hud_key(), &HUD_FIGURE)].into_iter().any(|(chord, figure)| {
        chord & crate::WITH_ALT != 0 && (chord & 0xFF) as i32 == vk && (chord_down(chord, figure) || figure.load(Ordering::Acquire))
    })
}

/// All pads as one, really.
pub(crate) fn pad() -> Pad {
    let f = PAD.load(Ordering::Acquire);
    let mut all = Pad::default();
    if f == 0 {
        return all;
    }
    // SAFETY: XInput's own function.
    let f = unsafe { std::mem::transmute::<usize, PadState>(f) };
    // (Asking for a pad that is not there takes long: those are asked again only now and then.)
    static NEXT: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    for (slot, next) in NEXT.iter().enumerate() {
        let left = next.load(Ordering::Relaxed);
        if left > 0 {
            next.store(left - 1, Ordering::Relaxed);
            continue;
        }
        let mut one = Pad::default();
        if unsafe { f(slot as u32, &mut one) } != 0 {
            next.store(120, Ordering::Relaxed);
            continue;
        }
        all.buttons |= one.buttons;
        for i in 0..2 {
            if one.left[i].unsigned_abs() > all.left[i].unsigned_abs() {
                all.left[i] = one.left[i];
            }
        }
    }
    all
}

unsafe extern "system" fn no_foreground() -> *mut c_void {
    if blocking() { std::ptr::null_mut() } else { foreground().0 }
}

/// The same for our own mods, which read the pads by themselves.
unsafe extern "system" fn no_foreground_here() -> *mut c_void {
    if blocking() || alone() { std::ptr::null_mut() } else { foreground().0 }
}

unsafe extern "system" fn no_key(vk: i32) -> i16 {
    let f = KEY.load(Ordering::Acquire);
    if blocking() || alone() || f == 0 || answers(vk as u32) || figure_kept(vk) || (matches!(vk, 1 | 2) && buttons_kept()) {
        return 0;
    }
    unsafe { std::mem::transmute::<usize, Key>(f)(vk) }
}

/// The pad stays connected, but at rest.
unsafe extern "system" fn no_pad(slot: u32, state: *mut Pad) -> u32 {
    const NOT_CONNECTED: u32 = 1167;
    let f = PAD.load(Ordering::Acquire);
    if f == 0 {
        return NOT_CONNECTED;
    }
    let answer = unsafe { std::mem::transmute::<usize, PadState>(f)(slot, state) };
    if answer == 0 && (blocking() || alone()) && !state.is_null() {
        let packet = unsafe { (*state).packet };
        unsafe { state.write(Pad { packet, ..Pad::default() }) };
    } else if answer == 0 && ANSWERS.load(Ordering::Acquire) && !state.is_null() {
        unsafe { (*state).buttons &= !PAD_ANSWERS };
    }
    answer
}

// ------------------------------------------------------------------ the messages of the game's window

static WHEEL: AtomicI32 = AtomicI32::new(0);
/// The game shows a menu of its own now ([`Bridge::turn`]).
static MENUS: AtomicBool = AtomicBool::new(false);
static MENU_WHEEL: AtomicBool = AtomicBool::new(false);
static KEEP_CLICK: AtomicBool = AtomicBool::new(false);
static GAME: AtomicUsize = AtomicUsize::new(0);

/// Whether the wheel was turned in the game's own menu since the last call.
pub fn take_menu_wheel() -> bool {
    MENU_WHEEL.swap(false, Ordering::AcqRel)
}

/// Where the mouse is in the game's picture, 0 to 1 each way, while the game has the input.
pub fn pointer() -> Option<(f32, f32)> {
    let window = HWND(GAME.load(Ordering::Acquire) as *mut c_void);
    if window.is_invalid() || blocking() || alone() || !is_ours(foreground()) {
        return None;
    }
    let ((x, y), (w, h)) = inside(window)?;
    Some((x as f32 / w as f32, y as f32 / h as f32))
}

/// The game's window does not learn of presses of the left button meanwhile: they are handled elsewhere.
pub fn keep_left_click(on: bool) {
    KEEP_CLICK.store(on, Ordering::Release);
}
static RESERVED: AtomicU32 = AtomicU32::new(0);

/// How far the wheel was turned since the last call; 120 for each notch, up is more.
pub fn take_wheel() -> i32 {
    WHEEL.swap(0, Ordering::AcqRel)
}

/// Tequila does not learn that this key was pressed (it has uses of its own for some). 0: none.
pub fn reserve_key(vk: u32) {
    RESERVED.store(vk, Ordering::Release);
}

/// Looks at the messages of the window's thread before the window gets them. On our own thread, again and again.
pub(crate) fn watch(window: HWND) {
    thread_local!(static ON: std::cell::Cell<(u32, HHOOK)> = const { std::cell::Cell::new((0, HHOOK(std::ptr::null_mut()))) });
    let (thread, hook) = ON.get();
    // SAFETY: a hook on a thread of this program's, whose function stays loaded.
    unsafe {
        let wanted = GetWindowThreadProcessId(window, None);
        if wanted == 0 || wanted == thread {
            return;
        }
        if !hook.is_invalid() {
            let _ = UnhookWindowsHookEx(hook);
        }
        let new = SetWindowsHookExW(WH_GETMESSAGE, Some(message), None, wanted);
        if let Err(e) = &new {
            tracing::warn!("toji ui: the game's messages cannot be seen: {e}");
        }
        ON.set((wanted, new.unwrap_or_default()));
    }
}

unsafe extern "system" fn message(code: i32, removed: WPARAM, at: LPARAM) -> LRESULT {
    if code >= 0 && removed.0 as u32 & PM_REMOVE.0 != 0 {
        // SAFETY: Windows gives the message, which may be changed here.
        let m = unsafe { &mut *(at.0 as *mut MSG) };
        let pressed = matches!(
            m.message,
            WM_KEYDOWN | WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL
        );
        note(m);
        if m.message == WM_MOUSEWHEEL && !kept_now(&WHEEL_KEPT) {
            // (What is turned in a menu must not change the weapon after it.)
            if MENUS.load(Ordering::Acquire) {
                MENU_WHEEL.store(true, Ordering::Release);
            } else {
                WHEEL.fetch_add((m.wParam.0 >> 16 & 0xFFFF) as i16 as i32, Ordering::AcqRel);
            }
        }
        let reserved = m.message == WM_KEYDOWN && m.wParam.0 as u32 == RESERVED.load(Ordering::Acquire);
        // (As characters the figures are the same numbers; those of the number pad come as them, too.)
        let answer = matches!(m.message, WM_KEYDOWN | WM_CHAR) && answers(m.wParam.0 as u32);
        let kept = matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) && MENUS.load(Ordering::Acquire) && KEEP_CLICK.load(Ordering::Acquire);
        let dancing = match m.message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => buttons_kept(),
            WM_MOUSEWHEEL => kept_now(&WHEEL_KEPT),
            _ => false,
        };
        if reserved || answer || kept || dancing || (pressed && (alone() || blocking())) {
            m.message = WM_NULL;
        }
    }
    unsafe { CallNextHookEx(None, code, removed, at) }
}

// ------------------------------------------------------------------ what the game's window did not hear

/// Tequila learns of clicks in the game's menus, and of the wheel, only from its window's messages.
/// Where those do not come, though the mouse did it, they are handed to the window here.
const OURS: usize = 0x4000;
/// So long a message may take before it counts as lost.
const LATE_MS: u64 = 45;

static OWED: AtomicI32 = AtomicI32::new(0);
static OWED_AT: AtomicU64 = AtomicU64::new(0);
/// When the last message of each kind came by itself: moved, left, right, wheel.
static CAME: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn tick() -> u64 {
    // SAFETY: a plain question.
    unsafe { GetTickCount64() }
}

fn note(m: &MSG) {
    if m.wParam.0 & OURS != 0 {
        return;
    }
    let kind = match m.message {
        WM_MOUSEMOVE => 0,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => 1,
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => 2,
        WM_MOUSEWHEEL => 3,
        _ => return,
    };
    CAME[kind].store(tick(), Ordering::Release);
}

/// The mouse itself said that its wheel turned.
pub fn raw_wheel(turned: i32) {
    OWED.fetch_add(turned, Ordering::AcqRel);
    OWED_AT.store(tick(), Ordering::Release);
}

/// What to do about something the mouse did at `at`, if its message last came at `came`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Wait,
    Yes,
    No,
}

fn heard(at: u64, came: u64, now: u64) -> Heard {
    // (The message can also be there a moment before we see the button.)
    if came != 0 && came + 400 >= at {
        Heard::Yes
    } else if now < at + LATE_MS {
        Heard::Wait
    } else {
        Heard::No
    }
}

#[derive(Default)]
struct Pressed {
    down: bool,
    since: u64,
    /// Neither heard nor handed over yet.
    open: bool,
    handed: bool,
}

/// On our own thread, again and again.
#[derive(Default)]
pub(crate) struct Bridge {
    buttons: [Pressed; 2],
    at: Option<(i32, i32)>,
    told: [u32; 3],
}

impl Bridge {
    /// `menus`: the game shows a menu or its map now, and its clicks are to be looked after.
    pub(crate) fn turn(&mut self, game: Option<HWND>, menus: bool) {
        let now = tick();
        GAME.store(game.map_or(0, |g| g.0 as usize), Ordering::Release);
        MENUS.store(menus, Ordering::Release);
        let Some(game) = game.filter(|_| !blocking() && !alone()) else {
            OWED.store(0, Ordering::Release);
            *self = Self { told: self.told, ..Self::default() };
            return;
        };
        self.wheel(game, now);
        if !menus {
            (self.buttons, self.at) = (Default::default(), None);
            return;
        }
        let Some(((x, y), _)) = inside(game) else { return };
        let place = LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize);
        let real = [key(1), key(2)];
        let held = OURS | usize::from(real[0]) | usize::from(real[1]) << 1;
        if self.at.replace((x, y)).is_some_and(|before| before != (x, y)) && now > CAME[0].load(Ordering::Acquire) + 150 {
            post(game, WM_MOUSEMOVE, held, place);
        }
        for (i, down) in real.into_iter().enumerate() {
            let (says_down, says_up) = [(WM_LBUTTONDOWN, WM_LBUTTONUP), (WM_RBUTTONDOWN, WM_RBUTTONUP)][i];
            let b = &mut self.buttons[i];
            if down && !b.down {
                (b.since, b.open) = (now, true);
            }
            b.down = down;
            if b.open {
                match heard(b.since, CAME[i + 1].load(Ordering::Acquire), now) {
                    Heard::Wait => {}
                    Heard::Yes => {
                        b.open = false;
                        tell(&mut self.told[0], "a click in the game's menu came by itself", game);
                    }
                    Heard::No => {
                        (b.open, b.handed) = (false, true);
                        post(game, WM_MOUSEMOVE, held, place);
                        post(game, says_down, held, place);
                        tell(&mut self.told[1], "a click in the game's menu did not come and was handed over", game);
                    }
                }
            }
            if b.handed && !down {
                b.handed = false;
                post(game, says_up, OURS, place);
            }
        }
    }

    fn wheel(&mut self, game: HWND, now: u64) {
        let at = OWED_AT.load(Ordering::Acquire);
        if OWED.load(Ordering::Acquire) == 0 || now < at + LATE_MS {
            return;
        }
        let turned = OWED.swap(0, Ordering::AcqRel);
        if heard(at, CAME[3].load(Ordering::Acquire), now) == Heard::No && turned != 0 {
            let mut p = POINT::default();
            // SAFETY: a plain question.
            let _ = unsafe { GetCursorPos(&mut p) };
            let turned = turned.clamp(-1200, 1200) as i16 as u16 as usize;
            post(game, WM_MOUSEWHEEL, turned << 16 | OURS, LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as isize));
            tell(&mut self.told[2], "the wheel did not come and was handed over", game);
        }
    }
}

fn post(window: HWND, message: u32, wparam: usize, lparam: LPARAM) {
    // SAFETY: a message for the game's window, without anything that would have to live until it comes.
    let _ = unsafe { PostMessageW(Some(window), message, WPARAM(wparam), lparam) };
}

/// Where the mouse is in the window, if it is in it, and the window's size.
fn inside(window: HWND) -> Option<((i32, i32), (i32, i32))> {
    let (mut p, mut r) = (POINT::default(), RECT::default());
    // SAFETY: plain questions.
    let good = unsafe { GetCursorPos(&mut p).is_ok() && ScreenToClient(window, &mut p).as_bool() && GetClientRect(window, &mut r).is_ok() };
    (good && p.x >= 0 && p.y >= 0 && p.x < r.right && p.y < r.bottom).then_some(((p.x, p.y), (r.right, r.bottom)))
}

/// Says it in the log, the first few times, and what lies under the mouse.
fn tell(times: &mut u32, what: &str, game: HWND) {
    *times += 1;
    if *times > 5 {
        return;
    }
    let mut p = POINT::default();
    let mut name = [0u16; 64];
    // SAFETY: plain questions.
    let (under, n) = unsafe {
        let _ = GetCursorPos(&mut p);
        let under = WindowFromPoint(p);
        (under, GetClassNameW(under, &mut name))
    };
    let class = String::from_utf16_lossy(&name[..n.max(0) as usize]);
    tracing::info!("toji ui: {what} (under the mouse: {}, class {class})", if under == game { "the game" } else { "another window" });
}

/// Finds the functions and puts ours into the import tables. Returns how many places were changed.
pub(crate) fn install() -> usize {
    // SAFETY: libraries by name and their functions; the tables belong to loaded modules.
    unsafe {
        let find = |module: PCWSTR, name: PCSTR| {
            let module = GetModuleHandleW(module).or_else(|_| LoadLibraryW(module)).ok()?;
            GetProcAddress(module, name).map(|f| f as usize)
        };
        let user32 = w!("user32.dll");
        let (Some(front), Some(key)) =
            (find(user32, PCSTR(c"GetForegroundWindow".as_ptr().cast())), find(user32, PCSTR(c"GetAsyncKeyState".as_ptr().cast())))
        else {
            return 0;
        };
        FOREGROUND.store(front, Ordering::Release);
        KEY.store(key, Ordering::Release);
        PAD.store(find(w!("xinput1_4.dll"), PCSTR(c"XInputGetState".as_ptr().cast())).unwrap_or(0), Ordering::Release);

        let mut own = Default::default();
        let here = install as *const () as *const u16;
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let _ = GetModuleHandleExW(flags, PCWSTR(here), &mut own);
        let mut modules = vec![own.0 as usize];
        for name in [w!("tequila_native.dll"), PCWSTR::null()] {
            if let Ok(module) = GetModuleHandleW(name)
                && !modules.contains(&(module.0 as usize))
            {
                modules.push(module.0 as usize);
            }
        }
        let mut changed = 0;
        for module in modules.into_iter().filter(|&m| m != 0) {
            let front = if module == own.0 as usize { no_foreground_here } else { no_foreground };
            changed += patch(module, c"GetForegroundWindow", front as *const () as usize);
            changed += patch(module, c"GetAsyncKeyState", no_key as *const () as usize);
            if PAD.load(Ordering::Acquire) != 0 {
                changed += patch(module, c"XInputGetState", no_pad as *const () as usize);
            }
        }
        changed
    }
}

/// Puts `ours` wherever the module's import table has the function `name`.
unsafe fn patch(module: usize, name: &CStr, ours: usize) -> usize {
    let read = |at: usize| unsafe { (at as *const u32).read_unaligned() };
    unsafe {
        if (module as *const u16).read_unaligned() != 0x5A4D {
            return 0;
        }
        let head = module + read(module + 0x3C) as usize;
        if read(head) != 0x4550 || ((head + 24) as *const u16).read_unaligned() != 0x20B {
            return 0;
        }
        let size = read(head + 24 + 56) as usize;
        let table = read(head + 24 + 120) as usize;
        if table == 0 || table >= size {
            return 0;
        }
        let mut changed = 0;
        let mut entry = module + table;
        while read(entry + 12) != 0 {
            // (Without the table of names nothing says which function an address is.)
            let (names, slots) = (read(entry) as usize, read(entry + 16) as usize);
            entry += 20;
            if names == 0 || names >= size || slots >= size {
                continue;
            }
            for i in 0.. {
                let what = ((module + names + i * 8) as *const u64).read_unaligned();
                if what == 0 {
                    break;
                }
                if what >> 63 != 0 || what as usize >= size {
                    continue;
                }
                if CStr::from_ptr((module + what as usize + 2) as *const _) != name {
                    continue;
                }
                let slot = (module + slots + i * 8) as *mut usize;
                let mut old = PAGE_PROTECTION_FLAGS::default();
                if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old).is_ok() {
                    slot.write_volatile(ours);
                    let _ = VirtualProtect(slot.cast(), 8, old, &mut old);
                    changed += 1;
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    #[test]
    fn only_what_was_not_heard_is_handed_over() {
        assert_eq!(heard(1000, 0, 1010), Heard::Wait);
        assert_eq!(heard(1000, 1020, 1030), Heard::Yes);
        assert_eq!(heard(1000, 990, 1100), Heard::Yes);
        assert_eq!(heard(1000, 0, 1050), Heard::No);
        assert_eq!(heard(9000, 1000, 9050), Heard::No);
    }

    #[test]
    fn nobody_sees_a_window_in_front_while_ours_is_open() {
        // (Used here, so that this program's import table has them.)
        let ask = || unsafe { (GetForegroundWindow(), GetAsyncKeyState(0x07)) };
        let _ = ask();
        assert!(install() >= 2, "the import table was not found");
        assert_eq!(ask().0, foreground());
        block(true);
        assert!(blocking());
        assert_eq!(ask().0, HWND::default());
        assert_eq!(ask().1, 0);
        block(false);
        assert_eq!(ask().0, foreground());
        // During a scene, too, but the mod that asked still can.
        keep_game_out(true);
        assert_eq!(ask().0, HWND::default());
        assert_eq!(game_in_front(), is_ours(foreground()));
        keep_game_out(false);
        assert_eq!(ask().0, foreground());
        // A question beside the game takes only the keys that answer it.
        assert!(!answers(0x31));
        keep_answers(true);
        assert_eq!(ask().0, foreground());
        assert!(answers(0x31) && answers(0x1B) && !answers(0x57));
        keep_answers(false);
        // A dance takes the two buttons, for half a second at most, and never those of a menu.
        assert!(!buttons_kept());
        keep_mouse(true, false);
        assert!(buttons_kept() && !kept_now(&WHEEL_KEPT));
        MENUS.store(true, Ordering::Release);
        assert!(!buttons_kept());
        MENUS.store(false, Ordering::Release);
        assert!(!kept_now(&AtomicU64::new(1)));
        keep_mouse(false, false);
        assert!(!buttons_kept());
    }
}
