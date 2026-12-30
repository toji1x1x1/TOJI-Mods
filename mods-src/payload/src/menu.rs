//! What TOJI's own menu (Home) shows: every mod's settings, from `bbc_mods::switches`.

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
    switches::register(switches::Switch {
        group: OWN,
        key: "toji.pause_menu",
        label: "Also Show in the Pause Menu",
        help: "Keeps the Mod Settings entry in the game's own pause menu, besides this window (Home).",
        get: || IN_PAUSE_MENU.load(Ordering::Relaxed),
        set: |on| IN_PAUSE_MENU.store(on, Ordering::Relaxed),
    });
    crate::guest::install(OSTIM);
    SUBSCRIBED.store(bbc_mods::frame::subscribe(on_frame), Ordering::Release);
    bbc_mods::pause_entries::hide_entry_when(|| toji_ui::ready() && !IN_PAUSE_MENU.load(Ordering::Relaxed));
    toji_ui::start(MenuSource {
        groups,
        set,
        language: || match bbc_mods::lang::mode() {
            3 => toji_ui::Language::Portuguese,
            4 => toji_ui::Language::Spanish,
            _ => toji_ui::Language::English,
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
        item(key, who, help, Kind::Info { value: tr(what).into_owned(), good: true })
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
        let good = loaded(dll);
        item(key, label, help, Kind::Info { value: tr(if good { "Detected" } else { "Not installed" }).into_owned(), good })
    };
    let mut items = vec![
        one("compat.vicehook", "ViceHook", "ViceHook.dll", "Compatible with TOJIHook."),
        one("compat.vise", "VISE", "vise_core.dll", "Compatible with TOJIHook."),
        one("compat.ostim", "OStimGTA", "OStimGTA.asi", "Velvet rests while OStimGTA has its menu open or plays a scene, and goes on afterwards."),
    ];
    if bbc_mods::ostim::found() {
        let key = intimacy::quick_start_name();
        items.push(item(
            "compat.ostim_key",
            "Velvet Start Key",
            "If OStimGTA uses F8 for its menu, the start key of Velvet becomes F11. Both can be changed.",
            Kind::Info { value: key, good: true },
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
        Kind::Info { value: tr("Detected").into_owned(), good: true },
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
            items.extend(choices.into_iter().map(choice));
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
}

fn set(key: &str, value: usize) {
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

/// Changes one of the two lines and leaves the other.
fn write_down(place: Option<[f32; 4]>, tab: Option<&str>) {
    let Some(file) = place_file() else { return };
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let place = place.or_else(|| parse_place(&before)).map(|p| p.map(|v| format!("{v:.0}")).join(" ")).unwrap_or_default();
    let tab = tab.or_else(|| parse_tab(&before)).unwrap_or_default();
    if let Err(e) = std::fs::write(file, format!("{place}\n{tab}\n")) {
        tracing::warn!("toji menu: its place was not saved: {e}");
    }
}

fn save_place(place: [f32; 4]) {
    write_down(Some(place), None);
}

/// The tabs' own names, which stay the same in every language.
fn tab_names() -> Vec<&'static str> {
    switches::tabs().into_iter().map(|(name, ..)| name).filter(|name| *name != OSTIM).chain([OSTIM, COMPATIBILITY, CREDITS]).collect()
}

fn load_tab() -> Option<String> {
    let text = std::fs::read_to_string(place_file()?).ok()?;
    Some(shown_name(parse_tab(&text)?))
}

fn save_tab(shown: &str) {
    if let Some(name) = tab_names().into_iter().find(|name| shown_name(name) == shown) {
        write_down(None, Some(name));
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

    #[test]
    fn the_sign_tells_what_counts_now() {
        assert_eq!([note_of(true, true).1, note_of(false, false).1], [Tone::Good, Tone::Off]);
        assert_eq!([note_of(true, false).1, note_of(false, true).1], [Tone::Wait, Tone::Wait]);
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
    }
}
