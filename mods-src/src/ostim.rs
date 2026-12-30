//! OStimGTA (github.com/charleskleinman/OStimGTA) is a mod of its own, unchanged and installed on
//! its own. It tells others through two environment variables of the game's process whether its
//! menu is open or a scene of it runs; as long as that is so, the mods here rest.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Instant, SystemTime};

const LOOK_MS: u64 = 100;
const KEY_MS: u64 = 2_000;
const PLUGIN: &str = "OStimGTA.asi";

/// Whether OStimGTA is the one that plays the scenes (the switch in its tab), and not Velvet.
static ON: AtomicBool = AtomicBool::new(true);
static DEAF: AtomicBool = AtomicBool::new(false);
/// TOJIHook reads this: "1" and OStimGTA is told of no key.
const DEAF_NAME: &str = "__TOJI_OSTIM_OFF";

static LOOKED_MS: AtomicU64 = AtomicU64::new(0);
static FOUND: AtomicBool = AtomicBool::new(false);
static MENU: AtomicBool = AtomicBool::new(false);
static SCENE: AtomicBool = AtomicBool::new(false);
/// When a scene was last seen, 0: never.
static SCENE_MS: AtomicU64 = AtomicU64::new(0);
/// So long after a scene the clothes it gives back are still arriving.
const DRESSING_MS: u64 = 1_500;

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1_000
}

fn module() -> Option<windows_sys::Win32::Foundation::HMODULE> {
    let name: Vec<u16> = PLUGIN.encode_utf16().chain([0]).collect();
    // SAFETY: a name that ends in zero.
    let at = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) };
    (!at.is_null()).then_some(at)
}

fn says(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

fn look() {
    let now = now_ms();
    let last = LOOKED_MS.load(Ordering::Acquire);
    if now.saturating_sub(last) < LOOK_MS || LOOKED_MS.compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    let found = module().is_some();
    if FOUND.swap(found, Ordering::AcqRel) != found {
        tracing::info!("ostim: OStimGTA is {}", if found { "here" } else { "not here any more" });
    }
    let (menu, scene) = (found && says("__OSTIMGTA_MENU_OPEN"), found && says("__OSTIMGTA_SCENE_ACTIVE"));
    if scene {
        SCENE_MS.store(now, Ordering::Release);
    }
    if (MENU.swap(menu, Ordering::AcqRel), SCENE.swap(scene, Ordering::AcqRel)) != (menu, scene) {
        tracing::info!("ostim: its menu is open={menu}, a scene of it runs={scene}");
    }
    tell_deaf();
}

fn is_deaf(on: bool, menu: bool, scene: bool) -> bool {
    !on && !menu && !scene
}

fn tell_deaf() {
    let deaf = is_deaf(on(), MENU.load(Ordering::Acquire), SCENE.load(Ordering::Acquire));
    if DEAF.swap(deaf, Ordering::AcqRel) != deaf {
        // SAFETY: Windows has a lock of its own for these.
        unsafe { std::env::set_var(DEAF_NAME, if deaf { "1" } else { "0" }) };
    }
}

/// TOJIHook reads this: "1" and OStimGTA washes nobody who is clean. (The game loads their look anew
/// for each wash, once a second.)
const NO_WASH_NAME: &str = "__TOJI_OSTIM_NOWASH";
static NO_WASH: AtomicBool = AtomicBool::new(true);

pub fn no_wash() -> bool {
    NO_WASH.load(Ordering::Acquire)
}

pub fn set_no_wash(on: bool) {
    NO_WASH.store(on, Ordering::Release);
    // SAFETY: Windows has a lock of its own for these.
    unsafe { std::env::set_var(NO_WASH_NAME, if on { "1" } else { "0" }) };
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

pub fn set_on(on: bool) {
    if ON.swap(on, Ordering::AcqRel) != on {
        tracing::info!("ostim: OStimGTA is switched {}", if on { "on" } else { "off" });
    }
    tell_deaf();
}

/// Switched off, no key and no pad reaches it. (What it still shows can always be closed first.)
pub fn deaf() -> bool {
    look();
    DEAF.load(Ordering::Acquire)
}

/// Whether it is loaded.
pub fn found() -> bool {
    look();
    FOUND.load(Ordering::Acquire)
}

/// Whether one of its scenes runs.
pub fn scene() -> bool {
    look();
    SCENE.load(Ordering::Acquire)
}

/// Whether the clothes are its own to change: during a scene, and until all are back on after it.
pub fn dresses() -> bool {
    scene() || lately(SCENE_MS.load(Ordering::Acquire), now_ms())
}

fn lately(last: u64, now: u64) -> bool {
    last != 0 && now.saturating_sub(last) < DRESSING_MS
}

/// Whether its menu is open or one of its scenes runs: keys, wheel and camera are its own then.
pub fn busy() -> bool {
    look();
    MENU.load(Ordering::Acquire) || SCENE.load(Ordering::Acquire)
}

// ------------------------------------------------------------------ its key

/// The key of its settings file, as the number Windows has for it. Only keys that others use too.
fn key_of(ini: &str) -> Option<u32> {
    let value = ini.lines().find_map(|line| {
        let (key, value) = line.trim_start_matches('\u{feff}').split_once('=')?;
        key.trim().eq_ignore_ascii_case("keyMenuStart").then_some(value)
    })?;
    let value = value.split(" ;").next()?.split(" #").next()?.trim().to_ascii_uppercase();
    if let Some(n) = value.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    if let Some(hex) = value.strip_prefix("0X") {
        return u32::from_str_radix(hex, 16).ok().filter(|k| (1..256).contains(k));
    }
    let mut all = value.chars();
    match (all.next(), all.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c as u32),
        _ => None,
    }
}

fn settings_file() -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    // SAFETY: the buffer and its length.
    let n = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(module()?, path.as_mut_ptr(), path.len() as u32) } as usize;
    (n > 0 && n < path.len()).then(|| PathBuf::from(String::from_utf16_lossy(&path[..n])).with_file_name("OStimGTA.ini"))
}

/// The key that opens its menu, if it is here and that key is one of those known above.
pub fn menu_key() -> Option<u32> {
    static LOOKED: AtomicU64 = AtomicU64::new(0);
    static KEY: AtomicU32 = AtomicU32::new(0);
    if !found() || !on() {
        return None;
    }
    let (now, last) = (now_ms(), LOOKED.load(Ordering::Acquire));
    if (last == 0 || now.saturating_sub(last) >= KEY_MS) && LOOKED.compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        let key = file().look(now).and_then(|text| key_of(&text)).unwrap_or(0);
        if KEY.swap(key, Ordering::AcqRel) != key {
            tracing::info!("ostim: the key of its menu is {key:#x}");
        }
    }
    Some(KEY.load(Ordering::Acquire)).filter(|&k| k != 0)
}

/// The key of its menu as it is shown, for those keys that are known here.
pub fn menu_key_name() -> Option<String> {
    name_of(menu_key()?)
}

fn name_of(key: u32) -> Option<String> {
    match key {
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(String::from),
        _ => None,
    }
}

// ------------------------------------------------------------------ a light beginning

/// The beginning of its table of functions for other mods (`sdk\ostim_external_api.h`, version 1).
#[repr(C)]
struct Api {
    size: u32,
    version: u32,
    /// GetApiVersion to ValidateSceneRequest; not used here.
    others: [usize; 10],
    start_scene: Option<unsafe extern "C" fn(*const std::ffi::c_char) -> u64>,
}

fn api() -> Option<&'static Api> {
    // SAFETY: a name that ends in zero, in a module that is loaded; the function is of this form.
    unsafe {
        let get = windows_sys::Win32::System::LibraryLoader::GetProcAddress(module()?, c"OStimGTA_GetExternalApi".as_ptr().cast())?;
        let get: unsafe extern "C" fn(u32) -> *const Api = std::mem::transmute(get);
        get(1).as_ref().filter(|a| a.version == 1 && a.size as usize >= size_of::<Api>() && a.start_scene.is_some())
    }
}

/// Whether it can be asked to begin.
pub fn can_begin() -> bool {
    on() && found() && api().is_some()
}

/// All that is ever begun from here: its own quiet poses, in which the clothes stay on. Dances,
/// embraces and all the rest are chosen in its own menu. (Its embraces count as more than a pose
/// there, and the clothes would come off by themselves.)
const LIGHT_MF: &[&str] = &["OStim2PStandingApartMF", "OStim2PBothLyingMF", "OStim2PStandingApartFemaleBehindMF"];
const LIGHT_FF: &[&str] = &["OStim2PStandingCloseFF", "OStim2PSittingFF"];
const LIGHT_MM: &[&str] = &["OStim2PStandingApartMM"];
/// Simple kisses, standing. (By its own setting the outer clothes may come off then.) It has them
/// for a man and a woman only; for others the quiet poses stay.
const KISS_MF: &[&str] = &["OStim2PStandingHandHoldingKissMF", "OStim2PStandingKissMF", "OStim2PStandingKissEmbraceMF"];

/// One of them by chance, another one than the last time if there is one.
fn light(women: usize, kiss: bool, chance: usize, last: Option<&str>) -> &'static str {
    let all = [LIGHT_MM, if kiss { KISS_MF } else { LIGHT_MF }, LIGHT_FF][women.min(2)];
    let one = all[chance % all.len()];
    if last == Some(one) { all[(chance + 1) % all.len()] } else { one }
}

/// Asks OStimGTA to begin one of its quiet poses, or a kiss, with the player and somebody who has said yes.
/// Gives its name, or none if it does not take the request.
pub fn begin_light(other: [u64; 2], women: usize, kiss: bool, chance: usize) -> Option<&'static str> {
    static LAST: Mutex<Option<&'static str>> = Mutex::new(None);
    if !found() || scene() {
        return None;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let name = light(women, kiss, chance, *last);
    let request = std::ffi::CString::new(request(other, name)).ok()?;
    // SAFETY: its own function, which copies the text.
    let taken = unsafe { (api()?.start_scene?)(request.as_ptr()) } != 0;
    *last = Some(name);
    taken.then_some(name)
}

fn request([a, b]: [u64; 2], name: &str) -> String {
    format!(r#"{{"participants":["player","{a:016x}{b:016x}"],"animation":"{name}","agreed":true,"origin":"toji"}}"#)
}

// ------------------------------------------------------------------ its settings file

/// It reads its settings file only when the game starts, and writes the whole of it from what it
/// has in mind whenever something is changed in its own menu. So what is changed here counts from
/// the next start, and is put back in when it writes the file meanwhile.
#[derive(Default)]
struct File {
    /// As OStimGTA has it now: the file as it was last written by it.
    running: Option<String>,
    /// What is asked for here: (section, key, value).
    wanted: Vec<(&'static str, &'static str, String)>,
    /// What was written from here last.
    ours: Option<String>,
    seen: Option<SystemTime>,
    asked_ms: u64,
    unsaved: bool,
}

const SETTLED_MS: u64 = 1_000;
const WRITE_MS: u64 = 400;

fn file() -> std::sync::MutexGuard<'static, File> {
    static FILE: Mutex<File> = Mutex::new(File { running: None, wanted: Vec::new(), ours: None, seen: None, asked_ms: 0, unsaved: false });
    FILE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the value of a line is, without the remark behind it.
fn value_in(line: &str) -> Option<(&str, std::ops::Range<usize>)> {
    let line = line.trim_end();
    let eq = line.find('=')?;
    let rest = &line[eq + 1..];
    let end = [" ;", " #"].iter().filter_map(|s| rest.find(s)).min().unwrap_or(rest.len());
    let value = &rest[..end];
    let from = eq + 1 + (value.len() - value.trim_start().len());
    Some((line[..eq].trim(), from..from + value.trim().len()))
}

fn section_of(line: &str) -> Option<&str> {
    line.trim_start_matches('\u{feff}').trim().strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

/// Where the value is in the whole text.
fn find(text: &str, section: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let (mut inside, mut at, mut last) = (false, 0, None);
    for line in text.split_inclusive('\n') {
        if let Some(s) = section_of(line) {
            inside = s.eq_ignore_ascii_case(section);
        } else if inside
            && !line.trim_start().starts_with([';', '#'])
            && let Some((name, r)) = value_in(line)
            && name.eq_ignore_ascii_case(key)
        {
            // (Of a key that is there twice OStimGTA keeps the last.)
            last = Some(at + r.start..at + r.end);
        }
        at += line.len();
    }
    last
}

fn value_of<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    find(text, section, key).map(|r| &text[r])
}

/// The text with one value changed; all the rest stays as it is.
fn with_value(text: &str, section: &str, key: &str, value: &str) -> String {
    if let Some(r) = find(text, section, key) {
        return format!("{}{value}{}", &text[..r.start], &text[r.end..]);
    }
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        if section_of(line).is_some_and(|s| s.eq_ignore_ascii_case(section)) {
            let gap = if line.ends_with('\n') { "" } else { end };
            return format!("{}{gap}{key}={value}{end}{}", &text[..at], &text[at..]);
        }
    }
    let gap = if text.is_empty() || text.ends_with('\n') { "" } else { end };
    format!("{text}{gap}[{section}]{end}{key}={value}{end}")
}

impl File {
    /// The file was written by somebody else than us.
    fn written(&mut self, text: String) {
        if self.ours.as_ref() == Some(&text) {
            return;
        }
        if let Some(before) = &self.running {
            // (What was changed in its own menu meanwhile counts more than what was asked for here.)
            self.wanted.retain(|(s, k, _)| value_of(before, s, k) == value_of(&text, s, k));
        }
        self.wanted.retain(|(s, k, v)| value_of(&text, s, k) != Some(v.as_str()));
        self.unsaved = !self.wanted.is_empty();
        self.running = Some(text);
    }

    fn to_write(&self) -> Option<String> {
        let running = self.running.as_ref()?;
        Some(self.wanted.iter().fold(running.clone(), |text, (s, k, v)| with_value(&text, s, k, v)))
    }

    /// Reads the file if it changed, writes what waits to be written, and gives what counts now.
    fn look(&mut self, now: u64) -> Option<String> {
        let path = settings_file()?;
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if changed.is_some() && changed != self.seen {
            // (It may be in the middle of writing it.)
            let settled = changed.and_then(|c| c.elapsed().ok()).is_none_or(|age| age.as_millis() as u64 >= SETTLED_MS);
            if !settled {
                return self.running.clone();
            }
            match std::fs::read(&path).map(String::from_utf8) {
                Ok(Ok(text)) => self.written(text),
                _ => tracing::warn!("ostim: its settings file cannot be read as text"),
            }
            self.seen = changed;
        }
        if self.unsaved && changed.is_some() && now.saturating_sub(self.asked_ms) >= WRITE_MS {
            self.unsaved = false;
            if let Some(text) = self.to_write() {
                // (First beside it: the file is never there by half.)
                let beside = path.with_extension("ini.toji");
                match std::fs::write(&beside, &text).and_then(|()| std::fs::rename(&beside, &path)) {
                    Ok(()) => {
                        tracing::info!("ostim: {} settings of it wait for the next start", self.wanted.len());
                        self.ours = Some(text);
                        self.seen = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&beside);
                        tracing::warn!("ostim: its settings file was not written: {e}");
                    }
                }
            }
        }
        self.running.clone()
    }

    fn ask(&mut self, setting: &Setting, value: String, now: u64) {
        self.wanted.retain(|(_, k, _)| *k != setting.key);
        let counts = self.running.as_deref().and_then(|t| value_of(t, setting.section, setting.key)).unwrap_or(setting.usual);
        if setting.kind.index_of(counts) != setting.kind.index_of(&value) {
            self.wanted.push((setting.section, setting.key, value));
        }
        (self.unsaved, self.asked_ms) = (true, now);
    }
}

// ------------------------------------------------------------------ the settings shown in TOJI's menu

pub enum SettingKind {
    Switch,
    /// From, to, step, and how it is shown.
    Slider(f32, f32, f32, fn(f32) -> String),
    /// (In the file, shown.)
    Choice(&'static [(&'static str, &'static str)]),
}

pub struct Setting {
    section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: SettingKind,
    /// What OStimGTA takes where the file says nothing.
    usual: &'static str,
}

impl SettingKind {
    pub fn steps(&self) -> usize {
        match self {
            Self::Switch => 1,
            Self::Slider(from, to, step, _) => ((to - from) / step).round() as usize,
            Self::Choice(all) => all.len() - 1,
        }
    }

    /// None for a choice that is not in the list.
    fn index_of(&self, value: &str) -> Option<usize> {
        match self {
            Self::Switch => Some(["1", "true", "yes", "on"].iter().any(|v| value.eq_ignore_ascii_case(v)) as usize),
            Self::Slider(from, to, step, _) => {
                let v: f32 = value.parse().ok().filter(|v: &f32| v.is_finite())?;
                Some(((v.clamp(*from, *to) - from) / step).round() as usize)
            }
            Self::Choice(all) => all.iter().position(|(v, _)| v.eq_ignore_ascii_case(value)),
        }
    }

    fn value_at(&self, index: usize) -> String {
        let index = index.min(self.steps());
        match self {
            Self::Switch => (index != 0).to_string(),
            Self::Slider(from, _, step, _) => format!("{:.2}", from + step * index as f32),
            Self::Choice(all) => all[index].0.to_owned(),
        }
    }
}

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}
fn meters(v: f32) -> String {
    format!("{v:.0} m")
}
fn seconds(v: f32) -> String {
    format!("{v:.0} s")
}
fn degrees(v: f32) -> String {
    format!("{v:.0}°")
}
fn speed(v: f32) -> String {
    format!("{v:.1} m/s")
}

const fn setting(section: &'static str, key: &'static str, usual: &'static str, label: &'static str, help: &'static str, kind: SettingKind) -> Setting {
    Setting { section, key, label, help, kind, usual }
}

/// Keys, language, sound, camera, light and controller. All the rest is in its own menu.
/// One more line here is one more setting in the menu.
pub static SETTINGS: &[Setting] = &[
    setting("Keys", "keyMenuStart", "VK_OEM_1", "OStimGTA Menu Key", "Opens the menu of OStimGTA. With F8 here, the start key of Velvet becomes F11.",
        SettingKind::Choice(&[("VK_OEM_1", ";"), ("F8", "F8"), ("F7", "F7"), ("F3", "F3"), ("F4", "F4")])),
    setting("Gameplay", "language", "auto", "OStimGTA Language", "The language of the menu of OStimGTA.",
        SettingKind::Choice(&[("auto", "Auto"), ("en", "English"), ("pt", "Português"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"), ("it", "Italiano"), ("pl", "Polski"), ("ru", "Русский"), ("ko", "한국어"), ("ja", "日本語"), ("zh-cn", "简体中文"), ("zh-tw", "繁體中文")])),
    setting("HUD", "showKeyHints", "true", "Show Key Hints", "Shows on the screen which keys OStimGTA uses.", SettingKind::Switch),
    setting("Gameplay", "npcSearchRadius", "12", "Search Distance for People", "How far OStimGTA looks for somebody near you.", SettingKind::Slider(4.0, 40.0, 1.0, meters)),
    setting("Gameplay", "furnitureSearchRadius", "6", "Search Distance for Furniture", "How far OStimGTA looks for furniture.", SettingKind::Slider(2.0, 20.0, 1.0, meters)),
    setting("Gameplay", "autoUseFurniture", "false", "Use Furniture by Itself", "Chooses furniture near you without asking.", SettingKind::Switch),
    setting("Gameplay", "suppressWantedInScene", "true", "No Police During a Scene", "The wanted level rests while a scene of OStimGTA runs.", SettingKind::Switch),
    setting("Gameplay", "resetPositionOnEnd", "true", "Back to the Place Before", "At the end everybody returns to where they were.", SettingKind::Switch),
    // (Each step loads the whole look anew: in steps the character blinks three times.)
    setting("Undressing", "vsuMode", "1", "Clothes Come Off", "All at once: the look is loaded only one time. In steps: up to three times. For all at once, turn off Only What Is Needed too.",
        SettingKind::Choice(&[("0", "All at Once"), ("1", "In Steps")])),
    setting("Undressing", "partialUndressing", "true", "Only What Is Needed", "Takes off only what a scene asks for, one piece after another.", SettingKind::Switch),
    setting("Undressing", "redressOnEnd", "true", "Dress Again at the End", "At the end everybody has their clothes back.", SettingKind::Switch),
    setting("Audio", "enableAudio", "true", "OStimGTA Sound", "All the sounds of OStimGTA.", SettingKind::Switch),
    setting("Audio", "audioVolume", "0.75", "OStimGTA Volume", "The volume of all its sounds.", SettingKind::Slider(0.0, 1.0, 0.05, percent)),
    setting("Facial", "enableAutoEyeContact", "true", "Eye Contact", "People look at each other.", SettingKind::Switch),
    setting("Camera", "freeCamAutoOnStart", "false", "Start with the Free Camera", "The free camera is on from the start.", SettingKind::Switch),
    setting("Camera", "freeCamSpeed", "3", "Free Camera Speed", "How fast the free camera moves.", SettingKind::Slider(0.5, 15.0, 0.5, speed)),
    setting("Camera", "freeCamFov", "55", "Free Camera Field of View", "A smaller angle brings the picture closer.", SettingKind::Slider(25.0, 100.0, 5.0, degrees)),
    setting("Camera", "cinematicAutoOnStart", "false", "Start with the Cinematic Camera", "The camera changes its place by itself from the start.", SettingKind::Switch),
    setting("Camera", "cinematicCutIntervalSec", "9", "Time Between Cuts", "How long the cinematic camera stays in one place.", SettingKind::Slider(3.0, 30.0, 1.0, seconds)),
    setting("Camera", "cinematicHandheld", "0.7", "Handheld Camera Sway", "How much the cinematic camera sways.", SettingKind::Slider(0.0, 1.5, 0.05, percent)),
    setting("Camera", "cinematicWallAvoid", "true", "Keep the Camera Out of Walls", "The cinematic camera comes closer where a wall is in the way.", SettingKind::Switch),
    setting("Lighting", "autoLightMode", "1", "Extra Light", "Lights of its own. Automatic: at night and indoors.", SettingKind::Choice(&[("0", "Off"), ("1", "Auto"), ("2", "Always On")])),
    setting("Lighting", "autoLightPreset", "0", "Color of the Light", "The color of the extra light.",
        SettingKind::Choice(&[("0", "Neutral"), ("1", "Warm Sunset"), ("2", "Vice Neon"), ("3", "Moonlight"), ("4", "Candle")])),
    setting("Lighting", "autoLightIntensity", "1.35", "Strength of the Light", "How bright the extra light is.", SettingKind::Slider(0.2, 4.0, 0.05, percent)),
    setting("PhotoMode", "dofEnabled", "false", "Blurred Background", "Blurs what is far away in photo mode and with the free camera.", SettingKind::Switch),
    setting("PhotoMode", "dofStrength", "0.65", "Strength of the Blur", "How much the background is blurred.", SettingKind::Slider(0.0, 1.0, 0.05, percent)),
    setting("Gamepad", "gamepadEnabled", "true", "OStimGTA with a Controller", "Lets OStimGTA be used with a controller.", SettingKind::Switch),
    setting("Gamepad", "gamepadMenuChord", "LB+RB", "Controller Buttons for the Menu", "The buttons that open the menu of OStimGTA together.",
        SettingKind::Choice(&[("LB+RB", "LB + RB"), ("LB+DPAD_DOWN", "LB + D-Pad ↓"), ("LB+BACK", "LB + View"), ("L3+R3", "L3 + R3")])),
    setting("Gamepad", "gamepadStickSensitivity", "1", "Camera Stick Sensitivity", "For the cameras of OStimGTA.", SettingKind::Slider(0.25, 3.0, 0.25, percent)),
    setting("Gamepad", "gamepadInvertY", "false", "Invert the Camera Stick", "Up and down the other way round, for the cameras of OStimGTA.", SettingKind::Switch),
];

/// What the menu shows of one setting.
pub struct Shown {
    pub setting: &'static Setting,
    /// None while the file has something that is not in the list.
    pub index: Option<usize>,
    /// Counts only from the next start of the game.
    pub waits: bool,
}

/// All the settings above as they are, or none while OStimGTA is not here or has no file yet.
pub fn settings() -> Vec<Shown> {
    if !found() {
        return Vec::new();
    }
    let mut file = file();
    let Some(text) = file.look(now_ms()) else { return Vec::new() };
    let shown = |setting: &'static Setting| {
        let asked = file.wanted.iter().find(|(_, k, _)| *k == setting.key).map(|(.., v)| v.as_str());
        let value = asked.or_else(|| value_of(&text, setting.section, setting.key)).unwrap_or(setting.usual);
        Shown { setting, index: setting.kind.index_of(value), waits: asked.is_some() }
    };
    SETTINGS.iter().map(shown).collect()
}

/// Changes one of them, by its key and index. False if there is no such setting.
pub fn change(key: &str, index: usize) -> bool {
    let Some(setting) = SETTINGS.iter().find(|s| s.key == key) else { return false };
    if found() && index <= setting.kind.steps() {
        file().ask(setting, setting.kind.value_at(index), now_ms());
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_key_is_read_as_it_writes_it() {
        assert_eq!(key_of("[Keys]\nkeyMenuStart=F8 ; ';' (RU) - tap: menu/2P start\nkeyEndScene=VK_END\n"), Some(0x77));
        assert_eq!(key_of("\u{feff}KEYMENUSTART = f11\r\n"), Some(0x7A));
        assert_eq!(key_of("keyMenuStart=0x77\n"), Some(0x77));
        assert_eq!(key_of("keyMenuStart=K ; x\n"), Some(b'K' as u32));
        assert_eq!(key_of("keyMenuStart=VK_OEM_1 ; ';'\n"), None);
        assert_eq!(key_of("keyMenuStart=F99\n"), None);
        assert_eq!(key_of("keyFreeCam=F8\n"), None);
    }

    const INI: &str = "; x\r\n[Keys]\r\nkeyMenuStart=VK_OEM_1 ; ';' - tap\r\nkeyEndScene=VK_END ; End\r\n\r\n[Audio]\r\naudioVolume=0.75\r\n\r\n[Paths]\r\ndataDir=\r\n";

    #[test]
    fn one_value_changes_and_the_rest_stays() {
        let text = with_value(INI, "keys", "KEYMENUSTART", "F8");
        assert_eq!(text, INI.replace("VK_OEM_1", "F8"));
        assert_eq!(value_of(&text, "Keys", "keyMenuStart"), Some("F8"));
        // The same name in another section is another setting.
        assert_eq!(value_of(INI, "Audio", "keyMenuStart"), None);
        assert_eq!(with_value(INI, "Audio", "enableAudio", "false"), INI.replace("[Audio]\r\n", "[Audio]\r\nenableAudio=false\r\n"));
        assert_eq!(with_value(INI, "HUD", "showKeyHints", "true"), format!("{INI}[HUD]\r\nshowKeyHints=true\r\n"));
        assert_eq!(with_value("", "Keys", "a", "1"), "[Keys]\na=1\n");
        assert_eq!(with_value("[Keys]", "Keys", "a", "1"), "[Keys]\na=1\n");
        assert_eq!(with_value(INI, "Paths", "dataDir", "x"), INI.replace("dataDir=", "dataDir=x"));
    }

    fn of(key: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.key == key).unwrap()
    }

    #[test]
    fn what_is_asked_for_outlives_its_own_saving() {
        let mut f = File::default();
        f.written(INI.to_owned());
        f.ask(of("keyMenuStart"), "F8".into(), 1);
        f.ask(of("audioVolume"), "0.50".into(), 2);
        let ours = f.to_write().unwrap();
        assert_eq!(ours, INI.replace("VK_OEM_1", "F8").replace("0.75", "0.50"));
        (f.ours, f.unsaved) = (Some(ours.clone()), false);
        f.written(ours.clone());
        assert!(!f.unsaved && f.wanted.len() == 2 && f.running.as_deref() == Some(INI));
        // It saves what it has in mind, with another volume chosen in its own menu.
        let its = INI.replace("0.75", "0.20");
        f.written(its.clone());
        assert!(f.unsaved && f.wanted.len() == 1);
        assert_eq!(f.to_write().unwrap(), its.replace("VK_OEM_1", "F8"));
        // Back to what counts now: nothing waits any more.
        f.ask(of("keyMenuStart"), "VK_OEM_1".into(), 3);
        assert!(f.wanted.is_empty() && f.unsaved);
        assert_eq!(f.to_write().unwrap(), its);
    }

    #[test]
    fn every_setting_has_its_usual_value_in_reach() {
        for s in SETTINGS {
            let index = s.kind.index_of(s.usual).unwrap_or_else(|| panic!("{}", s.key));
            assert!(index <= s.kind.steps(), "{}", s.key);
            for i in 0..=s.kind.steps() {
                assert_eq!(s.kind.index_of(&s.kind.value_at(i)), Some(i), "{} {i}", s.key);
            }
            assert_eq!(SETTINGS.iter().filter(|o| o.key == s.key).count(), 1);
        }
        assert_eq!(of("audioVolume").kind.value_at(15), "0.75");
        assert_eq!(of("keyMenuStart").kind.index_of("K"), None);
        assert!(settings().is_empty() && !change("nothing", 1));
    }

    #[test]
    fn only_quiet_poses_are_begun() {
        for (women, all) in [LIGHT_MM, LIGHT_MF, LIGHT_FF].into_iter().enumerate() {
            for chance in 0..12 {
                let one = light(women, false, chance, None);
                assert!(all.contains(&one));
                assert!(all.len() == 1 || light(women, false, chance, Some(one)) != one);
            }
        }
        assert_eq!(
            request([0x20000, 0x1002], "A"),
            r#"{"participants":["player","00000000000200000000000000001002"],"animation":"A","agreed":true,"origin":"toji"}"#
        );
        assert_eq!(std::mem::offset_of!(Api, start_scene), 88);
        assert!(!can_begin() && begin_light([1, 2], 1, true, 0).is_none());
        assert_eq!((name_of(0x73), name_of(0x4B), name_of(0xBA)), (Some("F4".into()), Some("K".into()), None));
    }

    #[test]
    fn clothes_are_left_alone_a_moment_longer() {
        assert!(!lately(0, 100) && lately(5_000, 5_000) && lately(5_000, 6_499) && !lately(5_000, 6_500));
    }

    #[test]
    fn switched_off_it_hears_nothing_once_it_is_closed() {
        assert!(is_deaf(false, false, false));
        assert!(!is_deaf(false, true, false) && !is_deaf(false, false, true) && !is_deaf(true, false, false));
        assert!(on() && !deaf());
        set_on(false);
        assert!(deaf() && std::env::var(DEAF_NAME).as_deref() == Ok("1"));
        set_on(true);
        assert!(!deaf() && std::env::var(DEAF_NAME).as_deref() == Ok("0"));
    }

    #[test]
    fn nothing_rests_without_it() {
        // SAFETY: only this test uses them.
        unsafe { std::env::set_var("__OSTIMGTA_SCENE_ACTIVE", "1") };
        assert!(!found() && !scene() && !busy() && !dresses() && menu_key().is_none());
        assert!(says("__OSTIMGTA_SCENE_ACTIVE") && !says("__OSTIMGTA_MENU_OPEN"));
    }
}