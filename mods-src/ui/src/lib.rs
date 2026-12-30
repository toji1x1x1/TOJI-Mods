//! TOJI's own windows over the game: the settings menu, the small choice dialog and the
//! OBody list, and beside them a panel and a sign that only show something. One transparent window covers the game's while one of them is open. It takes the
//! mouse and the keyboard, and `input` keeps the game and the mods from reading either meanwhile.
//!
//! Everything is drawn on a thread of its own. If it cannot start, [`ready`] stays false and the
//! mods go on with the game's own screens.

mod guest;
mod input;
mod intro;
mod paint;
mod photos;
mod sound;
mod views;
mod window;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub use guest::Mark;
pub use photos::photo_of;
pub use input::{blocking, buttons_kept, game_in_front, hud_key_down, keep_game_out, keep_left_click, keep_menu_closed, keep_mouse, pointer, raw_wheel, real_key, reserve_key, take_menu_wheel, take_wheel};

/// The version players see. Cargo knows only three numbers; this one may have a fourth.
pub const VERSION: &str = "1.8.1";

#[cfg(test)]
#[test]
fn the_shown_version_is_the_built_one() {
    assert!(VERSION == env!("CARGO_PKG_VERSION") || VERSION.starts_with(concat!(env!("CARGO_PKG_VERSION"), ".")));
}

// ------------------------------------------------------------------ the settings menu

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Switch(bool),
    /// The position on the bar, how many steps it has, and the value as text ("50%").
    Slider { index: usize, steps: usize, value: String, max: String },
    Choice { values: Vec<String>, index: usize },
    /// A slider along the colours: the first step is red, and so is the one after the last.
    Color { index: usize, steps: usize },
    /// Only tells something; green or grey.
    Info { value: String, tone: Tone },
    /// Does something when it is pressed: it is set to 1. Its text may change meanwhile.
    Button(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Green.
    Good,
    /// Yellow.
    Wait,
    /// Grey.
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub label: String,
    pub help: String,
    /// A sign beside a switch.
    pub note: Option<Note>,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub items: Vec<Item>,
    /// The tab is grey and cannot be opened.
    pub locked: bool,
    /// An optional mod of somebody else's: it has a piece of a puzzle before its name, and this is
    /// said while the mouse is on that (on the whole tab while it is grey).
    pub addon: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Portuguese,
    Spanish,
}

impl Language {
    pub(crate) fn say<T>(self, english: T, portuguese: T, spanish: T) -> T {
        match self {
            Self::English => english,
            Self::Portuguese => portuguese,
            Self::Spanish => spanish,
        }
    }
}

/// What the menu shows and changes. All of it is called on the window's thread.
#[derive(Clone, Copy)]
pub struct MenuSource {
    pub groups: fn() -> Vec<Group>,
    /// A switch by 0/1, a slider or a choice by its index.
    pub set: fn(&str, usize),
    /// What a slider says at this index, before its mod has it.
    pub value: fn(&str, usize) -> Option<String>,
    /// The language of this interface's own words.
    pub language: fn() -> Language,
    pub set_language: fn(Language),
    /// Whether the player went through the first pages ever, and that they just did: with this one of [`MENU_KEYS`].
    pub is_introduced: fn() -> bool,
    pub introduced: fn(usize),
    /// Where the menu was: x, y, width, height.
    pub load_place: fn() -> Option<[f32; 4]>,
    pub save_place: fn([f32; 4]),
    /// The name of the tab that was open last.
    pub load_tab: fn() -> Option<String>,
    pub save_tab: fn(&str),
    /// Whether the game shows its own menu or map now, where the mouse is to work.
    pub in_menus: fn() -> bool,
}

/// The keys the menu can be opened with, the usual one first. Those that Tequila, Velvet or the menu
/// itself use for something else are left out. (Many keyboards have no Home key: it is not the usual one.)
///
/// The one with Alt is for keyboards without the F keys. (Not with Ctrl: the character dives with that.)
pub const MENU_KEYS: [(&str, u32); 9] = [
    ("F2", 0x71), ("Home", 0x24), ("Insert", 0x2D), ("End", 0x23), ("F4", 0x73), ("F12", 0x7B), ("Pause", 0x13), ("Scroll Lock", 0x91),
    ("Alt+1", SMALL_KEYBOARD),
];
/// In a key of [`MENU_KEYS`]: Alt has to be down with it.
pub const WITH_ALT: u32 = 0x1_0000;
/// The one we recommend for small keyboards.
pub const SMALL_KEYBOARD: u32 = WITH_ALT | 0x31;
static MENU_KEY: AtomicU32 = AtomicU32::new(MENU_KEYS[0].1);

/// The key that opens and closes the menu.
pub fn menu_key() -> u32 {
    MENU_KEY.load(Ordering::Acquire)
}

pub fn set_menu_key(vk: u32) {
    MENU_KEY.store(vk, Ordering::Release);
}

/// The key that hides the HUD, 0 for none. As in [`MENU_KEYS`] it can go with Alt.
static HUD_KEY: AtomicU32 = AtomicU32::new(0);

pub fn hud_key() -> u32 {
    HUD_KEY.load(Ordering::Acquire)
}

pub fn set_hud_key(vk: u32) {
    HUD_KEY.store(vk, Ordering::Release);
}

/// How large the menu and all the other windows can be shown, in percent, and how large they are at first.
pub const MENU_SIZES: std::ops::RangeInclusive<u32> = 50..=120;
pub const DEFAULT_MENU_SIZE: u32 = 75;
static MENU_SIZE: AtomicU32 = AtomicU32::new(DEFAULT_MENU_SIZE);

pub fn menu_size() -> u32 {
    MENU_SIZE.load(Ordering::Acquire)
}

pub fn set_menu_size(percent: u32) {
    MENU_SIZE.store(percent.clamp(*MENU_SIZES.start(), *MENU_SIZES.end()), Ordering::Release);
}

/// The item of the menu that is its own size: the menu changes while it is dragged.
pub const MENU_SIZE_ITEM: &str = "toji.menu_size";

/// How dense the ground of the menu can be, in percent of the usual. The writing always stays as it is.
pub const MENU_OPACITIES: std::ops::RangeInclusive<u32> = 75..=125;
static MENU_OPACITY: AtomicU32 = AtomicU32::new(100);

pub fn menu_opacity() -> u32 {
    MENU_OPACITY.load(Ordering::Acquire)
}

pub fn set_menu_opacity(percent: u32) {
    MENU_OPACITY.store(percent.clamp(*MENU_OPACITIES.start(), *MENU_OPACITIES.end()), Ordering::Release);
}

static LOW_VISION: AtomicBool = AtomicBool::new(false);

/// Larger letters and a stronger contrast.
pub fn low_vision() -> bool {
    LOW_VISION.load(Ordering::Acquire)
}

pub fn set_low_vision(on: bool) {
    LOW_VISION.store(on, Ordering::Release);
}

static INVITED: AtomicBool = AtomicBool::new(false);

/// Whether the menu may open now without having been asked for: with the first pages for somebody new.
/// That happens once in each game at most.
pub fn invite(now: bool) {
    INVITED.store(now, Ordering::Release);
}

fn menu_key_name() -> &'static str {
    let key = menu_key();
    MENU_KEYS.iter().find(|k| k.1 == key).map_or("", |k| k.0)
}

// ------------------------------------------------------------------ the dialog

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub title: String,
    pub detail: String,
}

#[derive(Clone)]
pub struct Dialog {
    pub heading: String,
    pub text: String,
    /// The last one is also what Esc and B answer.
    pub buttons: Vec<Button>,
    /// Given the index of the button, on the window's thread: it must only take note.
    pub answer: fn(usize),
    /// Somebody came with a proposal: small, near the middle of the picture, a big heart on each side.
    pub hearts: bool,
    /// The game goes on meanwhile and keeps its input, but for the keys that answer.
    pub free: bool,
    /// After so long without an answer it is the last one; a small ring shows it. 0: it waits for ever.
    pub wait_ms: u64,
}

// ------------------------------------------------------------------ the list (OBody)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Plain,
    /// In use now.
    Active,
    Saved,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Given back in [`ListEvent::Pick`].
    pub id: usize,
    pub label: String,
    pub tag: String,
    pub look: Tag,
    /// Does something, instead of being one of the values.
    pub action: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub heading: String,
    pub title: String,
    pub note: String,
    pub rows: Vec<Row>,
    /// In place of the figure: 128 x 128 points, blue green red alpha, the colours already multiplied.
    pub photo: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListEvent {
    Pick(usize),
    /// The answer to [`ask_text`]; none if it was given up.
    Text(Option<String>),
    /// The player closed it.
    Closed,
}

// ------------------------------------------------------------------ the panel and the sign

/// One key of the panel, what it does and how that stands now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudKey {
    pub key: String,
    pub what: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hud {
    pub heading: String,
    pub title: String,
    pub note: String,
    pub keys: Vec<HudKey>,
}

/// Shows the panel beside the game, which keeps its input. It goes by itself a second after the last call.
pub fn show_hud(hud: Hud) {
    shared(|s| s.hud = Some((hud, Instant::now() + Duration::from_millis(1000))));
}

pub fn hide_hud() {
    shared(|s| s.hud = None);
}

/// Shows what some keys do, in the corner at the bottom right. It goes by itself soon after the last call.
pub fn show_tips(tips: Vec<HudKey>) {
    shared(|s| s.tips = Some((tips, Instant::now() + Duration::from_millis(350))));
}

pub fn hide_tips() {
    shared(|s| s.tips = None);
}

/// Whether what only shows something beside the game can be drawn.
pub fn panels_work() -> bool {
    ready() && window::floats_work()
}

/// A message on the left of the picture, for 3 to 6 seconds, in place of the one before. False: it cannot be shown.
/// `hearts`: little hearts rise beside it.
pub fn show_toast(title: &str, text: &str, seconds: f32, hearts: bool) -> bool {
    if !ready() || !window::floats_work() {
        return false;
    }
    let toast = Toast { title: without_marks(title), text: without_marks(text), lasts: Duration::from_secs_f32(seconds.clamp(3.0, 6.0)), hearts };
    shared(|s| s.toast = Some(toast));
    window::wake();
    true
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub title: String,
    pub text: String,
    pub lasts: Duration,
    pub hearts: bool,
}

/// The game's marks in a text (`~g~`, `~n~`) are nothing to be read.
fn without_marks(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('~') {
        let after = &rest[at + 1..];
        let end = after.find('~').filter(|&n| n > 0 && after[..n].bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'));
        out.push_str(&rest[..at]);
        match end {
            Some(n) => {
                if &after[..n] == "n" {
                    out.push(' ');
                }
                rest = &after[n + 1..];
            }
            None => {
                out.push('~');
                rest = after;
            }
        }
    }
    out + rest
}

#[test]
fn marks_are_left_out_of_a_message() {
    assert_eq!(without_marks("~g~Oi~s~, tudo~n~bem?"), "Oi, tudo bem?");
    assert_eq!(without_marks("a ~ b ~ c"), "a ~ b ~ c");
}

/// Puts the sign over a place of the picture (0 to 1 from the left and from the top), or takes it away.
/// It goes by itself a moment after the last call.
pub fn set_marker(at: Option<[f32; 2]>) {
    shared(|s| {
        if at.is_some() && s.marker.is_none() {
            window::wake();
        }
        s.marker = at.map(|at| (at, Instant::now() + Duration::from_millis(400)));
    });
}

/// Whether the windows of an add-on can be shown here.
pub fn guest_works() -> bool {
    ready() && window::floats_work()
}

const GUEST_STAYS: Duration = Duration::from_millis(400);

/// What an add-on draws, in place of what it drew before. It goes by itself a moment after the last call.
pub fn show_guest(marks: Option<&[Mark]>) {
    let new = marks.map(|all| (std::sync::Arc::new(all.to_vec()), Instant::now() + GUEST_STAYS));
    shared(|s| s.guest = new);
}

/// It still draws the same.
pub fn keep_guest() {
    shared(|s| {
        if let Some((_, until)) = &mut s.guest {
            *until = Instant::now() + GUEST_STAYS;
        }
    });
}

/// Width by height of the game's picture, for finding a place in it.
pub fn picture_aspect() -> f32 {
    window::aspect()
}

/// The colour of everything here, in degrees around the circle of colours.
pub fn set_hue(degrees: u32) {
    paint::set_hue(degrees);
}

pub const DEFAULT_HUE: u32 = paint::DEFAULT_HUE;

// ------------------------------------------------------------------ what the threads share

#[derive(Default)]
struct Shared {
    dialog: Option<Dialog>,
    close_dialog: bool,
    list: Option<List>,
    close_list: bool,
    ask: Option<(String, usize)>,
    open_menu: bool,
    close_menu: bool,
    events: VecDeque<ListEvent>,
    hud: Option<(Hud, Instant)>,
    tips: Option<(Vec<HudKey>, Instant)>,
    marker: Option<([f32; 2], Instant)>,
    toast: Option<Toast>,
    guest: Option<(std::sync::Arc<Vec<Mark>>, Instant)>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static SOURCE: OnceLock<MenuSource> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
static LIST_OPEN: AtomicBool = AtomicBool::new(false);
static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn shared<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    f(lock(&SHARED).get_or_insert_with(Shared::default))
}

/// Starts the window's thread. Once.
pub fn start(source: MenuSource) {
    if SOURCE.set(source).is_ok() {
        photos::start();
        window::start();
    }
}

/// Whether the windows can be shown. False until the thread has everything it needs.
pub fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// Shows the dialog in place of any other of these windows. False: it cannot.
pub fn show_dialog(dialog: Dialog) -> bool {
    if !ready() || dialog.buttons.is_empty() || DIALOG_OPEN.swap(true, Ordering::AcqRel) {
        return false;
    }
    shared(|s| {
        s.close_dialog = false;
        s.dialog = Some(dialog);
    });
    window::wake();
    true
}

/// Takes the dialog away without an answer.
pub fn close_dialog() {
    shared(|s| {
        if s.dialog.take().is_some() {
            // The window's thread has not seen it yet, and never will.
            DIALOG_OPEN.store(false, Ordering::Release);
        }
        s.close_dialog = true;
    });
    window::wake();
}

pub fn dialog_open() -> bool {
    DIALOG_OPEN.load(Ordering::Acquire)
}

/// Opens the list, or gives the open one new rows.
pub fn show_list(list: List) -> bool {
    if !ready() {
        return false;
    }
    if !LIST_OPEN.swap(true, Ordering::AcqRel) {
        shared(|s| s.events.clear());
    }
    shared(|s| {
        s.close_list = false;
        s.list = Some(list);
    });
    window::wake();
    true
}

pub fn close_list() {
    if LIST_OPEN.swap(false, Ordering::AcqRel) {
        shared(|s| {
            s.list = None;
            s.ask = None;
            s.close_list = true;
            s.events.clear();
        });
        window::wake();
    }
}

pub fn list_open() -> bool {
    LIST_OPEN.load(Ordering::Acquire)
}

/// Asks for a name inside the open list, of at most `longest` characters.
pub fn ask_text(title: &str, longest: usize) {
    shared(|s| s.ask = Some((title.to_owned(), longest)));
    window::wake();
}

pub fn take_list_event() -> Option<ListEvent> {
    shared(|s| s.events.pop_front())
}

pub fn open_menu() {
    shared(|s| s.open_menu = true);
    window::wake();
}

pub fn close_menu() {
    shared(|s| s.close_menu = true);
    window::wake();
}

/// Something to look at without a game.
#[doc(hidden)]
pub enum Sample {
    /// With these keys pressed first.
    Menu(MenuSource, Vec<u32>),
    /// What comes before the menu: on the first start ever or not, with these keys, after so many milliseconds.
    Intro(MenuSource, bool, Vec<u32>, u64),
    Dialog(Dialog),
    /// With the question for a name, if there is one.
    List(List, Option<String>),
    /// The panel, and beside it (`.sinal.bmp`) the sign.
    Hud(Hud),
    Tips(Vec<HudKey>),
    Toast(Toast),
    /// Each window in a file of its own (`.1.bmp`, `.2.bmp` ...).
    Guest(Vec<Mark>),
}

/// Draws a window into a picture file (BMP).
#[doc(hidden)]
pub fn draw_to_file(sample: Sample, scale: f32, path: &std::path::Path) -> Result<(), String> {
    window::draw_to_file(sample, scale, path).map_err(|e| e.to_string())
}