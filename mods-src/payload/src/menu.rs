//! What TOJI's own menu shows: every mod's settings, from `bbc_mods::switches`.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use bbc_mods::lang::tr;
use bbc_mods::switches::{self, ChoiceEntry, SliderEntry, SwitchEntry};
use toji_ui::{Group, Item, Kind, MenuSource, Note, Tone};

/// The tab of this menu's own settings.
const OWN: &str = "Mod Configs";
const COLOR: &str = "toji.menu_color";
const MENU_KEY: &str = "toji.menu_key";
const LANGUAGE: &str = "bbc.language";
static HUE: AtomicU32 = AtomicU32::new(toji_ui::DEFAULT_HUE);

/// Also shows the settings in the game's own pause menu, as before.
static IN_PAUSE_MENU: AtomicBool = AtomicBool::new(false);

pub fn install() {
    switches::register_slider(switches::Slider {
        group: OWN,
        key: COLOR,
        label: "Menu Color",
        help: "The color of this menu, of the flirt and scene panels and of OBody.",
        min: 0,
        max: 355,
        step: 5,
        suffix: "°",
        legacy_on: None,
        get: || HUE.load(Ordering::Relaxed) as i32,
        set: |hue| {
            HUE.store(hue as u32, Ordering::Relaxed);
            toji_ui::set_hue(hue as u32);
        },
    });
    switches::register_slider(switches::Slider {
        group: OWN,
        key: toji_ui::MENU_SIZE_ITEM,
        label: "Interface Size",
        help: "The size of this menu and of all other windows of TOJI Mods: messages, panels, questions and lists.",
        min: *toji_ui::MENU_SIZES.start() as i32,
        max: *toji_ui::MENU_SIZES.end() as i32,
        step: 5,
        suffix: "%",
        legacy_on: None,
        get: || toji_ui::menu_size() as i32,
        set: |size| toji_ui::set_menu_size(size as u32),
    });
    switches::register_slider(switches::Slider {
        group: OWN,
        key: "toji.menu_opacity",
        label: "Menu Opacity",
        help: "How much of the game is seen through this menu. A higher value makes it darker and easier to read.",
        min: *toji_ui::MENU_OPACITIES.start() as i32,
        max: *toji_ui::MENU_OPACITIES.end() as i32,
        step: 5,
        suffix: "%",
        legacy_on: None,
        get: || toji_ui::menu_opacity() as i32,
        set: |percent| toji_ui::set_menu_opacity(percent as u32),
    });
    switches::register(switches::Switch {
        group: OWN,
        key: "toji.low_vision",
        label: "Low Vision Mode",
        help: "Larger letters and stronger contrast in this menu. The other windows of TOJI Mods become larger too.",
        get: toji_ui::low_vision,
        set: toji_ui::set_low_vision,
    });
    switches::register(switches::Switch {
        group: OWN,
        key: "toji.open_at_start",
        label: "Open When the Game Starts",
        help: "This menu opens by itself once, as soon as your save has loaded.",
        get: || OPENS.load(Ordering::Relaxed),
        set: |on| OPENS.store(on, Ordering::Relaxed),
    });
    switches::register(switches::Switch {
        group: OWN,
        key: "toji.pause_menu",
        label: "Also Show in the Pause Menu",
        help: "Keeps the Mod Settings entry in the game's own pause menu, besides this window.",
        get: || IN_PAUSE_MENU.load(Ordering::Relaxed),
        set: |on| IN_PAUSE_MENU.store(on, Ordering::Relaxed),
    });
    switches::register_saved_choice(switches::Choice {
        group: OWN,
        key: MENU_KEY,
        label: "Key to Open This Menu",
        help: "The key that opens and closes this menu.",
        values: || {
            let name = |(i, k): (usize, &(&str, u32))| match k.1 {
                _ if i == 0 => format!("{} (default)", k.0),
                toji_ui::SMALL_KEYBOARD => format!("{} (recommended for 60%)", k.0),
                _ => k.0.to_owned(),
            };
            toji_ui::MENU_KEYS.iter().enumerate().map(name).collect()
        },
        get: || toji_ui::MENU_KEYS.iter().position(|k| k.1 == toji_ui::menu_key()).unwrap_or(0),
        set: |i| toji_ui::set_menu_key(toji_ui::MENU_KEYS[i.min(toji_ui::MENU_KEYS.len() - 1)].1),
    });
    crate::updates::register(OWN);
    crate::guest::install(OSTIM);
    SUBSCRIBED.store(bbc_mods::frame::subscribe(on_frame), Ordering::Release);
    bbc_mods::pause_entries::hide_entry_when(|| toji_ui::ready() && !IN_PAUSE_MENU.load(Ordering::Relaxed));
    toji_ui::start(MenuSource {
        groups,
        set,
        value: value_at,
        language: || match bbc_mods::lang::mode() {
            3 => toji_ui::Language::Portuguese,
            4 => toji_ui::Language::Spanish,
            _ => toji_ui::Language::English,
        },
        set_language: |to| {
            let index = match to {
                toji_ui::Language::English => 0,
                toji_ui::Language::Portuguese => 1,
                toji_ui::Language::Spanish => 2,
            };
            set(LANGUAGE, index);
        },
        is_introduced,
        introduced: |key| {
            set(MENU_KEY, key);
            INTRODUCED.store(true, Ordering::Release);
            write_down(None, None, true);
        },
        load_place,
        save_place,
        load_tab,
        save_tab,
        in_menus: crate::fixes::menus_need_the_mouse,
    });
}

// ------------------------------------------------------------------ reading

/// The body's many sliders are set in the wardrobe, under Body Studio, and not here too.
const IN_THE_WARDROBE: [&str; 4] = ["Body: Chest & Butt", "Body: Abs & Curves", "Body: Jason Anatomy", "Body: Skin & Hair"];

/// Where a tab goes: the mods, then the language, the corrections, this menu's own settings, and what works with it.
fn place_of(tab: &str) -> u8 {
    match tab {
        "Language" => 1,
        crate::fixes::GROUP => 2,
        crate::extras::GROUP => 3,
        OWN => 4,
        COMPATIBILITY => 5,
        CREDITS => 6,
        // (What is optional comes last, a little apart.)
        OSTIM => 7,
        _ => 0,
    }
}

const COMPATIBILITY: &str = "Compatibility";
const CREDITS: &str = "Credits";
const OSTIM: &str = "OStimGTA";

/// Tabs whose shown name is another than the one in the settings file.
fn shown_name(tab: &str) -> String {
    if tab == "Intimacy" { "Velvet".to_owned() } else { tr(tab).into_owned() }
}

/// Whose work this is: the name, what it is, and what they did.
const WORK: [(&str, &str, &str, &str); 5] = [
    ("credits.fxceless", "fxceless", "BBC Mods", "BBC Mods, Intimacy (VISF) and BBCVIHook, with Bd105 and contributors: what TOJI and Velvet are built on. GPL-3.0."),
    ("credits.toji", "toji1x1x1", "TOJI and Velvet", "Carries on the BBC mods with ideas of their own, integrations and new fixes."),
    ("credits.fivenine", "FiveNine", "TrueKeys", "TrueKeys: weapon and radio by mouse wheel, and the mouse in the pause menu. GPL-3.0."),
    ("credits.vausito", "Vausito", "Persistent Makeup", "Persistent Makeup: the makeup that stays on. MIT."),
    ("credits.ostim", "charleskleinman", "OStimGTA", "OStimGTA, a mod of its own that Velvet works side by side with. It is not part of TOJI. GPL-3.0."),
];

fn credits() -> Group {
    let one = |(key, who, what, help): (&str, &str, &str, &str)| {
        item(key, who, help, Kind::Info { value: tr(what).into_owned(), tone: Tone::Good })
    };
    Group { name: CREDITS.to_owned(), items: WORK.into_iter().map(one).collect(), locked: false, addon: None }
}

fn loaded(dll: &str) -> bool {
    let name: Vec<u16> = dll.encode_utf16().chain([0]).collect();
    // SAFETY: a name that ends in zero.
    !unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) }.is_null()
}

/// Which of the other mod loaders are here. They need nothing from this menu; it only tells.
fn compatibility() -> Group {
    let one = |key, label, dll, help| {
        let (value, tone) = if loaded(dll) { ("Detected", Tone::Good) } else { ("Not installed", Tone::Off) };
        item(key, label, help, Kind::Info { value: tr(value).into_owned(), tone })
    };
    let mut items = vec![
        one("compat.vicehook", "ViceHook", "ViceHook.dll", "Compatible with TOJIHook."),
        item(
            "compat.vise",
            "VISE",
            "Whether TOJIHook and VISE work well together still has to be confirmed in the game.",
            Kind::Info { value: tr("Still to be confirmed").into_owned(), tone: Tone::Wait },
        ),
        one("compat.ostim", "OStimGTA", "OStimGTA.asi", "With OStimGTA, some functions of Velvet are partly turned off, such as its animations, and OStimGTA does them instead."),
    ];
    if bbc_mods::ostim::found() {
        let key = intimacy::quick_start_name();
        items.push(item(
            "compat.ostim_key",
            "Velvet Start Key",
            "If OStimGTA uses F8 for its menu, the start key of Velvet becomes F11. Both can be changed.",
            Kind::Info { value: key, tone: Tone::Good },
        ));
    }
    Group { name: COMPATIBILITY.to_owned(), items, locked: false, addon: None }
}

/// Settings of OStimGTA, an optional mod that is installed on its own. Grey while it is not here.
fn ostim() -> Group {
    use bbc_mods::ostim::{self, SettingKind};
    if !ostim::found() {
        let why = tr("Optional mod (add-on), installed apart from TOJI. Install OStimGTA if you want to enjoy a more immersive experience.").into_owned();
        return Group { name: OSTIM.to_owned(), items: Vec::new(), locked: true, addon: Some(why) };
    }
    let mut items = vec![item(
        "ostim",
        OSTIM,
        "What is changed here counts from the next start of the game. All its other settings are in its own menu.",
        Kind::Info { value: tr("Detected").into_owned(), tone: Tone::Good },
    )];
    // (This one is ours, and counts at once.)
    items.extend(switches::tabs().into_iter().filter(|(name, ..)| *name == OSTIM).flat_map(|(_, on_off, ..)| on_off).map(switch));
    items.extend(ostim::settings().into_iter().map(|shown| {
        let s = shown.setting;
        let kind = match &s.kind {
            SettingKind::Switch => Kind::Switch(shown.index == Some(1)),
            SettingKind::Slider(from, to, step, say) => {
                let index = shown.index.unwrap_or(0);
                Kind::Slider { index, steps: s.kind.steps(), value: say(from + step * index as f32), max: say(*to) }
            }
            SettingKind::Choice(all) => {
                let mut values: Vec<String> = all.iter().map(|(_, v)| tr(v).into_owned()).collect();
                if shown.index.is_none() {
                    values.push(tr("Other").into_owned());
                }
                Kind::Choice { index: shown.index.unwrap_or(all.len()), values }
            }
        };
        let mut item = item(&format!("{OF_OSTIM}{}", s.key), s.label, s.help, kind);
        if shown.waits {
            let (text, tone) = ("Restart the game", Tone::Wait);
            // (Only a switch has room for the sign; elsewhere the help says it.)
            if matches!(s.kind, SettingKind::Switch) {
                item.note = Some(Note { text: tr(text).into_owned(), tone });
            } else {
                item.help = format!("{} · {}", tr(text), item.help);
            }
        }
        item
    }));
    let about = tr("Optional mod (add-on), installed apart from TOJI.").into_owned();
    Group { name: OSTIM.to_owned(), items, locked: false, addon: Some(about) }
}

/// What the keys of its settings begin with here.
const OF_OSTIM: &str = "ostim.";

fn groups() -> Vec<Group> {
    apply_waiting(false);
    let mut all: Vec<Group> = switches::tabs()
        .into_iter()
        .filter(|(name, ..)| !IN_THE_WARDROBE.contains(name) && *name != OSTIM)
        .map(|(name, on_off, choices, sliders)| {
            let mut items: Vec<Item> = on_off.into_iter().map(switch).collect();
            if name == OWN {
                items.push(crate::updates::row());
            }
            let choices = choices.into_iter().map(choice);
            if name == crate::extras::GROUP {
                // (The key that hides the HUD comes before what belongs to it.)
                items.splice(0..0, choices);
            } else {
                items.extend(choices);
            }
            items.extend(sliders.into_iter().map(slider));
            Group { name: name.to_owned(), items, locked: false, addon: None }
        })
        .filter(|g| !g.items.is_empty())
        .collect();
    all.push(ostim());
    all.push(compatibility());
    all.push(credits());
    all.sort_by_key(|g| place_of(&g.name));
    for g in &mut all {
        g.name = shown_name(&g.name);
    }
    all
}

fn item(key: &str, label: &str, help: &str, kind: Kind) -> Item {
    Item { key: key.to_owned(), label: tr(label).into_owned(), help: tr(help).into_owned(), note: None, kind }
}

fn switch(s: SwitchEntry) -> Item {
    let mut item = item(s.key, s.label, s.help, Kind::Switch(s.get()));
    // (What only counts from the next start says what counts now.)
    item.note = crate::fixes::in_effect(s.key).map(|now| {
        let (text, tone) = note_of(s.get(), now);
        Note { text: tr(text).into_owned(), tone }
    });
    item
}

fn note_of(wanted: bool, now: bool) -> (&'static str, Tone) {
    match (wanted, now) {
        (true, true) => ("Active", Tone::Good),
        (false, false) => ("Not active", Tone::Off),
        _ => ("Restart the game", Tone::Wait),
    }
}

fn choice(c: ChoiceEntry) -> Item {
    let values: Vec<String> = c.values().iter().map(|v| tr(v).into_owned()).collect();
    let index = c.get().min(values.len().saturating_sub(1));
    item(c.key, c.label, c.help, Kind::Choice { values, index })
}

fn slider(s: SliderEntry) -> Item {
    let value = s.get();
    if s.key == COLOR {
        return item(s.key, s.label, s.help, Kind::Color { index: s.index_of(value), steps: s.max_steps() });
    }
    let kind = Kind::Slider {
        index: s.index_of(value),
        steps: s.max_steps(),
        value: format!("{value}{}", s.suffix),
        max: format!("{}{}", s.max, s.suffix),
    };
    item(s.key, s.label, s.help, kind)
}

/// What a slider says at an index, also before it is there.
fn value_at(key: &str, index: usize) -> Option<String> {
    use bbc_mods::ostim::{self, SettingKind};
    if let Some(key) = key.strip_prefix(OF_OSTIM) {
        return ostim::settings().into_iter().find(|s| s.setting.key == key).and_then(|s| match &s.setting.kind {
            SettingKind::Slider(from, _, step, say) => Some(say(from + step * index as f32)),
            _ => None,
        });
    }
    let s = switches::tabs().into_iter().flat_map(|(.., sliders)| sliders).find(|s| s.key == key)?;
    Some(format!("{}{}", s.value_at(index), s.suffix))
}

// ------------------------------------------------------------------ changing

/// Changes asked for in the menu. The mods get them on the game's script frame, as from its own menu.
static WAITING: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
static SUBSCRIBED: AtomicBool = AtomicBool::new(false);
static LAST_FRAME_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

extern "C" fn on_frame() {
    LAST_FRAME_MS.store(now_ms(), Ordering::Release);
    apply_waiting(true);
    crate::fixes::on_frame();
    crate::extras::on_frame();
    crate::guest::on_frame();
    invite_when_there();
    crate::updates::on_frame(|| INTRODUCED.load(Ordering::Acquire) && in_the_open(), now_ms());
}

// ------------------------------------------------------------------ it opens by itself

static INTRODUCED: AtomicBool = AtomicBool::new(false);
/// The menu opens by itself in each game.
static OPENS: AtomicBool = AtomicBool::new(true);
/// Not any more so long after the world was first seen: whoever starts in a mission is not surprised by it later.
const TOO_LATE_MS: u64 = 120_000;

fn is_introduced() -> bool {
    if !INTRODUCED.load(Ordering::Acquire) && place_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| parse_introduced(&t)) {
        INTRODUCED.store(true, Ordering::Release);
    }
    INTRODUCED.load(Ordering::Acquire)
}

/// So long the player has to be in the open world, without a break. After loading, the game first says so
/// for almost six seconds, then the picture goes for three, and only then the character is seen, sitting or
/// standing somewhere until the player moves. After such a break nothing is left to wait for.
const SETTLED_MS: u64 = 7_000;
const AFTER_BREAK_MS: u64 = 300;
/// Shorter than this it was no more than a flicker while loading.
const REAL_MS: u64 = 2_000;

/// Whether the world was there for a while and went again.
fn broke(before: u64, since: u64, now: u64) -> bool {
    before != 0 && since == 0 && now - before >= REAL_MS
}

/// The menu opens as soon as the player is in the open world: not while it loads, in the dark, on the
/// map, in a shop or in a mission. Somebody new is shown the first pages, however long that takes.
fn invite_when_there() {
    static NEW: OnceLock<bool> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    static BROKE: AtomicBool = AtomicBool::new(false);
    static FIRST_SEEN: AtomicU64 = AtomicU64::new(0);
    static OVER: AtomicBool = AtomicBool::new(false);
    if OVER.load(Ordering::Relaxed) {
        return;
    }
    let new = *NEW.get_or_init(|| !is_introduced());
    if if new { INTRODUCED.load(Ordering::Acquire) } else { !OPENS.load(Ordering::Relaxed) } {
        OVER.store(true, Ordering::Relaxed);
        return toji_ui::invite(false);
    }
    let now = now_ms();
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 200, Ordering::Relaxed);
    // SAFETY: on the script thread.
    let (world, free, shop) = (unsafe { bbc_mods::natives::in_the_world() }, intimacy::in_free_roam(), bbc_mods::shopping::open());
    if world && FIRST_SEEN.load(Ordering::Relaxed) == 0 {
        FIRST_SEEN.store(now.max(1), Ordering::Relaxed);
    }
    if !new && too_late(FIRST_SEEN.load(Ordering::Relaxed), now) {
        OVER.store(true, Ordering::Relaxed);
        return toji_ui::invite(false);
    }
    let there = world && free && !shop;
    let before = SINCE.load(Ordering::Relaxed);
    let since = settled(before, there, now);
    SINCE.store(since, Ordering::Relaxed);
    if broke(before, since, now) {
        BROKE.store(true, Ordering::Relaxed);
    }
    if (since == 0) != (before == 0) {
        tracing::info!("toji menu: to open by itself, in the open world: {there} (seen={world} no mission={free} shop={shop})");
    }
    let wait = if BROKE.load(Ordering::Relaxed) { AFTER_BREAK_MS } else { SETTLED_MS };
    toji_ui::invite(since != 0 && now - since >= wait);
}

fn too_late(first_seen: u64, now: u64) -> bool {
    first_seen != 0 && now.saturating_sub(first_seen) >= TOO_LATE_MS
}

/// Since when the player is there; 0 while they are not.
fn settled(since: u64, there: bool, now: u64) -> u64 {
    match (there, since) {
        (false, _) => 0,
        (true, 0) => now,
        (true, since) => since,
    }
}

/// SAFETY of what is called: only on the script thread.
fn in_the_open() -> bool {
    unsafe { bbc_mods::natives::in_the_world() && intimacy::in_free_roam() && !bbc_mods::shopping::open() }
}

fn set(key: &str, value: usize) {
    if key == crate::updates::CHECK {
        return crate::updates::pressed();
    }
    // (These are only written into a file, which needs no script frame.)
    if key.strip_prefix(OF_OSTIM).is_some_and(|key| bbc_mods::ostim::change(key, value)) {
        return;
    }
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    // (Of a slider being dragged only the last place counts.)
    waiting.retain(|(k, _)| k != key);
    waiting.push((key.to_owned(), value));
    drop(waiting);
    apply_waiting(false);
}

/// From elsewhere than the script frame only while there are no frames (main menu, pause).
fn apply_waiting(on_frame: bool) {
    if !on_frame && now_ms().saturating_sub(LAST_FRAME_MS.load(Ordering::Acquire)) < 400 && SUBSCRIBED.load(Ordering::Acquire) {
        return;
    }
    let taken = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
    for (key, value) in taken {
        let known = switches::set(&key, value != 0) || switches::set_choice(&key, value) || switches::set_slider_index(&key, value);
        if !known {
            tracing::warn!("toji menu: {key} = {value} was not accepted");
        }
    }
}

// ------------------------------------------------------------------ where the window was

fn place_file() -> Option<PathBuf> {
    Some(switches::resolved_ini_path()?.with_file_name("toji-menu.txt"))
}

/// The first line of the file; the second one is the tab.
fn parse_place(text: &str) -> Option<[f32; 4]> {
    let all: Vec<f32> = text.lines().next()?.split_whitespace().filter_map(|v| v.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
    all.try_into().ok()
}

fn load_place() -> Option<[f32; 4]> {
    parse_place(&std::fs::read_to_string(place_file()?).ok()?)
}

fn parse_tab(text: &str) -> Option<&str> {
    text.lines().nth(1).map(str::trim).filter(|t| !t.is_empty())
}

/// The third line, once the first pages were gone through.
const SEEN: &str = "introduced";

fn parse_introduced(text: &str) -> bool {
    text.lines().nth(2).is_some_and(|l| l.trim() == SEEN)
}

/// Changes what is given and leaves the other lines.
fn write_down(place: Option<[f32; 4]>, tab: Option<&str>, introduced: bool) {
    let Some(file) = place_file() else { return };
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let place = place.or_else(|| parse_place(&before)).map(|p| p.map(|v| format!("{v:.0}")).join(" ")).unwrap_or_default();
    let tab = tab.or_else(|| parse_tab(&before)).unwrap_or_default();
    let seen = if introduced || parse_introduced(&before) { SEEN } else { "" };
    if let Err(e) = std::fs::write(file, format!("{place}\n{tab}\n{seen}\n")) {
        tracing::warn!("toji menu: its place was not saved: {e}");
    }
}

fn save_place(place: [f32; 4]) {
    write_down(Some(place), None, false);
}

/// The tabs' own names, which stay the same in every language.
fn tab_names() -> Vec<&'static str> {
    switches::tabs().into_iter().map(|(name, ..)| name).filter(|name| *name != OSTIM).chain([OSTIM, COMPATIBILITY, CREDITS]).collect()
}

/// At the first look since the game started it is always this menu's own; later the one that was open last.
fn load_tab() -> Option<String> {
    static LOOKED: AtomicBool = AtomicBool::new(false);
    if !LOOKED.swap(true, Ordering::AcqRel) {
        return Some(shown_name(OWN));
    }
    let text = std::fs::read_to_string(place_file()?).ok()?;
    Some(shown_name(parse_tab(&text)?))
}

fn save_tab(shown: &str) {
    if let Some(name) = tab_names().into_iter().find(|name| shown_name(name) == shown) {
        write_down(None, Some(name), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_reaches_its_mod_once_and_is_seen() {
        static ON: AtomicBool = AtomicBool::new(false);
        static SETS: AtomicU64 = AtomicU64::new(0);
        switches::register(switches::Switch {
            group: "Menu test",
            key: "menu_test.on",
            label: "On",
            help: "",
            get: || ON.load(Ordering::Relaxed),
            set: |v| {
                SETS.fetch_add(1, Ordering::Relaxed);
                ON.store(v, Ordering::Relaxed);
            },
        });
        let kind = || {
            let all = groups();
            assert!(place_of("Intimacy") < place_of("Language") && place_of("Language") < place_of(crate::fixes::GROUP) && place_of(crate::fixes::GROUP) < place_of(OWN));
            let last: Vec<&str> = all.iter().rev().take(3).map(|g| g.name.as_str()).collect();
            assert_eq!(last, [OSTIM, CREDITS, COMPATIBILITY]);
            assert_eq!(all.iter().find(|g| g.name == CREDITS).unwrap().items.len(), WORK.len());
            assert_eq!(shown_name("Intimacy"), "Velvet");
            let optional = all.iter().find(|g| g.name == OSTIM).unwrap();
            assert!(optional.locked && optional.items.is_empty() && optional.addon.is_some());
            assert!(all.iter().filter(|g| g.locked).count() == 1 && tab_names().contains(&OSTIM));
            let group = all.iter().find(|g| g.name == "Menu test").unwrap();
            group.items[0].kind.clone()
        };
        // (An earlier run may have left it on in its settings file.)
        ON.store(false, Ordering::Relaxed);
        let before = SETS.load(Ordering::Relaxed);
        assert_eq!(kind(), Kind::Switch(false));
        set("menu_test.on", 1);
        assert_eq!(kind(), Kind::Switch(true));
        assert_eq!(SETS.load(Ordering::Relaxed), before + 1);
    }

    /// As written down in four starts of the game: there from 14.4 s to 20.1, gone, and there again at 23.5.
    #[test]
    fn the_first_pages_come_with_the_first_picture_of_the_character() {
        let shown = |there: &dyn Fn(u64) -> bool| {
            let (mut since, mut gone) = (0, false);
            (1..400).map(|i| i * 200).find(|&now| {
                let before = since;
                since = settled(before, there(now), now);
                gone |= broke(before, since, now);
                since != 0 && now - since >= if gone { AFTER_BREAK_MS } else { SETTLED_MS }
            })
        };
        assert_eq!(shown(&|t| (14_400..20_100).contains(&t) || t >= 23_500), Some(24_000));
        // Without the break, and with no more than a flicker before.
        assert_eq!(shown(&|t| t >= 14_400), Some(21_400));
        assert_eq!(shown(&|t| (10_000..10_500).contains(&t) || t >= 14_400), Some(21_400));
        assert_eq!(shown(&|_| false), None);
    }

    #[test]
    fn the_sign_tells_what_counts_now() {
        assert_eq!([note_of(true, true).1, note_of(false, false).1], [Tone::Good, Tone::Off]);
        assert_eq!([note_of(true, false).1, note_of(false, true).1], [Tone::Wait, Tone::Wait]);
    }

    #[test]
    fn the_first_look_is_at_this_menus_own_tab() {
        assert_eq!(load_tab(), Some(shown_name(OWN)));
    }

    #[test]
    fn a_slider_says_a_value_it_does_not_have_yet() {
        static NOW: AtomicU32 = AtomicU32::new(75);
        switches::register_slider(switches::Slider {
            group: "Value test",
            key: "value_test.size",
            label: "Size",
            help: "",
            min: 50,
            max: 120,
            step: 5,
            suffix: "%",
            legacy_on: None,
            get: || NOW.load(Ordering::Relaxed) as i32,
            set: |v| NOW.store(v as u32, Ordering::Relaxed),
        });
        assert_eq!(value_at("value_test.size", 7).as_deref(), Some("85%"));
        assert_eq!(value_at("value_test.none", 7), None);
    }

    #[test]
    fn it_does_not_open_by_itself_much_later() {
        assert!(!too_late(0, 900_000) && !too_late(1_000, 60_000) && too_late(1_000, 121_000));
    }

    #[test]
    fn a_break_starts_the_wait_anew() {
        assert_eq!([settled(0, true, 5), settled(5, true, 9), settled(5, false, 9), settled(0, false, 9)], [5, 5, 0, 0]);
    }

    #[test]
    fn a_damaged_place_is_none() {
        assert_eq!(parse_place("470 220 980 640"), Some([470.0, 220.0, 980.0, 640.0]));
        assert_eq!(parse_place("470 220 980"), None);
        assert_eq!(parse_place("a b c d"), None);
        assert_eq!(parse_place("1 2 NaN 4"), None);
        assert_eq!(parse_place("470 220 980 640\nFixes\n"), Some([470.0, 220.0, 980.0, 640.0]));
        assert_eq!(parse_tab("470 220 980 640\nFixes\n"), Some("Fixes"));
        // From a version that kept no tab, or a tab without a place.
        assert_eq!(parse_tab("470 220 980 640"), None);
        assert_eq!((parse_place("\nFixes\n"), parse_tab("\nFixes\n")), (None, Some("Fixes")));
        // Whoever comes from there has not been introduced yet.
        assert!(!parse_introduced("470 220 980 640\nFixes\n") && !parse_introduced(""));
        assert!(parse_introduced("\n\nintroduced\n") && parse_introduced("1 2 3 4\nFixes\nintroduced\n"));
    }
}
