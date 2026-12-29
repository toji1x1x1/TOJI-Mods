//! OStimGTA in TOJI's look. Its file is not changed: while the game runs, the few functions it draws
//! with are led here, and what it asks for becomes windows of `toji_ui`, in the colour of the menu.
//! That is also lighter than the hook's own drawing, which paints the whole screen on the processor.
//!
//! Only how it looks: what it shows and what its keys do stay its own.
//!
//! Its free camera asks Windows for the keys and does not look which window is in front. So those
//! questions are led here too: while another program is used, no key and no pad is down for it.

use std::collections::HashMap;
use std::ffi::{CStr, c_char};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use bbc_mods::{ostim, switches};
use toji_ui::Mark;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

pub const KEY: &str = "toji.ostim_look";
static ON: AtomicBool = AtomicBool::new(true);

type Led = (&'static str, &'static str, fn() -> usize, AtomicUsize);
const FROM: &str = "ViceHook.dll";
/// (The library, the name, ours, the one it had.)
static LED: [Led; 8] = [
    (FROM, "drawRect", || rect as *const () as usize, AtomicUsize::new(0)),
    (FROM, "drawText", || text as *const () as usize, AtomicUsize::new(0)),
    (FROM, "drawImage", || image as *const () as usize, AtomicUsize::new(0)),
    (FROM, "createTexture", || texture as *const () as usize, AtomicUsize::new(0)),
    (FROM, "showNotification", || notice as *const () as usize, AtomicUsize::new(0)),
    ("USER32.dll", "GetAsyncKeyState", || key_now as *const () as usize, AtomicUsize::new(0)),
    ("USER32.dll", "GetKeyState", || key_state as *const () as usize, AtomicUsize::new(0)),
    ("KERNEL32.dll", "GetProcAddress", || address as *const () as usize, AtomicUsize::new(0)),
];

#[derive(Default)]
struct Drawn {
    now: Vec<Mark>,
    shown: Vec<Mark>,
    /// Frames without anything.
    empty: u32,
}

static DRAWN: Mutex<Drawn> = Mutex::new(Drawn { now: Vec::new(), shown: Vec::new(), empty: 0 });
static FILES: Mutex<Option<HashMap<i32, Arc<str>>>> = Mutex::new(None);
/// More than it ever draws at once.
const MOST: usize = 4096;
/// It may leave out a frame now and then.
const EMPTY_FRAMES: u32 = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn install(group: &'static str) {
    switches::register(switches::Switch {
        group,
        key: "toji.ostim_on",
        label: "Use OStimGTA",
        help: "On: the start key talks to the person you look at, OStimGTA begins with a light pose, and Velvet plays no animations. Off: Velvet plays its own again, and the keys of OStimGTA do nothing.",
        get: ostim::on,
        set: ostim::set_on,
    });
    switches::register(switches::Switch {
        group,
        key: KEY,
        label: "TOJI Look",
        help: "Shows the menu and the panels of OStimGTA in the look and the color of TOJI Mods. Lighter for the game too.",
        get: || ON.load(Ordering::Relaxed),
        set: |on| ON.store(on, Ordering::Relaxed),
    });
    switches::register(switches::Switch {
        group,
        key: "toji.ostim_no_wash",
        label: "No Constant Washing (Bugfix)",
        help: "OStimGTA washes everybody in a scene once a second, which may make their clothes load again and again. On: only those who are dirty are washed. OStimGTA itself is not changed.",
        get: ostim::no_wash,
        set: ostim::set_no_wash,
    });
    // (A setting that was never saved is not set by `register`.)
    ostim::set_no_wash(ostim::no_wash());
    switches::register(switches::Switch {
        group,
        key: "toji.ostim_send_home",
        label: "Date Goes Home Afterwards",
        help: "When a scene of OStimGTA is over, the person you flirted with leaves, as with \"Send Vice City Date Home\".",
        get: intimacy::coexist::sends_home,
        set: intimacy::coexist::set_sends_home,
    });
}

fn ours() -> bool {
    ON.load(Ordering::Relaxed) && toji_ui::guest_works()
}

fn had(index: usize) -> usize {
    LED[index].3.load(Ordering::Acquire)
}

fn push(mark: Mark) {
    let mut drawn = lock(&DRAWN);
    if drawn.now.len() < MOST {
        drawn.now.push(mark);
    }
}

unsafe fn utf8<'a>(text: *const c_char) -> Option<std::borrow::Cow<'a, str>> {
    // SAFETY: the caller gives a text that ends in zero, or none.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy()).filter(|t| !t.is_empty())
}

fn sound(all: &[f32]) -> bool {
    all.iter().all(|v| v.abs() <= 16.0)
}

// SAFETY (of all that draw): the originals are of this form, in `sdk\main.h` of ViceHook, and are only
// called when the place of that name was found and held one.

unsafe extern "C" fn rect(x: f32, y: f32, w: f32, h: f32, color: u32) {
    if ours() {
        if w > 0.0 && h > 0.0 && color & 0xFF != 0 && sound(&[x, y, w, h]) {
            push(Mark::Box { at: [x, y, w, h], color });
        }
    } else if had(0) != 0 {
        let f: unsafe extern "C" fn(f32, f32, f32, f32, u32) = unsafe { std::mem::transmute(had(0)) };
        unsafe { f(x, y, w, h, color) };
    }
}

unsafe extern "C" fn text(text: *const c_char, x: f32, y: f32, size: f32, color: u32, align: i32) {
    if ours() {
        if let Some(text) = unsafe { utf8(text) }
            && size > 0.0
            && color & 0xFF != 0
            && sound(&[x, y, size])
        {
            push(Mark::Text { text: text.into_owned(), at: [x, y], size, color, align });
        }
    } else if had(1) != 0 {
        let f: unsafe extern "C" fn(*const c_char, f32, f32, f32, u32, i32) = unsafe { std::mem::transmute(had(1)) };
        unsafe { f(text, x, y, size, color, align) };
    }
}

unsafe extern "C" fn image(id: i32, x: f32, y: f32, w: f32, h: f32, strength: f32) {
    if ours() {
        let file = lock(&FILES).as_ref().and_then(|all| all.get(&id).cloned());
        if let Some(file) = file
            && w > 0.0
            && h > 0.0
            && strength > 0.0
            && sound(&[x, y, w, h])
        {
            push(Mark::Picture { file, at: [x, y, w, h], strength: strength.min(1.0) });
        }
    } else if had(2) != 0 {
        let f: unsafe extern "C" fn(i32, f32, f32, f32, f32, f32) = unsafe { std::mem::transmute(had(2)) };
        unsafe { f(id, x, y, w, h, strength) };
    }
}

unsafe extern "C" fn texture(path: *const c_char) -> i32 {
    if had(3) == 0 {
        return -1;
    }
    let f: unsafe extern "C" fn(*const c_char) -> i32 = unsafe { std::mem::transmute(had(3)) };
    let id = unsafe { f(path) };
    if id >= 0
        && let Some(path) = unsafe { utf8(path) }
    {
        lock(&FILES).get_or_insert_default().insert(id, path.as_ref().into());
    }
    id
}

unsafe extern "C" fn notice(message: *const c_char) {
    if ours()
        && let Some(message) = unsafe { utf8(message) }
        && toji_ui::show_toast("OStimGTA", &message, 4.0, false)
    {
        return;
    }
    if had(4) != 0 {
        let f: unsafe extern "C" fn(*const c_char) = unsafe { std::mem::transmute(had(4)) };
        unsafe { f(message) };
    }
}

// ------------------------------------------------------------------ keys and pads

type Key = unsafe extern "system" fn(i32) -> i16;
type PadState = unsafe extern "system" fn(u32, *mut [u8; 16]) -> u32;
type Address = unsafe extern "system" fn(HMODULE, *const u8) -> usize;
/// The two it looks up by name while it runs.
static WIN32U_KEY: AtomicUsize = AtomicUsize::new(0);
static XINPUT: AtomicUsize = AtomicUsize::new(0);
/// The pad as the hook has it.
static HOOK_PAD: AtomicUsize = AtomicUsize::new(0);

/// No key is down while another program is in front, the menu of TOJI has the keys, or it is switched off.
fn ask_key(f: usize, vk: i32) -> i16 {
    if f == 0 || !toji_ui::game_in_front() || ostim::deaf() {
        return 0;
    }
    // SAFETY: a function of Windows of this form.
    unsafe { std::mem::transmute::<usize, Key>(f)(vk) }
}

unsafe extern "system" fn key_now(vk: i32) -> i16 {
    ask_key(had(5), vk)
}

unsafe extern "system" fn key_state(vk: i32) -> i16 {
    ask_key(had(6), vk)
}

unsafe extern "system" fn key_win32u(vk: i32) -> i16 {
    ask_key(WIN32U_KEY.load(Ordering::Acquire), vk)
}

unsafe extern "system" fn pad(slot: u32, state: *mut [u8; 16]) -> u32 {
    const NOT_CONNECTED: u32 = 1167;
    let f = XINPUT.load(Ordering::Acquire);
    if f == 0 || !toji_ui::game_in_front() || ostim::deaf() {
        return NOT_CONNECTED;
    }
    // SAFETY: XInput's own function, asked with what we were asked with.
    unsafe { std::mem::transmute::<usize, PadState>(f)(slot, state) }
}

unsafe extern "C" fn hook_pad(state: *mut [u8; 12]) -> i32 {
    let f = HOOK_PAD.load(Ordering::Acquire);
    if f == 0 || ostim::deaf() {
        if !state.is_null() {
            // SAFETY: a place for the state of a pad, as the hook wants it.
            unsafe { state.write([0; 12]) };
        }
        return 0;
    }
    // SAFETY: the hook's own function (`controller.h`), asked with what we were asked with.
    unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut [u8; 12]) -> i32>(f)(state) }
}

unsafe extern "system" fn address(module: HMODULE, name: *const u8) -> usize {
    let f = had(7);
    if f == 0 {
        return 0;
    }
    // SAFETY: Windows' own function, asked with what we were asked with.
    let found = unsafe { std::mem::transmute::<usize, Address>(f)(module, name) };
    // (Below 0x10000 it is a number and not a text.)
    if found == 0 || (name as usize) < 0x1_0000 {
        return found;
    }
    // SAFETY: a text that ends in zero, as Windows wants it too.
    match unsafe { CStr::from_ptr(name.cast()) }.to_bytes() {
        b"NtUserGetAsyncKeyState" => {
            WIN32U_KEY.store(found, Ordering::Release);
            key_win32u as *const () as usize
        }
        b"XInputGetState" => {
            XINPUT.store(found, Ordering::Release);
            pad as *const () as usize
        }
        b"getPadState" => {
            HOOK_PAD.store(found, Ordering::Release);
            hook_pad as *const () as usize
        }
        _ => found,
    }
}

/// While it is in use only its own keys count: the game, Tequila and all the mods here hear none.
/// To be said again on every frame.
fn alone_with_it() {
    static KEPT: AtomicBool = AtomicBool::new(false);
    let busy = ostim::busy();
    if busy || KEPT.swap(busy, Ordering::AcqRel) {
        KEPT.store(busy, Ordering::Release);
        toji_ui::keep_game_out(busy);
        toji_ui::keep_menu_closed(busy);
    }
}

// ------------------------------------------------------------------ on every script frame

/// What it drew since the last frame is shown now.
pub fn on_frame() {
    lead();
    alone_with_it();
    watch_the_pace();
    let mut drawn = lock(&DRAWN);
    let now = std::mem::take(&mut drawn.now);
    if now.is_empty() {
        drawn.empty = drawn.empty.saturating_add(1);
        if drawn.empty == EMPTY_FRAMES && !drawn.shown.is_empty() {
            drawn.shown = Vec::new();
            toji_ui::show_guest(None);
        }
        return;
    }
    drawn.empty = 0;
    if now == drawn.shown {
        toji_ui::keep_guest();
    } else {
        toji_ui::show_guest(Some(&now));
        drawn.shown = now;
    }
}

/// Every ten seconds of a scene, how many frames the game makes. For comparing settings.
fn watch_the_pace() {
    static FRAMES: AtomicU32 = AtomicU32::new(0);
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    let mut since = lock(&SINCE);
    if !ostim::scene() {
        *since = None;
        return;
    }
    let from = *since.get_or_insert_with(|| {
        FRAMES.store(0, Ordering::Relaxed);
        Instant::now()
    });
    let frames = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    let seconds = from.elapsed().as_secs_f32();
    if seconds >= 10.0 {
        tracing::info!("ostim: {:.1} frames a second in this scene (TOJI look: {})", frames as f32 / seconds, ours());
        *since = None;
    }
}

// ------------------------------------------------------------------ leading the functions here

fn lead() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) || !ostim::found() || DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let name: Vec<u16> = "OStimGTA.asi".encode_utf16().chain([0]).collect();
    // SAFETY: a name that ends in zero; a module that is loaded and stays so.
    let led = unsafe {
        let module = GetModuleHandleW(name.as_ptr()) as usize;
        if module == 0 { 0 } else { lead_module(module) }
    };
    tracing::info!("ostim: {led} of its {} functions for drawing and keys are led here", LED.len());
}

/// # Safety
/// `module` is a loaded library of 64 bits.
unsafe fn lead_module(module: usize) -> usize {
    let mut led = 0;
    // SAFETY: Windows itself has read these tables to load it.
    unsafe {
        for (library, wanted, ours, had) in &LED {
            let Some((name, place)) = imports(module, library).into_iter().find(|(n, _)| n == wanted) else { continue };
            let at = place as *const AtomicUsize;
            let before = (*at).load(Ordering::Acquire);
            if before == 0 || before == ours() {
                continue;
            }
            let mut old = 0;
            if VirtualProtect(place as _, 8, PAGE_READWRITE, &mut old) == 0 {
                tracing::warn!("ostim: {name} cannot be led here");
                continue;
            }
            had.store(before, Ordering::Release);
            (*at).store(ours(), Ordering::Release);
            let mut none = 0;
            VirtualProtect(place as _, 8, old, &mut none);
            led += 1;
        }
    }
    led
}

/// The functions a module takes from another by name, and where it keeps their addresses.
///
/// # Safety
/// `module` is a loaded library of 64 bits.
unsafe fn imports(module: usize, from: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    // SAFETY: the tables every loaded library has.
    unsafe {
        let u32_at = |at: usize| (at as *const u32).read_unaligned() as usize;
        let text_at = |at: usize| CStr::from_ptr(at as *const c_char).to_string_lossy().into_owned();
        let header = module + u32_at(module + 0x3C);
        // (After the signature and the file header: magic 0x20B for 64 bits; the second directory.)
        if (module as *const u16).read_unaligned() != 0x5A4D || ((header + 24) as *const u16).read_unaligned() != 0x20B {
            return out;
        }
        let table = u32_at(header + 24 + 120);
        if table == 0 {
            return out;
        }
        for one in (module + table..).step_by(20) {
            let (names, name, places) = (u32_at(one), u32_at(one + 12), u32_at(one + 16));
            if name == 0 || places == 0 {
                break;
            }
            if names == 0 || !text_at(module + name).eq_ignore_ascii_case(from) {
                continue;
            }
            for i in 0.. {
                let entry = ((module + names + i * 8) as *const u64).read_unaligned();
                if entry == 0 {
                    break;
                }
                // (The highest bit: by number instead of by name.)
                if entry >> 63 == 0 {
                    out.push((text_at(module + entry as usize + 2), module + places + i * 8));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_of_a_loaded_program_are_read() {
        // SAFETY: this very program.
        let all = unsafe { imports(GetModuleHandleW(std::ptr::null()) as usize, "KERNEL32.dll") };
        assert!(all.len() > 10, "{}", all.len());
        let (_, place) = all.iter().find(|(n, _)| n == "GetModuleHandleW").expect("used right here");
        // SAFETY: its table of addresses.
        assert_ne!(unsafe { (*place as *const usize).read() }, 0);
        assert!(unsafe { imports(GetModuleHandleW(std::ptr::null()) as usize, "nothing.dll") }.is_empty());
    }

    #[test]
    fn no_key_is_down_while_another_window_is_in_front() {
        unsafe extern "system" fn down(_: i32) -> i16 {
            -1
        }
        let f = down as *const () as usize;
        assert_eq!(ask_key(0, 0x57), 0);
        assert_eq!(ask_key(f, 0x57), if toji_ui::game_in_front() { -1 } else { 0 });
        // SAFETY: looked up in this very program's kernel32, as OStimGTA does it.
        unsafe {
            let kernel = GetModuleHandleW("kernel32.dll\0".encode_utf16().collect::<Vec<_>>().as_ptr());
            assert_eq!(address(kernel, c"Sleep".as_ptr().cast()), 0);
            LED[7].3.store(windows_sys::Win32::System::LibraryLoader::GetProcAddress as *const () as usize, Ordering::Release);
            assert_ne!(address(kernel, c"Sleep".as_ptr().cast()), 0);
            assert_eq!(address(kernel, c"no such function".as_ptr().cast()), 0);
            let user = windows_sys::Win32::System::LibraryLoader::LoadLibraryW("win32u.dll\0".encode_utf16().collect::<Vec<_>>().as_ptr());
            assert_eq!(address(user, c"NtUserGetAsyncKeyState".as_ptr().cast()), key_win32u as *const () as usize);
            assert_ne!(WIN32U_KEY.load(Ordering::Acquire), 0);
            LED[7].3.store(0, Ordering::Release);
        }
    }

    #[test]
    fn switched_off_it_has_no_pad() {
        unsafe extern "C" fn pressed(state: *mut [u8; 12]) -> i32 {
            // SAFETY: the place given below.
            unsafe { state.write([1; 12]) };
            1
        }
        let mut state = [7; 12];
        // SAFETY: a place of that size, and a function of that form.
        unsafe {
            assert_eq!((hook_pad(&mut state), state), (0, [0; 12]));
            HOOK_PAD.store(pressed as *const () as usize, Ordering::Release);
            assert_eq!((hook_pad(&mut state), state), (1, [1; 12]));
            HOOK_PAD.store(0, Ordering::Release);
        }
    }

    #[test]
    fn what_it_draws_waits_for_the_frame() {
        // (Without a window the originals are asked, and there are none here: nothing happens.)
        assert!(!ours());
        // SAFETY: none of them has an original.
        unsafe {
            rect(0.0, 0.0, 1.0, 1.0, 0xFFFF_FFFF);
            text(c"a".as_ptr(), 0.0, 0.0, 0.1, 0xFFFF_FFFF, 0);
            image(1, 0.0, 0.0, 1.0, 1.0, 1.0);
            notice(c"a".as_ptr());
            assert_eq!(texture(c"a".as_ptr()), -1);
        }
        assert!(lock(&DRAWN).now.is_empty());
        for i in 0..MOST + 5 {
            push(Mark::Box { at: [i as f32, 0.0, 1.0, 1.0], color: 1 });
        }
        assert_eq!(std::mem::take(&mut lock(&DRAWN).now).len(), MOST);
        assert!(!sound(&[f32::NAN]) && !sound(&[f32::INFINITY]) && sound(&[0.0, 1.2]));
    }
}
