//! The three windows: what they show, and what a click or a key does in them.
//! Places are in the units of a screen 1080 high. While a view is drawn it notes what lies where.

use std::collections::HashMap;

use crate::paint::*;
use crate::sound::Sound;
use crate::intro::Intro;
use crate::{MENU_SIZE_ITEM, MENU_SIZES, low_vision, menu_key, menu_key_name, menu_opacity, menu_size};
use crate::{Dialog, Group, Hud, HudKey, Item, Kind, Language, List, ListEvent, MenuSource, Tag, Toast, Tone};

pub(crate) mod vk {
    pub const BACK: u32 = 0x08;
    pub const TAB: u32 = 0x09;
    pub const ENTER: u32 = 0x0D;
    pub const ESC: u32 = 0x1B;
    pub const SPACE: u32 = 0x20;
    pub const PAGE_UP: u32 = 0x21;
    pub const PAGE_DOWN: u32 = 0x22;
    pub const LEFT: u32 = 0x25;
    pub const UP: u32 = 0x26;
    pub const RIGHT: u32 = 0x27;
    pub const DOWN: u32 = 0x28;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    Moved([f32; 2]),
    Down([f32; 2]),
    Up,
    Wheel(f32),
    Key(u32),
    Char(char),
}

#[derive(Default)]
pub(crate) struct Reply {
    pub redraw: bool,
    pub close: bool,
    pub sound: Option<Sound>,
}

impl Reply {
    pub(crate) fn draw() -> Self {
        Self { redraw: true, ..Self::default() }
    }
    pub(crate) fn tick() -> Self {
        Self { redraw: true, sound: Some(Sound::Tick), ..Self::default() }
    }
    pub(crate) fn close() -> Self {
        Self { redraw: true, close: true, sound: None }
    }
}

pub(crate) trait View {
    /// Finds its place in a window of this size.
    fn place(&mut self, fonts: &Fonts, room: [f32; 2]) -> Rect;
    /// Draws itself, its left top corner at 0, 0.
    fn draw(&mut self, p: &Painter);
    /// `at` places are its own.
    fn event(&mut self, event: Event) -> Reply;
    /// Now and then. Whether it has to be drawn again.
    fn tick(&mut self, _now_ms: u64) -> bool {
        false
    }
    /// Of the glass behind it.
    fn radius(&self) -> f32 {
        RADIUS
    }

    /// How dense the shade behind it is, 1 being the usual.
    fn solid(&self) -> f32 {
        1.0
    }
    /// How far it draws beside its place.
    fn around(&self) -> f32 {
        0.0
    }
    /// For how long after it opened nothing is an answer: it was pressed for the game an instant ago.
    fn deaf_ms(&self) -> u64 {
        160
    }
}

const RADIUS: f32 = 24.0;

/// What every one of them lies on. The blurred game shows through (it is darkened behind this already).
pub(crate) fn ground(p: &Painter, r: Rect, radius: f32) {
    ground_as(p, r, radius, 1.0);
}

/// `solid`: how dense it is, 1 being the usual.
fn ground_as(p: &Painter, r: Rect, radius: f32, solid: f32) {
    let of = |alpha: f32| (alpha * solid).min(1.0);
    p.fill(r, radius, Fill::Slant(&[(0.0, rgb(0x17130A, of(0.60))), (0.5, rgb(0x090907, of(0.75))), (1.0, rgb(0x0E0C07, of(0.70)))]));
    p.glow([r.x + r.w * 0.12, r.y], [r.w * 0.75, r.h.min(420.0) * 0.8], rgb(AMBER, 0.15), r, radius);
    p.glow([r.right(), r.bottom()], [r.w * 0.6, r.h.min(420.0) * 0.7], rgb(YELLOW, 0.08), r, radius);
    let edge = [(0.0, rgb(0xFFE08A, 0.42)), (0.45, rgb(0xFFFFFF, 0.08)), (1.0, rgb(0xFFC94D, 0.26))];
    p.line(r, radius, 1.2, Fill::Slant(&edge));
}

pub(crate) fn card(p: &Painter, r: Rect, radius: f32, lit: bool) {
    if lit {
        p.fill(r, radius, Fill::Across(&[(0.0, rgb(AMBER, 0.30)), (1.0, rgb(YELLOW, 0.10))]));
        p.line(r, radius, 1.0, Fill::Across(&[(0.0, rgb(0xFFD54A, 0.75)), (1.0, rgb(YELLOW, 0.25))]));
    } else {
        p.fill(r, radius, Fill::Plain(rgb(0xFFFFFF, 0.045)));
        p.line(r, radius, 1.0, Fill::Plain(rgb(0xFFFFFF, 0.06)));
    }
}

fn pill(p: &Painter, r: Rect, text: &str, look: Tag) {
    let round = r.h / 2.0;
    let color = match look {
        Tag::Active => {
            p.fill(r, round, Fill::Across(&GOLD));
            rgb(0x171203, 1.0)
        }
        Tag::Saved => {
            p.fill(r, round, Fill::Plain(rgb(LEMON, 0.14)));
            p.line(r, round, 1.0, Fill::Plain(rgb(LEMON, 0.45)));
            ACCENT
        }
        Tag::Plain => {
            p.fill(r, round, Fill::Plain(rgb(0xFFFFFF, 0.08)));
            DIM
        }
    };
    p.middle(text, r, style(11.5, 650, color).align(Align::Center));
}

/// Short key names at the bottom.
pub(crate) fn hints(p: &Painter, r: Rect, all: &[(&str, &str)]) {
    let mut x = r.x;
    for (key, what) in all {
        let s = mono(10.5, TEXT).plain();
        let w = p.fonts.measure(key, s, 300.0)[0] + 14.0;
        if x + w > r.right() {
            return;
        }
        p.fill(Rect::new(x, r.y, w, 20.0), 6.0, Fill::Plain(rgb(0xFFFFFF, 0.10)));
        p.middle(key, Rect::new(x, r.y, w, 20.0), s.align(Align::Center));
        x += w + 7.0;
        let s = style(11.5, 450, FAINT);
        let w = p.fonts.measure(what, s, 300.0)[0];
        if x + w > r.right() {
            return;
        }
        p.middle(what, Rect::new(x, r.y, w + 2.0, 20.0), s);
        x += w + 16.0;
    }
}

pub(crate) fn big_button(p: &Painter, r: Rect, text: &str, lit: bool) {
    let round = 16.0;
    if lit {
        // (All of the light has room, so that it ends by itself.)
        let (wide, high) = (r.w * 0.62, 46.0);
        let middle = [r.x + r.w / 2.0, r.bottom() - 4.0];
        p.glow(middle, [wide, high], rgb(AMBER, 0.42), Rect::new(middle[0] - wide, middle[1] - high, 2.0 * wide, 2.0 * high), 0.0);
    }
    p.fill(r, round, Fill::Across(&GOLD));
    p.middle(text, r, style(15.5, 650, rgb(0x171203, 1.0)).align(Align::Center));
}

/// Behind a list of values.
pub(crate) fn drop_ground(p: &Painter, r: Rect) {
    p.fill(r, 16.0, Fill::Slant(&[(0.0, rgb(0x221C0D, 1.0)), (1.0, rgb(0x131009, 1.0))]));
    p.line(r, 16.0, 1.0, Fill::Plain(rgb(0xFFD54A, 0.40)));
}

/// Moves `scroll` so that `from..to` is inside a hole `high` high.
fn reveal(scroll: &mut f32, from: f32, to: f32, high: f32) {
    if from < *scroll {
        *scroll = from;
    } else if to > *scroll + high {
        *scroll = to - high;
    }
}

// ================================================================== the menu

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Move,
    Size,
    Close,
    Search,
    Clear,
    Group(usize),
    /// The piece of a puzzle before a tab's name.
    Addon(usize),
    Row(usize),
    Slide(usize, Rect),
    Step(usize, i32),
    List(usize),
    Pick(usize),
    Bar,
    /// The bar beside the list of mods.
    SideBar,
}

enum Drag {
    Move([f32; 2]),
    Size([f32; 2]),
    Slide(usize, Rect),
    Bar(f32),
    /// How far below the top of its handle the bar of the mods is held.
    SideBar(f32),
}

/// The handle of a bar beside `area`, if not all of what is in it can be seen.
fn handle(area: Rect, all: f32, scroll: f32) -> Option<Rect> {
    (all > area.h + 0.5 && area.h > 0.0).then(|| {
        let high = (area.h * area.h / all).max(36.0).min(area.h);
        Rect::new(area.right() - 5.0, area.y + (area.h - high) * (scroll / (all - area.h)).clamp(0.0, 1.0), 5.0, high)
    })
}

struct Drop {
    row: usize,
    focus: usize,
    scroll: f32,
    reveal: bool,
    area: Rect,
}

pub(crate) struct Menu {
    source: MenuSource,
    language: Language,
    /// In the menu's own units, which are `size` times as large as the other windows'.
    frame: Rect,
    size: f32,
    /// When the size was looked at last.
    sized: u64,
    /// The bar of the size while it is dragged: where it was on the picture, and where it is in the menu.
    grip: Option<(Rect, Rect)>,
    /// How dense its ground is.
    solid: f32,
    /// For who sees badly.
    large: bool,
    room: [f32; 2],
    groups: Vec<Group>,
    group: usize,
    search: String,
    typing: bool,
    focus: usize,
    /// The arrows were used last: the row with the focus is shown.
    by_keys: bool,
    reveal: bool,
    scroll: f32,
    side_scroll: f32,
    /// How high all the tabs are together.
    side_all: f32,
    /// The chosen tab is to be brought into view.
    side_reveal: bool,
    content: f32,
    area: Rect,
    side: Rect,
    drop: Option<Drop>,
    drag: Option<Drag>,
    mouse: [f32; 2],
    spots: Vec<(Rect, Spot)>,
    heights: HashMap<(String, u32), f32>,
    look_again: u64,
    now: u64,
    /// Before the menu itself.
    intro: Option<Intro>,
}

pub(crate) const SMALLEST: [f32; 2] = [680.0, 420.0];
const HEAD: f32 = 74.0;
const FOOT: f32 = 46.0;
const LINE: f32 = 36.0;

/// Without capitals and accents, for the search.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' => 'e',
            'í' | 'ì' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

impl Menu {
    pub fn new(source: MenuSource) -> Self {
        let at = (source.load_place)().filter(|p| p.iter().all(|v| v.is_finite()));
        let [x, y, w, h] = at.unwrap_or([f32::NAN, f32::NAN, 980.0, 640.0]);
        let size = menu_size() as f32 / 100.0;
        let groups = (source.groups)();
        let last = (source.load_tab)();
        let group = groups.iter().position(|g| Some(&g.name) == last.as_ref() && !g.locked).unwrap_or(0);
        Self {
            source,
            language: (source.language)(),
            // (Its corner is kept as a place of the picture, whatever the size.)
            frame: Rect::new(x / size, y / size, w, h),
            size,
            sized: 0,
            grip: None,
            solid: menu_opacity() as f32 / 100.0,
            large: low_vision(),
            room: [0.0; 2],
            groups,
            group,
            search: String::new(),
            typing: false,
            focus: 0,
            by_keys: false,
            reveal: false,
            scroll: 0.0,
            side_scroll: 0.0,
            side_all: 0.0,
            side_reveal: true,
            content: 0.0,
            area: Rect::default(),
            side: Rect::default(),
            drop: None,
            drag: None,
            mouse: [-1.0; 2],
            spots: Vec::new(),
            heights: HashMap::new(),
            look_again: 0,
            now: 0,
            intro: None,
        }
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    fn save_place(&self) {
        let f = self.frame;
        (self.source.save_place)([f.x * self.size, f.y * self.size, f.w, f.h]);
    }

    /// Goes softly to the size the player chose, also while its bar is dragged.
    fn resize(&mut self, now: u64) -> bool {
        const SOFT_MS: f32 = 70.0;
        let wanted = menu_size() as f32 / 100.0;
        let passed = now.saturating_sub(std::mem::replace(&mut self.sized, now)).min(50) as f32;
        if self.size == wanted {
            if self.drag.is_none() {
                self.grip = None;
            }
            return false;
        }
        let size = self.size + (wanted - self.size) * (1.0 - (-passed / SOFT_MS).exp());
        self.scale_to(if (size - wanted).abs() < 0.002 { wanted } else { size });
        if self.size == wanted && self.drag.is_none() {
            self.save_place();
        }
        true
    }

    /// Goes softly to the density the player chose.
    fn thicken(&mut self) -> bool {
        let wanted = menu_opacity() as f32 / 100.0;
        if self.solid == wanted {
            return false;
        }
        let next = self.solid + (wanted - self.solid) * 0.2;
        self.solid = if (next - wanted).abs() < 0.004 { wanted } else { next };
        true
    }

    /// Around the middle, or so that the knob of the dragged bar stays under the mouse.
    fn scale_to(&mut self, size: f32) {
        let old = self.size;
        let by = old / size;
        let mouse = [(self.frame.x + self.mouse[0]) * by, (self.frame.y + self.mouse[1]) * by];
        let f = &mut self.frame;
        if let Some((seen, bar)) = self.grip {
            let (least, most) = (*MENU_SIZES.start() as f32 / 100.0, *MENU_SIZES.end() as f32 / 100.0);
            let part = (size - least) / (most - least);
            f.x = (seen.x + seen.w * part) / size - (bar.x + bar.w * part);
            f.y = seen.y / size - bar.y;
        } else {
            f.x = (f.x + f.w / 2.0) * by - f.w / 2.0;
            f.y = (f.y + f.h / 2.0) * by - f.h / 2.0;
        }
        self.room = self.room.map(|v| v * by);
        self.size = size;
        if self.room[0] > 0.0 {
            self.fit();
        }
        self.mouse = [mouse[0] - self.frame.x, mouse[1] - self.frame.y];
    }

    /// The bar as it was when the mouse took it: the value must not change because the menu does.
    fn held(&self, track: Rect) -> Rect {
        self.grip.map_or(track, |(seen, _)| Rect::new(seen.x / self.size - self.frame.x, track.y, seen.w / self.size, track.h))
    }

    /// Keeps it inside the picture.
    fn fit(&mut self) {
        let room = self.room;
        let f = &mut self.frame;
        // (Large letters need more of it.)
        let least = if self.large { SMALLEST.map(|v| v * 1.2) } else { SMALLEST };
        f.w = f.w.clamp(least[0].min(room[0]), room[0]);
        f.h = f.h.clamp(least[1].min(room[1]), room[1]);
        if !f.x.is_finite() || !f.y.is_finite() {
            (f.x, f.y) = ((room[0] - f.w) / 2.0, (room[1] - f.h) / 2.0);
        }
        // (While it is dragged by the corner it stays where it is.)
        if !matches!(self.drag, Some(Drag::Size(_))) {
            f.x = f.x.clamp(0.0, room[0] - f.w);
            f.y = f.y.clamp(0.0, room[1] - f.h);
        }
    }

    /// With what comes before it: the questions of the first start ever, or only the welcome.
    pub fn begun(mut self, first: bool) -> Self {
        self.intro = Some(Intro::new(first, self.language));
        if first {
            // (In the middle of the picture, wherever the menu was before.)
            self.frame = Rect::new(f32::NAN, f32::NAN, 980.0, 640.0);
        }
        self
    }

    fn say(&self, english: &'static str, portuguese: &'static str, spanish: &'static str) -> &'static str {
        self.language.say(english, portuguese, spanish)
    }

    /// The rows to show: (group, item).
    fn rows(&self) -> Vec<(usize, usize)> {
        let wanted = plain(self.search.trim());
        if wanted.is_empty() {
            let count = self.groups.get(self.group).map_or(0, |g| g.items.len());
            return (0..count).map(|i| (self.group, i)).collect();
        }
        let mut found = Vec::new();
        for (g, group) in self.groups.iter().enumerate() {
            for (i, item) in group.items.iter().enumerate() {
                if [&item.label, &item.help, &group.name].iter().any(|t| plain(t).contains(&wanted)) {
                    found.push((g, i));
                }
            }
        }
        found
    }

    fn item(&self, row: usize) -> Option<&Item> {
        let &(g, i) = self.rows().get(row)?;
        self.groups.get(g)?.items.get(i)
    }

    /// Changes the value here at once, and has the mod do it.
    fn set(&mut self, row: usize, value: usize) -> bool {
        let Some(&(g, i)) = self.rows().get(row) else { return false };
        let item = &mut self.groups[g].items[i];
        match &mut item.kind {
            Kind::Switch(on) => {
                if *on == (value != 0) {
                    return false;
                }
                *on = value != 0;
            }
            Kind::Slider { index, steps, value: said, .. } => {
                if *index == value || value > *steps {
                    return false;
                }
                *index = value;
                if let Some(new) = (self.source.value)(&item.key, value) {
                    *said = new;
                }
            }
            Kind::Color { index, steps } => {
                if *index == value || value > *steps {
                    return false;
                }
                *index = value;
            }
            Kind::Choice { index, values } => {
                if value >= values.len() {
                    return false;
                }
                *index = value;
            }
            Kind::Info { .. } => return false,
            Kind::Button(_) => {}
        }
        let key = item.key.clone();
        (self.source.set)(&key, value);
        // (The mod answers a little later: until then what is shown is what was asked for.)
        self.look_again = self.now + 250;
        true
    }

    fn step(&mut self, row: usize, by: i32) -> bool {
        let next = match self.item(row).map(|i| &i.kind) {
            Some(Kind::Switch(_)) => (by > 0) as usize,
            Some(Kind::Slider { index, steps, .. } | Kind::Color { index, steps }) => {
                let jump = (*steps as i32 / 50).max(1);
                (*index as i32 + by * jump).clamp(0, *steps as i32) as usize
            }
            Some(Kind::Choice { values, index }) if !values.is_empty() => {
                (*index as i32 + by).rem_euclid(values.len() as i32) as usize
            }
            _ => return false,
        };
        self.set(row, next)
    }

    /// What Enter or a click on the row does.
    fn press(&mut self, row: usize) -> Reply {
        match self.item(row).map(|i| i.kind.clone()) {
            Some(Kind::Switch(on)) => {
                self.set(row, usize::from(!on));
                Reply::tick()
            }
            Some(Kind::Choice { index, values }) if !values.is_empty() => {
                self.drop = Some(Drop { row, focus: index.min(values.len() - 1), scroll: 0.0, reveal: true, area: Rect::default() });
                Reply::draw()
            }
            Some(Kind::Button(_)) => {
                self.set(row, 1);
                Reply::tick()
            }
            _ => Reply::default(),
        }
    }

    fn spot(&self) -> Option<Spot> {
        self.spots.iter().rev().find(|(r, _)| r.has(self.mouse)).map(|&(_, s)| s)
    }

    fn locked(&self, group: usize) -> bool {
        self.groups.get(group).is_some_and(|g| g.locked)
    }

    fn go_to(&mut self, group: usize) {
        if group != self.group
            && let Some(g) = self.groups.get(group)
        {
            (self.source.save_tab)(&g.name);
        }
        self.group = group;
        self.search.clear();
        self.typing = false;
        self.focus = 0;
        self.scroll = 0.0;
        self.drop = None;
        self.side_reveal = true;
    }

    /// Moves the list of mods so that the held handle is under the mouse.
    fn side_to(&mut self, held: f32) {
        if let Some(bar) = handle(self.side, self.side_all, self.side_scroll) {
            let part = (self.mouse[1] - held - self.side.y) / (self.side.h - bar.h).max(1.0);
            self.side_scroll = part.clamp(0.0, 1.0) * (self.side_all - self.side.h);
        }
    }

    fn slide(&mut self, row: usize, track: Rect) -> Reply {
        let track = self.held(track);
        let Some(Kind::Slider { steps, .. } | Kind::Color { steps, .. }) = self.item(row).map(|i| &i.kind) else { return Reply::default() };
        let part = ((self.mouse[0] - track.x) / track.w).clamp(0.0, 1.0);
        let index = (part * *steps as f32).round() as usize;
        if self.set(row, index) { Reply::draw() } else { Reply::default() }
    }

    fn pick(&mut self, value: usize) -> Reply {
        let Some(drop) = self.drop.take() else { return Reply::default() };
        self.set(drop.row, value);
        Reply::tick()
    }

    fn drop_key(&mut self, key: u32) -> Reply {
        let Some(drop) = &self.drop else { return Reply::default() };
        let (row, focus) = (drop.row, drop.focus);
        let count = match self.item(row).map(|i| &i.kind) {
            Some(Kind::Choice { values, .. }) => values.len(),
            _ => 0,
        };
        let next = match key {
            vk::UP => focus.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            vk::DOWN => (focus + 1) % count.max(1),
            vk::PAGE_UP => focus.saturating_sub(8),
            vk::PAGE_DOWN => (focus + 8).min(count.saturating_sub(1)),
            vk::ENTER | vk::SPACE => return self.pick(focus),
            vk::ESC | vk::LEFT => {
                self.drop = None;
                return Reply::draw();
            }
            _ => return Reply::default(),
        };
        if let Some(drop) = &mut self.drop {
            (drop.focus, drop.reveal) = (next, true);
        }
        Reply::draw()
    }

    fn key(&mut self, key: u32) -> Reply {
        if self.drop.is_some() {
            return self.drop_key(key);
        }
        let rows = self.rows().len();
        match key {
            key if key == menu_key() => return Reply::close(),
            vk::ESC if !self.search.is_empty() || self.typing => {
                self.search.clear();
                (self.typing, self.focus, self.scroll) = (false, 0, 0.0);
            }
            vk::ESC => return Reply::close(),
            vk::BACK if self.typing => {
                self.search.pop();
                (self.focus, self.scroll) = (0, 0.0);
            }
            vk::SPACE if self.typing => {}
            vk::UP | vk::DOWN => {
                // (The first press only shows where the focus is.)
                if self.by_keys && rows > 0 {
                    self.focus = if key == vk::UP { self.focus.checked_sub(1).unwrap_or(rows - 1) } else { (self.focus + 1) % rows };
                }
                (self.by_keys, self.reveal, self.typing) = (true, true, false);
            }
            vk::PAGE_UP | vk::PAGE_DOWN | vk::TAB => {
                let count = self.groups.len().max(1);
                let by = if key == vk::PAGE_UP { count - 1 } else { 1 };
                let next = (1..=count).map(|n| (self.group + n * by) % count).find(|&g| !self.locked(g)).unwrap_or(self.group);
                self.go_to(next);
                self.by_keys = true;
            }
            vk::LEFT | vk::RIGHT if self.by_keys && !self.typing => {
                return if self.step(self.focus, if key == vk::LEFT { -1 } else { 1 }) { Reply::tick() } else { Reply::default() };
            }
            vk::ENTER | vk::SPACE if self.by_keys => return self.press(self.focus),
            _ => return Reply::default(),
        }
        Reply::draw()
    }

    fn down(&mut self) -> Reply {
        self.by_keys = false;
        let spot = self.spot();
        if self.drop.is_some() {
            return match spot {
                Some(Spot::Pick(i)) => self.pick(i),
                _ => {
                    self.drop = None;
                    Reply::draw()
                }
            };
        }
        self.typing = false;
        match spot {
            Some(Spot::Close) => return Reply::close(),
            Some(Spot::Move) => self.drag = Some(Drag::Move(self.mouse)),
            Some(Spot::Size) => self.drag = Some(Drag::Size([self.frame.w - self.mouse[0], self.frame.h - self.mouse[1]])),
            Some(Spot::Search) => self.typing = true,
            Some(Spot::Clear) => {
                self.search.clear();
                self.scroll = 0.0;
            }
            Some(Spot::Group(g) | Spot::Addon(g)) if self.locked(g) => return Reply::default(),
            Some(Spot::Group(g) | Spot::Addon(g)) => {
                self.go_to(g);
                return Reply::tick();
            }
            Some(Spot::Slide(row, track)) => {
                self.focus = row;
                self.drag = Some(Drag::Slide(row, track));
                let (s, f) = (self.size, self.frame);
                let own = self.item(row).is_some_and(|i| i.key == MENU_SIZE_ITEM);
                self.grip = own.then(|| (Rect::new((f.x + track.x) * s, (f.y + track.y) * s, track.w * s, track.h * s), track));
                self.slide(row, track);
            }
            Some(Spot::Step(row, by)) => {
                self.focus = row;
                self.step(row, by);
                return Reply::tick();
            }
            Some(Spot::List(row)) => {
                self.focus = row;
                return self.press(row);
            }
            Some(Spot::Row(row)) => {
                self.focus = row;
                // (Of the rest of a row only a switch answers.)
                if matches!(self.item(row).map(|i| &i.kind), Some(Kind::Switch(_))) {
                    return self.press(row);
                }
            }
            Some(Spot::Bar) => self.drag = Some(Drag::Bar(self.mouse[1])),
            Some(Spot::SideBar) => {
                if let Some(bar) = handle(self.side, self.side_all, self.side_scroll) {
                    // (Beside the handle, its middle comes to the mouse.)
                    let on = self.mouse[1] >= bar.y && self.mouse[1] <= bar.bottom();
                    let held = if on { self.mouse[1] - bar.y } else { bar.h / 2.0 };
                    self.side_to(held);
                    self.drag = Some(Drag::SideBar(held));
                }
            }
            _ => {}
        }
        Reply::draw()
    }

    fn moved(&mut self, to: [f32; 2]) -> Reply {
        let before = self.spot();
        self.mouse = to;
        match &mut self.drag {
            Some(Drag::Move(held)) => {
                self.frame.x += to[0] - held[0];
                self.frame.y += to[1] - held[1];
                // (The window went along with the mouse: in it, the mouse is where it was.)
                self.mouse = *held;
                return Reply::draw();
            }
            Some(Drag::Size(more)) => {
                self.frame.w = to[0] + more[0];
                self.frame.h = to[1] + more[1];
                return Reply::draw();
            }
            Some(Drag::Slide(row, track)) => {
                let (row, track) = (*row, *track);
                return self.slide(row, track);
            }
            Some(Drag::Bar(last)) => {
                self.scroll += (to[1] - *last) * self.content / self.area.h.max(1.0);
                *last = to[1];
                return Reply::draw();
            }
            Some(Drag::SideBar(held)) => {
                let held = *held;
                self.side_to(held);
                return Reply::draw();
            }
            None => {}
        }
        if self.spot() == before { Reply::default() } else { Reply::draw() }
    }

    fn height(&mut self, fonts: &Fonts, g: usize, i: usize, wide: f32) -> f32 {
        let item = &self.groups[g].items[i];
        let key = (item.key.clone(), wide as u32);
        if let Some(&h) = self.heights.get(&key) {
            return h;
        }
        let label = fonts.measure(&item.label, LABEL.wrap(), wide)[1];
        let help = if item.help.is_empty() { 0.0 } else { fonts.measure(&item.help, HELP.wrap(), wide)[1] + 3.0 };
        let h = (label + help + 24.0).max(62.0);
        self.heights.insert(key, h);
        h
    }

    fn draw_side(&mut self, p: &Painter) {
        let area = self.side;
        // (The optional mods stand at the end, half a line further away.)
        let gap = (LINE + 4.0) / 2.0;
        let apart = self.groups.iter().position(|g| g.addon.is_some()).filter(|&g| g > 0).unwrap_or(usize::MAX);
        let all = self.groups.len() as f32 * (LINE + 4.0) + if apart == usize::MAX { 0.0 } else { gap };
        self.side_all = all;
        if std::mem::take(&mut self.side_reveal) {
            let from = self.group as f32 * (LINE + 4.0) + if self.group >= apart { gap } else { 0.0 };
            reveal(&mut self.side_scroll, from, from + LINE, area.h);
        }
        self.side_scroll = self.side_scroll.clamp(0.0, (all - area.h).max(0.0));
        let bar = handle(area, all, self.side_scroll);
        let wide = area.w - if bar.is_some() { 12.0 } else { 0.0 };
        let hover = self.spot();
        let searching = !self.search.trim().is_empty();
        let mut spots = Vec::new();
        p.clipped(area, || {
            if apart != usize::MAX {
                let y = area.y + apart as f32 * (LINE + 4.0) + (gap - 4.0) / 2.0 - self.side_scroll;
                p.stroke([area.x + 4.0, y], [area.x + wide - 4.0, y], 1.0, rgb(0xFFFFFF, 0.10));
            }
            for (g, group) in self.groups.iter().enumerate() {
                let r = Rect::new(area.x, area.y + g as f32 * (LINE + 4.0) + if g >= apart { gap } else { 0.0 } - self.side_scroll, wide, LINE);
                if r.bottom() < area.y || r.y > area.bottom() {
                    continue;
                }
                let chosen = g == self.group && !searching;
                if chosen {
                    p.fill(r, 12.0, Fill::Across(&[(0.0, rgb(AMBER, 0.55)), (1.0, rgb(YELLOW, 0.22))]));
                    p.dot([r.x + 14.0, r.y + LINE / 2.0], 3.2, Fill::Plain(ACCENT));
                } else if (hover == Some(Spot::Group(g)) || hover == Some(Spot::Addon(g))) && !group.locked {
                    p.fill(r, 12.0, Fill::Plain(rgb(0xFFFFFF, 0.06)));
                }
                let color = if group.locked { rgb(0xFFFFFF, 0.24) } else if chosen { TEXT } else { DIM };
                let left = if group.addon.is_some() { 48.0 } else { 27.0 };
                p.middle(&group.name, Rect::new(r.x + left, r.y, r.w - 39.0 - left, LINE), style(13.5, if chosen { 620 } else { 500 }, color));
                if !group.locked {
                    let count = group.items.len().to_string();
                    p.middle(&count, Rect::new(r.right() - 40.0, r.y, 28.0, LINE), mono(10.5, FAINT).plain().align(Align::Right));
                }
                spots.push((r, Spot::Group(g)));
                if group.addon.is_some() {
                    p.puzzle(Rect::new(r.x + 26.0, r.y + LINE / 2.0 - 9.0, 17.0, 17.0), if group.locked { 0.6 } else { 1.0 });
                    spots.push((Rect::new(r.x + 22.0, r.y, 25.0, LINE), Spot::Addon(g)));
                }
            }
        });
        // (Only what can be seen can be pressed.)
        for (r, s) in spots {
            let top = r.y.max(area.y);
            let seen = Rect::new(r.x, top, r.w, r.bottom().min(area.bottom()) - top);
            if seen.h > 0.0 {
                self.spots.push((seen, s));
            }
        }
        if let Some(bar) = bar {
            let held = hover == Some(Spot::SideBar) || matches!(self.drag, Some(Drag::SideBar(_)));
            p.fill(Rect::new(bar.x, area.y, bar.w, area.h), 2.5, Fill::Plain(rgb(0xFFFFFF, 0.07)));
            p.fill(bar, 2.5, Fill::Plain(rgb(YELLOW, if held { 0.95 } else { 0.60 })));
            self.spots.push((Rect::new(bar.x - 5.0, area.y, 15.0, area.h), Spot::SideBar));
        }
    }

    /// Beside the tab of an optional mod under the mouse: that it is one.
    fn draw_why(&self, p: &Painter) {
        let g = match self.spot() {
            Some(Spot::Group(g)) if self.locked(g) => g,
            Some(Spot::Addon(g)) => g,
            _ => return,
        };
        let Some(&(tab, _)) = self.spots.iter().find(|(_, s)| *s == Spot::Group(g)) else { return };
        let Some(why) = self.groups.get(g).and_then(|g| g.addon.as_deref()) else { return };
        let look = style(13.0, 500, TEXT).wrap();
        let [w, h] = p.fonts.measure(why, look, 290.0);
        let high = h + 24.0;
        let y = (tab.y + (tab.h - high) / 2.0).clamp(HEAD + 6.0, (self.frame.h - FOOT - high).max(HEAD + 6.0));
        let r = Rect::new(tab.right() + 12.0, y, w + 34.0, high);
        p.fill(r, 14.0, Fill::Slant(&[(0.0, rgb(0x221C0D, 1.0)), (1.0, rgb(0x131009, 1.0))]));
        p.line(r, 14.0, 1.0, Fill::Plain(rgb(0xFFD54A, 0.40)));
        p.text(why, Rect::new(r.x + 16.0, r.y + 12.0, w + 2.0, h + 4.0), look);
    }

    fn draw_rows(&mut self, p: &Painter) {
        let rows = self.rows();
        let area = self.area;
        let control = if self.large { (area.w * 0.42).clamp(210.0, 300.0) } else { (area.w * 0.36).clamp(190.0, 250.0) };
        let wide = area.w - control - 52.0;
        let heights: Vec<f32> = rows.iter().map(|&(g, i)| self.height(p.fonts, g, i, wide)).collect();
        self.content = heights.iter().map(|h| h + 8.0).sum();
        self.focus = self.focus.min(rows.len().saturating_sub(1));
        if std::mem::take(&mut self.reveal) {
            let from: f32 = heights.iter().take(self.focus).map(|h| h + 8.0).sum();
            reveal(&mut self.scroll, from, from + heights.get(self.focus).copied().unwrap_or(0.0), area.h);
        }
        self.scroll = self.scroll.clamp(0.0, (self.content - area.h).max(0.0));
        let hover = if self.drop.is_some() { None } else { self.spot() };
        let mut spots = Vec::new();
        p.clipped(area, || {
            if rows.is_empty() {
                let text = self.say("Nothing found.", "Nada encontrado.", "Sin resultados.");
                p.middle(text, area, style(14.0, 450, FAINT).align(Align::Center));
            }
            let mut y = area.y - self.scroll;
            for (row, &(g, i)) in rows.iter().enumerate() {
                let item = &self.groups[g].items[i];
                let r = Rect::new(area.x, y, area.w - 10.0, heights[row]);
                y += heights[row] + 8.0;
                if r.bottom() < area.y || r.y > area.bottom() {
                    continue;
                }
                card(p, r, 16.0, self.by_keys && row == self.focus);
                if matches!(hover, Some(Spot::Row(n) | Spot::Slide(n, _) | Spot::Step(n, _) | Spot::List(n)) if n == row) {
                    p.fill(r, 16.0, Fill::Plain(rgb(0xFFFFFF, 0.035)));
                }
                spots.push((r, Spot::Row(row)));
                let high = p.text(&item.label, Rect::new(r.x + 18.0, r.y + 11.0, wide, 100.0), LABEL.wrap());
                p.text(&item.help, Rect::new(r.x + 18.0, r.y + 14.0 + high, wide, 200.0), HELP.wrap());
                let c = Rect::new(r.right() - control - 16.0, r.y, control, r.h);
                control_of(p, &item.kind, c, row, hover, &mut spots);
                if let Some(note) = &item.note {
                    sign(p, &note.text, note.tone, c.right() - 62.0, c.y + c.h / 2.0, c.w - 62.0);
                }
            }
        });
        // (Only what can be seen can be pressed.)
        for (r, s) in spots {
            let top = r.y.max(area.y);
            let seen = Rect::new(r.x, top, r.w, r.bottom().min(area.bottom()) - top);
            if seen.h > 0.0 {
                self.spots.push((seen, s));
            }
        }
        if self.content > area.h {
            let high = (area.h * area.h / self.content).max(36.0);
            let at = area.y + (area.h - high) * self.scroll / (self.content - area.h);
            let bar = Rect::new(area.right() - 4.0, at, 4.0, high);
            p.fill(Rect::new(bar.x, area.y, 4.0, area.h), 2.0, Fill::Plain(rgb(0xFFFFFF, 0.05)));
            p.fill(bar, 2.0, Fill::Plain(rgb(0xFFE9A8, 0.40)));
            self.spots.push((Rect::new(bar.x - 4.0, at, 14.0, high), Spot::Bar));
        }
    }

    fn draw_drop(&mut self, p: &Painter) {
        let Some(row) = self.drop.as_ref().map(|d| d.row) else { return };
        let values = match self.item(row).map(|i| &i.kind) {
            Some(Kind::Choice { values, .. }) => values.clone(),
            _ => Vec::new(),
        };
        let from = self.spots.iter().find(|(_, s)| *s == Spot::List(row)).map(|&(r, _)| r);
        let (Some(from), false) = (from, values.is_empty()) else {
            self.drop = None;
            return;
        };
        let current = match self.item(row).map(|i| &i.kind) {
            Some(Kind::Choice { index, .. }) => *index,
            _ => 0,
        };
        let bounds = Rect::new(12.0, 12.0, self.frame.w - 24.0, self.frame.h - 24.0);
        let widest = values.iter().map(|v| p.fonts.measure(v, VALUE, 900.0)[0]).fold(0.0, f32::max);
        let w = (widest + 48.0).max(from.w + 60.0).min(460.0).min(bounds.w);
        let h = (values.len() as f32 * LINE + 12.0).min(8.5 * LINE).min(bounds.h);
        let mut y = from.bottom() + 6.0;
        if y + h > bounds.bottom() {
            y = if from.y - h - 6.0 >= bounds.y { from.y - h - 6.0 } else { bounds.bottom() - h };
        }
        let r = Rect::new((from.right() + 30.0 - w).clamp(bounds.x, bounds.right() - w), y, w, h);
        let mouse = self.mouse;
        let by_keys = self.by_keys;
        let drop = self.drop.as_mut().expect("looked at above");
        drop.area = r;
        let hole = r.inset(6.0);
        if std::mem::take(&mut drop.reveal) {
            reveal(&mut drop.scroll, drop.focus as f32 * LINE, (drop.focus + 1) as f32 * LINE, hole.h);
        }
        drop.scroll = drop.scroll.clamp(0.0, (values.len() as f32 * LINE - hole.h).max(0.0));
        p.fill(Rect::new(0.0, 0.0, self.frame.w, self.frame.h), RADIUS, Fill::Plain(rgb(0x030302, 0.45)));
        drop_ground(p, r);
        let mut spots = Vec::new();
        p.clipped(hole, || {
            for (i, value) in values.iter().enumerate() {
                let line = Rect::new(hole.x, hole.y + i as f32 * LINE - drop.scroll, hole.w, LINE);
                if line.bottom() < hole.y || line.y > hole.bottom() {
                    continue;
                }
                let lit = if by_keys { i == drop.focus } else { line.has(mouse) && hole.has(mouse) };
                if lit {
                    p.fill(line.inset(1.0), 10.0, Fill::Across(&[(0.0, rgb(AMBER, 0.55)), (1.0, rgb(YELLOW, 0.30))]));
                }
                if i == current {
                    p.dot([line.x + 13.0, line.y + LINE / 2.0], 3.2, Fill::Plain(ACCENT));
                }
                let color = if lit || i == current { TEXT } else { DIM };
                p.middle(value, Rect::new(line.x + 26.0, line.y, line.w - 34.0, LINE), style(13.0, 500, color));
                spots.push((line, Spot::Pick(i)));
            }
        });
        let all = values.len() as f32 * LINE;
        if all > hole.h {
            let high = (hole.h * hole.h / all).max(24.0);
            let at = hole.y + (hole.h - high) * drop.scroll / (all - hole.h);
            p.fill(Rect::new(r.right() - 6.0, at, 3.0, high), 1.5, Fill::Plain(rgb(0xFFE9A8, 0.45)));
        }
        self.spots.extend(spots.into_iter().filter(|(s, _)| s.bottom() > hole.y && s.y < hole.bottom()));
    }
}

const LABEL: Style = style(14.5, 600, TEXT);
const HELP: Style = style(12.0, 420, DIM);
const VALUE: Style = style(13.0, 550, TEXT);

/// A sign with a dot, its right end at `right`. Its colours do not follow that of the menu.
fn sign(p: &Painter, text: &str, tone: Tone, right: f32, middle: f32, longest: f32) {
    let look = Style { color: if tone == Tone::Off { DIM } else { TEXT }, ..VALUE };
    let w = (p.fonts.measure(text, look, longest)[0] + 44.0).min(longest);
    let r = Rect::new(right - w, middle - 15.0, w, 30.0);
    let hue = match tone {
        Tone::Good => Some(from_hsl(145.0, 0.65, 0.55)),
        Tone::Wait => Some([1.0, 0.80, 0.16, 1.0]),
        Tone::Off => None,
    };
    if let Some([red, green, blue, _]) = hue {
        let c = [red, green, blue, 0.28];
        p.fill(r, 15.0, Fill::Exact(&[(0.0, c), (1.0, c)]));
    } else {
        p.fill(r, 15.0, Fill::Plain(rgb(0xFFFFFF, 0.08)));
    }
    let c = hue.unwrap_or(DIM);
    p.dot([r.x + 16.0, middle], 4.0, Fill::Exact(&[(0.0, c), (1.0, c)]));
    p.middle(text, Rect::new(r.x + 27.0, r.y, r.w - 36.0, r.h), look);
}
fn control_of(p: &Painter, kind: &Kind, c: Rect, row: usize, hover: Option<Spot>, spots: &mut Vec<(Rect, Spot)>) {
    let middle = c.y + c.h / 2.0;
    match kind {
        Kind::Info { value, tone } => sign(p, value, *tone, c.right(), middle, c.w),
        Kind::Button(text) => {
            let w = (p.fonts.measure(text, VALUE, c.w)[0] + 40.0).clamp(96.0, c.w);
            let r = Rect::new(c.right() - w, middle - 17.0, w, 34.0);
            let lit = hover == Some(Spot::List(row));
            p.fill(r, 17.0, Fill::Plain(rgb(YELLOW, if lit { 0.34 } else { 0.18 })));
            p.line(r, 17.0, 1.0, Fill::Plain(rgb(YELLOW, if lit { 0.9 } else { 0.5 })));
            p.middle(text, r.inset(6.0), VALUE.align(Align::Center));
            spots.push((r, Spot::List(row)));
        }
        Kind::Switch(on) => {
            let r = Rect::new(c.right() - 48.0, middle - 13.0, 48.0, 26.0);
            if *on {
                p.fill(r, 13.0, Fill::Across(&GOLD));
            } else {
                p.fill(r, 13.0, Fill::Plain(rgb(0xFFFFFF, 0.13)));
            }
            let x = if *on { r.right() - 13.0 } else { r.x + 13.0 };
            p.dot([x, middle], 9.5, Fill::Plain(if *on { WHITE } else { rgb(0xDDD8CB, 0.85) }));
        }
        Kind::Slider { index, steps, value, max } => {
            let track = Rect::new(c.x + 8.0, middle + 8.0, c.w - 16.0, 5.0);
            let part = if *steps == 0 { 0.0 } else { *index as f32 / *steps as f32 };
            p.fill(track, 2.5, Fill::Plain(rgb(0xFFFFFF, 0.12)));
            if part > 0.0 {
                let full = [(0.0, GOLD[0].1), (0.55 / part, GOLD[1].1), (1.0 / part, GOLD[2].1)];
                // (The colours belong to the whole track, not to the part that is filled.)
                let shown: &[(f32, Color)] = if part < 0.56 { &[(0.0, GOLD[0].1), (1.0, rgb(YELLOW, 1.0))] } else { &full };
                p.fill(Rect::new(track.x, track.y, track.w * part, track.h), 2.5, Fill::Across(shown));
            }
            let knob = [track.x + track.w * part, track.y + 2.5];
            p.dot(knob, 12.0, Fill::Plain(rgb(LEMON, 0.20)));
            p.dot(knob, 8.5, Fill::Plain(WHITE));
            let line = Rect::new(track.x, middle - 20.0, track.w, 18.0);
            let small = mono(11.0, FAINT).plain();
            let over = format!("/{max}");
            let w = p.fonts.measure(&over, small, 100.0)[0];
            p.text(&over, line, small.align(Align::Right));
            p.text(value, Rect::new(line.x, line.y - 1.5, line.w - w - 1.0, line.h), Style { color: ACCENT, ..mono(12.5, ACCENT).plain() }.align(Align::Right));
            spots.push((Rect::new(track.x - 8.0, track.y - 12.0, track.w + 16.0, 29.0), Spot::Slide(row, track)));
        }
        Kind::Color { index, steps } => {
            let track = Rect::new(c.x + 8.0, middle - 5.0, c.w - 16.0, 10.0);
            let part = if *steps == 0 { 0.0 } else { *index as f32 / *steps as f32 };
            let rainbow: Vec<_> = (0..=12).map(|i| (i as f32 / 12.0, from_hsl(i as f32 * 29.999, 0.95, 0.60))).collect();
            p.fill(track, 5.0, Fill::Exact(&rainbow));
            let knob = [track.x + track.w * part, middle];
            p.dot(knob, 13.0, Fill::Plain(rgb(0x000000, 0.35)));
            p.dot(knob, 11.0, Fill::Plain(WHITE));
            p.dot(knob, 7.5, Fill::Plain(rgb(YELLOW, 1.0)));
            spots.push((Rect::new(track.x - 8.0, middle - 15.0, track.w + 16.0, 30.0), Spot::Slide(row, track)));
        }
        Kind::Choice { values, index } => {
            let r = Rect::new(c.x, middle - 17.0, c.w, 34.0);
            p.fill(r, 17.0, Fill::Plain(rgb(0x000000, 0.28)));
            p.line(r, 17.0, 1.0, Fill::Plain(rgb(0xFFFFFF, 0.10)));
            let sides = [(Rect::new(r.x, r.y, 32.0, r.h), -1, 2), (Rect::new(r.right() - 32.0, r.y, 32.0, r.h), 1, 0)];
            for (side, by, turn) in sides {
                let lit = hover == Some(Spot::Step(row, by));
                p.arrow([side.x + 16.0, middle], 9.0, turn, if lit { ACCENT } else { DIM });
            }
            let inner = Rect::new(r.x + 32.0, r.y, r.w - 64.0, r.h);
            let shown = values.get(*index).map_or("—", String::as_str);
            let color = if hover == Some(Spot::List(row)) { ACCENT } else { TEXT };
            p.middle(shown, inner, Style { color, ..VALUE }.align(Align::Center));
            spots.push((inner, Spot::List(row)));
            for (side, by, _) in sides {
                spots.push((side, Spot::Step(row, by)));
            }
        }
    }
}

impl View for Menu {
    fn solid(&self) -> f32 {
        self.solid
    }

    fn place(&mut self, _: &Fonts, room: [f32; 2]) -> Rect {
        self.room = room;
        self.fit();
        self.frame
    }

    fn draw(&mut self, p: &Painter) {
        let whole = Rect::new(0.0, 0.0, self.frame.w, self.frame.h);
        ground_as(p, whole, RADIUS, self.solid);
        p.fonts.large.set(self.large);
        let mut much = 1.0;
        if let Some(intro) = &mut self.intro {
            intro.draw(p, whole.w, whole.h);
            much = intro.menu_part();
        }
        if much > 0.0 {
            p.faded(whole, much, || self.draw_menu(p));
        }
        p.fonts.large.set(false);
    }

    fn event(&mut self, event: Event) -> Reply {
        if let Some(intro) = &mut self.intro {
            if let Event::Moved(to) | Event::Down(to) = event {
                self.mouse = to;
            }
            let reply = intro.event(event, &self.source);
            self.language = intro.language;
            return reply;
        }
        self.heard(event)
    }

    fn tick(&mut self, now: u64) -> bool {
        let Some(intro) = &mut self.intro else { return self.resize(now) | self.thicken() | self.look(now) };
        let again = intro.tick(now);
        if !intro.over() {
            // (Its words are in the new language by the time it is seen.)
            return again | (intro.menu_part() == 0.0 && self.look(now));
        }
        self.intro = None;
        self.look(now);
        true
    }
}

impl Menu {
    fn draw_menu(&mut self, p: &Painter) {
        let (w, h) = (self.frame.w, self.frame.h);
        let hover = self.spot();
        self.spots.clear();

        // The head: the window is dragged by it.
        self.spots.push((Rect::new(0.0, 0.0, w, HEAD), Spot::Move));
        let orb = [41.0, HEAD / 2.0 + 1.0];
        p.glow(orb, [34.0, 34.0], rgb(YELLOW, 0.20), Rect::new(0.0, 0.0, 90.0, HEAD), RADIUS);
        p.sign(Rect::new(orb[0] - 21.0, orb[1] - 21.0, 42.0, 42.0));
        p.text_with("TOJI Mods", Rect::new(70.0, 14.0, 200.0, 40.0), style(23.0, 700, TEXT), Fill::Across(&GOLD));
        p.dot([74.0, 54.5], 2.8, Fill::Plain(ACCENT));
        p.text(self.say("SETTINGS", "CONFIGURAÇÕES", "CONFIGURACIÓN"), Rect::new(83.0, 47.0, 200.0, 20.0), mono(10.0, FAINT));

        let close = Rect::new(w - 54.0, 20.0, 34.0, 34.0);
        p.fill(close, 17.0, Fill::Plain(rgb(0xFFFFFF, if hover == Some(Spot::Close) { 0.18 } else { 0.08 })));
        let (cx, cy) = (close.x + 17.0, close.y + 17.0);
        p.stroke([cx - 5.0, cy - 5.0], [cx + 5.0, cy + 5.0], 1.7, TEXT);
        p.stroke([cx - 5.0, cy + 5.0], [cx + 5.0, cy - 5.0], 1.7, TEXT);

        let wide = (w * 0.30).clamp(190.0, 300.0);
        let find = Rect::new(close.x - 12.0 - wide, 20.0, wide, 34.0);
        p.fill(find, 17.0, Fill::Plain(rgb(0x000000, 0.28)));
        p.line(find, 17.0, 1.0, Fill::Plain(if self.typing { rgb(0xFFD54A, 0.8) } else { rgb(0xFFFFFF, 0.10) }));
        p.dot([find.x + 18.0, cy - 1.0], 5.0, Fill::Plain(FAINT));
        p.dot([find.x + 18.0, cy - 1.0], 3.4, Fill::Plain(rgb(0x0C0B08, 1.0)));
        p.stroke([find.x + 21.5, cy + 2.5], [find.x + 25.0, cy + 6.0], 1.7, FAINT);
        let inside = Rect::new(find.x + 34.0, find.y, find.w - 66.0, find.h);
        if self.search.is_empty() && !self.typing {
            p.middle(self.say("Search a setting…", "Buscar um ajuste…", "Buscar un ajuste…"), inside, style(13.0, 450, FAINT));
        } else {
            p.middle(&self.search, inside, style(13.0, 500, TEXT));
            if self.typing && self.now / 500 % 2 == 0 {
                let x = inside.x + p.fonts.measure(&self.search, style(13.0, 500, TEXT), 1000.0)[0].min(inside.w) + 1.0;
                p.stroke([x, cy - 8.0], [x, cy + 8.0], 1.4, ACCENT);
            }
        }
        self.spots.push((find, Spot::Search));
        if !self.search.is_empty() {
            let r = Rect::new(find.right() - 30.0, find.y, 26.0, find.h);
            p.middle("×", r, style(16.0, 500, DIM).align(Align::Center));
            self.spots.push((r, Spot::Clear));
        }
        self.spots.push((close, Spot::Close));
        p.stroke([20.0, HEAD], [w - 20.0, HEAD], 1.0, rgb(0xFFFFFF, 0.07));

        // The mods on the left, the settings of one on the right.
        let side = if self.large { (w * 0.30).clamp(240.0, 320.0) } else { (w * 0.25).clamp(196.0, 260.0) };
        self.side = Rect::new(16.0, HEAD + 14.0, side, h - HEAD - FOOT - 14.0);
        self.draw_side(p);
        let left = side + 34.0;
        let searching = !self.search.trim().is_empty();
        let name = if searching {
            self.say("Results", "Resultados", "Resultados").to_owned()
        } else {
            self.groups.get(self.group).map(|g| g.name.clone()).unwrap_or_default()
        };
        let count = self.rows().len();
        let word = if count == 1 { self.say("SETTING", "AJUSTE", "AJUSTE") } else { self.say("SETTINGS", "AJUSTES", "AJUSTES") };
        p.text(&name, Rect::new(left + 2.0, HEAD + 14.0, w - left - 150.0, 30.0), style(19.0, 680, TEXT));
        p.text(&format!("{count} {word}"), Rect::new(w - 160.0, HEAD + 21.0, 136.0, 20.0), mono(10.5, FAINT).align(Align::Right));
        let top = HEAD + 50.0;
        self.area = Rect::new(left, top, w - left - 14.0, h - top - FOOT);
        self.draw_rows(p);

        p.stroke([20.0, h - FOOT + 4.0], [w - 20.0, h - FOOT + 4.0], 1.0, rgb(0xFFFFFF, 0.07));
        let name = menu_key_name().to_uppercase();
        let name = name.as_str();
        let keys = self.language.say(
            [(name, "close"), ("↑ ↓", "move"), ("← →", "change"), ("ENTER", "open"), ("PGUP PGDN", "other mod")],
            [(name, "fechar"), ("↑ ↓", "mover"), ("← →", "alterar"), ("ENTER", "abrir"), ("PGUP PGDN", "trocar de mod")],
            [(name, "cerrar"), ("↑ ↓", "mover"), ("← →", "cambiar"), ("ENTER", "abrir"), ("PGUP PGDN", "otro mod")],
        );
        let credit = &format!("TOJI Mods {}", crate::VERSION);
        let small = style(11.5, 520, DIM);
        let wide = p.fonts.measure(credit, small, 400.0)[0] + 2.0;
        p.middle(credit, Rect::new(w - 38.0 - wide, h - 31.0, wide, 20.0), small);
        hints(p, Rect::new(22.0, h - 31.0, w - 38.0 - wide - 40.0, 20.0), &keys);
        for i in 0..3 {
            let d = 5.0 + i as f32 * 5.0;
            p.stroke([w - 9.0 - d, h - 10.0], [w - 10.0, h - 9.0 - d], 1.3, if hover == Some(Spot::Size) { ACCENT } else { FAINT });
        }
        self.spots.push((Rect::new(w - 30.0, h - 30.0, 30.0, 30.0), Spot::Size));
        if self.drop.is_none() && self.drag.is_none() {
            self.draw_why(p);
        }
        self.draw_drop(p);
    }

    fn heard(&mut self, event: Event) -> Reply {
        match event {
            Event::Moved(to) => self.moved(to),
            Event::Down(at) => {
                self.mouse = at;
                self.down()
            }
            Event::Up => {
                if let Some(Drag::Move(_) | Drag::Size(_)) = self.drag.take() {
                    self.save_place();
                } else if self.grip.is_some() {
                    self.save_place();
                }
                Reply::default()
            }
            Event::Wheel(by) => {
                let by = -by * 90.0;
                if let Some(drop) = &mut self.drop {
                    drop.scroll += by;
                } else if self.side.has(self.mouse) {
                    self.side_scroll += by;
                } else {
                    self.scroll += by;
                }
                Reply::draw()
            }
            Event::Key(key) => self.key(key),
            Event::Char(c) if self.typing && self.drop.is_none() && !c.is_control() && self.search.chars().count() < 40 => {
                self.search.push(c);
                (self.focus, self.scroll) = (0, 0.0);
                Reply::draw()
            }
            Event::Char(_) => Reply::default(),
        }
    }

    fn look(&mut self, now: u64) -> bool {
        let blinks = self.typing && self.now / 500 != now / 500;
        self.now = now;
        if now < self.look_again || self.drag.is_some() {
            return blinks;
        }
        self.look_again = now + 600;
        let groups = (self.source.groups)();
        // (The language may have been changed right here.)
        let language = (self.source.language)();
        let large = low_vision();
        let changed = groups != self.groups || language != self.language || large != self.large;
        self.large = large;
        self.language = language;
        if changed {
            self.groups = groups;
            self.group = self.group.min(self.groups.len().saturating_sub(1));
            self.heights.clear();
        }
        changed || blinks
    }
}

// ================================================================== the dialog

pub(crate) struct Ask {
    dialog: Dialog,
    frame: Rect,
    /// Where each button lies.
    buttons: Vec<Rect>,
    focus: usize,
    /// Answered by the pad: its signs are shown.
    pub pad: bool,
    pub answered: Option<usize>,
    /// How long it still waits, when it last looked, and what the ring shows.
    left_ms: u64,
    looked_ms: Option<u64>,
    ring_ms: u64,
}

/// The ring is drawn anew so often.
const RING_MS: u64 = 80;

const ASK_WIDE: f32 = 452.0;
/// The one with the hearts, how large those are, how far their middles lie beside it, and how far they lean outwards.
const OFFER_WIDE: f32 = 336.0;
const HEART: f32 = 28.0;
const HEART_OUT: f32 = 30.0;
const HEART_LEAN: f32 = 22.0;

impl Ask {
    pub fn new(dialog: Dialog) -> Self {
        // (Beside the game nothing is chosen by moving on: each answer has its key.)
        let focus = if dialog.free { usize::MAX } else { 0 };
        let wait = dialog.wait_ms;
        Self { dialog, frame: Rect::default(), buttons: Vec::new(), focus, pad: false, answered: None, left_ms: wait, looked_ms: None, ring_ms: wait }
    }

    /// The same, but in front of the game and with all of its input.
    pub fn unfree(self) -> Self {
        Self::new(Dialog { free: false, ..self.dialog })
    }

    pub fn count(&self) -> usize {
        self.dialog.buttons.len()
    }

    /// It cannot be shown any more: the same as Esc.
    pub fn give_up(&mut self) {
        self.answer(self.dialog.buttons.len() - 1);
    }

    fn answer(&mut self, button: usize) -> Reply {
        if self.answered.is_none() {
            self.answered = Some(button);
            (self.dialog.answer)(button);
        }
        Reply::close()
    }

    /// How long is left, as a ring that closes.
    fn draw_ring(&self, p: &Painter, at: [f32; 2], ink: Color) {
        if self.dialog.wait_ms > 0 {
            p.ring(at, 7.0, 2.2, 1.0, [ink[0], ink[1], ink[2], 0.22 * ink[3]]);
            p.ring(at, 7.0, 2.2, self.left_ms as f32 / self.dialog.wait_ms as f32, ink);
        }
    }

    fn place_offer(&mut self, fonts: &Fonts, room: [f32; 2]) -> Rect {
        let inner = OFFER_WIDE - 36.0;
        let mut y = 40.0 + fonts.measure(&self.dialog.text, OFFER, inner)[1] + 12.0;
        self.buttons.clear();
        for b in &self.dialog.buttons {
            let h = words(fonts, b, inner - WORDS_LESS).iter().sum::<f32>() + 14.0;
            self.buttons.push(Rect::new(18.0, y, inner, h.max(36.0)));
            y += h.max(36.0) + 6.0;
        }
        let h = y + 10.0;
        let top = (room[1] * 0.60 - h / 2.0).min(room[1] - h - 20.0).max(10.0);
        self.frame = Rect::new((room[0] - OFFER_WIDE) / 2.0, top, OFFER_WIDE, h);
        self.frame
    }

    fn draw_offer(&self, p: &Painter) {
        let Rect { w, h, .. } = self.frame;
        // (Behind it: nothing of them shows through where the texts are.)
        p.heart([-HEART_OUT, h * 0.46], HEART, -HEART_LEAN);
        p.heart([w + HEART_OUT, h * 0.46], HEART, HEART_LEAN);
        p.clear(Rect::new(0.0, 0.0, w, h), RADIUS);
        ground(p, Rect::new(0.0, 0.0, w, h), RADIUS);
        p.text(&self.dialog.heading.to_uppercase(), Rect::new(18.0, 15.0, w - 36.0, 18.0), mono(10.5, DIM).align(Align::Center));
        p.text(&self.dialog.text, Rect::new(18.0, 36.0, w - 36.0, 200.0), OFFER);
        let count = self.dialog.buttons.len();
        for (i, (b, &r)) in self.dialog.buttons.iter().zip(&self.buttons).enumerate() {
            let last = i + 1 == count;
            self.draw_button(p, b, r, i, last);
        }
    }

    fn draw_button(&self, p: &Painter, b: &crate::Button, r: Rect, i: usize, last: bool) {
        let lit = i == self.focus;
        if lit {
            p.fill(r, 12.0, Fill::Across(&GOLD));
        } else {
            card(p, r, 12.0, false);
        }
        let ink = if lit { rgb(0x171203, 1.0) } else if last { DIM } else { TEXT };
        let soft = if lit { rgb(0x171203, 0.78) } else { DIM };
        let k = Rect::new(r.x + 9.0, r.y + r.h / 2.0 - 11.0, 34.0, 22.0);
        p.fill(k, 7.0, Fill::Plain(if lit { rgb(0x171203, 0.20) } else { rgb(0xFFFFFF, 0.10) }));
        let name = match (self.pad, last) {
            (true, _) => if last { "↓" } else { ["←", "→"][i.min(1)] }.to_owned(),
            (false, true) => "ESC".to_owned(),
            (false, false) => (i + 1).to_string(),
        };
        p.middle(&name, k, mono(10.5, ink).plain().align(Align::Center));
        let wide = r.w - WORDS_LESS;
        let [title, detail] = words(p.fonts, b, wide);
        let y = r.y + (r.h - title - detail) / 2.0;
        p.text(&b.title, Rect::new(r.x + 53.0, y, wide, 100.0), Style { color: ink, ..OFFER_CHOICE });
        p.text(&b.detail, Rect::new(r.x + 53.0, y + title, wide, 100.0), Style { color: soft, ..OFFER_DETAIL });
        if last {
            self.draw_ring(p, [r.right() - 20.0, r.y + r.h / 2.0], ink);
        }
    }
}

/// Of a button of the small one: what its key takes away of its width, and how high its two texts are.
const WORDS_LESS: f32 = 65.0;
fn words(fonts: &Fonts, b: &crate::Button, wide: f32) -> [f32; 2] {
    let detail = if b.detail.is_empty() { 0.0 } else { fonts.measure(&b.detail, OFFER_DETAIL, wide)[1] };
    [fonts.measure(&b.title, OFFER_CHOICE, wide)[1], detail]
}

impl View for Ask {
    fn around(&self) -> f32 {
        if self.dialog.hearts { HEART_OUT + 2.0 * HEART } else { 0.0 }
    }

    fn deaf_ms(&self) -> u64 {
        // (It comes by itself, in the middle of the game.)
        if self.dialog.hearts { 700 } else { 160 }
    }

    fn place(&mut self, fonts: &Fonts, room: [f32; 2]) -> Rect {
        if self.dialog.hearts {
            return self.place_offer(fonts, room);
        }
        let inner = ASK_WIDE - 48.0;
        let mut y = 52.0 + fonts.measure(&self.dialog.text, QUESTION, inner)[1] + 20.0;
        self.buttons.clear();
        for (i, b) in self.dialog.buttons.iter().enumerate() {
            let title = fonts.measure(&b.title, CHOICE, inner - 78.0)[1];
            let detail = if b.detail.is_empty() { 0.0 } else { fonts.measure(&b.detail, DETAIL, inner - 78.0)[1] + 2.0 };
            let last = i + 1 == self.dialog.buttons.len();
            let h = (title + detail + 24.0).max(if last { 46.0 } else { 58.0 });
            self.buttons.push(Rect::new(24.0, y, inner, h));
            y += h + 10.0;
        }
        let h = y + 14.0;
        // On the right, so that the two who talk can still be seen.
        let top = (room[1] * 0.54 - h / 2.0).min(room[1] - h - 40.0).max(10.0);
        let left = (room[0] * 0.64).min(room[0] - ASK_WIDE - 40.0).max(0.0);
        self.frame = Rect::new(left, top, ASK_WIDE, h);
        self.frame
    }

    fn draw(&mut self, p: &Painter) {
        if self.dialog.hearts {
            return self.draw_offer(p);
        }
        ground(p, Rect::new(0.0, 0.0, self.frame.w, self.frame.h), RADIUS);
        p.dot([29.0, 31.0], 3.6, Fill::Plain(ACCENT));
        p.text(&self.dialog.heading.to_uppercase(), Rect::new(41.0, 23.0, self.frame.w - 65.0, 20.0), mono(11.0, DIM));
        p.text(&self.dialog.text, Rect::new(24.0, 50.0, self.frame.w - 48.0, 400.0), QUESTION);
        let count = self.dialog.buttons.len();
        for (i, (b, &r)) in self.dialog.buttons.iter().zip(&self.buttons).enumerate() {
            let last = i + 1 == count;
            let lit = i == self.focus;
            if lit {
                p.fill(r, 16.0, Fill::Across(&GOLD));
            } else {
                card(p, r, 16.0, false);
            }
            let ink = if lit { rgb(0x171203, 1.0) } else if last { DIM } else { TEXT };
            let soft = if lit { rgb(0x171203, 0.78) } else { DIM };
            let wide = r.w - 78.0;
            let title = p.fonts.measure(&b.title, CHOICE, wide)[1];
            let detail = if b.detail.is_empty() { 0.0 } else { p.fonts.measure(&b.detail, DETAIL, wide)[1] + 2.0 };
            let y = r.y + (r.h - title - detail) / 2.0;
            p.text(&b.title, Rect::new(r.x + 18.0, y, wide, 100.0), Style { color: ink, ..CHOICE });
            p.text(&b.detail, Rect::new(r.x + 18.0, y + title + 2.0, wide, 100.0), Style { color: soft, ..DETAIL });
            let name = if last { "ESC".to_owned() } else { (i + 1).to_string() };
            let w = if last { 38.0 } else { 26.0 };
            let k = Rect::new(r.right() - w - 14.0, r.y + r.h / 2.0 - 12.0, w, 24.0);
            p.fill(k, 8.0, Fill::Plain(if lit { rgb(0x171203, 0.20) } else { rgb(0xFFFFFF, 0.10) }));
            p.middle(&name, k, mono(11.0, ink).plain().align(Align::Center));
            if last {
                self.draw_ring(p, [k.x - 18.0, r.y + r.h / 2.0], ink);
            }
        }
    }

    fn tick(&mut self, now_ms: u64) -> bool {
        // (While another program is in front nobody looks here, and the time stands still.)
        let passed = now_ms.saturating_sub(self.looked_ms.replace(now_ms).unwrap_or(now_ms)).min(100);
        if self.dialog.wait_ms == 0 || self.answered.is_some() {
            return false;
        }
        self.left_ms = self.left_ms.saturating_sub(passed);
        if self.left_ms == 0 {
            self.give_up();
            return true;
        }
        let again = self.ring_ms >= self.left_ms + RING_MS;
        if again {
            self.ring_ms = self.left_ms;
        }
        again
    }

    fn event(&mut self, event: Event) -> Reply {
        let count = self.buttons.len();
        let at = |place: [f32; 2]| self.buttons.iter().position(|r| r.has(place));
        match event {
            Event::Moved(to) => match at(to) {
                Some(i) if i != self.focus => {
                    self.focus = i;
                    Reply::draw()
                }
                _ => Reply::default(),
            },
            Event::Down(place) => match at(place) {
                Some(i) => self.answer(i),
                None => Reply::default(),
            },
            Event::Key(vk::UP | vk::LEFT) => {
                self.focus = (self.focus + count - 1) % count;
                Reply::tick()
            }
            Event::Key(vk::DOWN | vk::RIGHT | vk::TAB) => {
                self.focus = (self.focus + 1) % count;
                Reply::tick()
            }
            // (Who is jumping about as somebody comes has not answered.)
            Event::Key(vk::SPACE) if self.dialog.hearts => Reply::default(),
            Event::Key(vk::ENTER | vk::SPACE) => self.answer(self.focus),
            Event::Key(vk::ESC) => self.answer(count - 1),
            // The figures, those of the number pad too.
            Event::Key(k @ (0x31..=0x39 | 0x61..=0x69)) => {
                let i = (k & 0xF) as usize - 1;
                if i < count { self.answer(i) } else { Reply::default() }
            }
            _ => Reply::default(),
        }
    }
}

const QUESTION: Style = style(17.5, 620, TEXT).wrap();
const CHOICE: Style = style(15.0, 650, TEXT).wrap();
const DETAIL: Style = style(12.5, 450, DIM).wrap();
const OFFER: Style = style(14.5, 600, TEXT).wrap().align(Align::Center);
const OFFER_CHOICE: Style = style(13.0, 640, TEXT).wrap();
const OFFER_DETAIL: Style = style(11.5, 450, DIM).wrap();

// ================================================================== the list

struct Naming {
    title: String,
    longest: usize,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Row(usize),
    Close,
    Save,
    Cancel,
    Bar,
}

pub(crate) struct Rows {
    pub list: List,
    language: Language,
    frame: Rect,
    area: Rect,
    focus: usize,
    scroll: f32,
    reveal: bool,
    mouse: [f32; 2],
    spots: Vec<(Rect, Place)>,
    naming: Option<Naming>,
    drag: Option<f32>,
    now: u64,
    pub events: Vec<ListEvent>,
}

const LIST_WIDE: f32 = 408.0;
const LIST_HEAD: f32 = 116.0;
const LIST_ROW: f32 = 50.0;
const GAP: f32 = 6.0;

impl Rows {
    pub fn new(list: List, language: Language) -> Self {
        Self {
            list,
            language,
            frame: Rect::default(),
            area: Rect::default(),
            focus: 0,
            scroll: 0.0,
            reveal: true,
            mouse: [-1.0; 2],
            spots: Vec::new(),
            naming: None,
            drag: None,
            now: 0,
            events: Vec::new(),
        }
    }

    pub fn ask(&mut self, title: String, longest: usize) {
        self.naming = Some(Naming { title, longest, text: String::new() });
    }

    fn high(&self) -> f32 {
        self.list.rows.len() as f32 * (LIST_ROW + GAP) + if self.has_two_parts() { LABEL_GAP } else { 0.0 }
    }

    fn has_two_parts(&self) -> bool {
        self.list.rows.iter().any(|r| r.action) && self.list.rows.iter().any(|r| !r.action)
    }

    /// Where a row begins; the values come after a small heading.
    fn top(&self, row: usize) -> f32 {
        let after = self.has_two_parts() && !self.list.rows[row].action;
        row as f32 * (LIST_ROW + GAP) + if after { LABEL_GAP } else { 0.0 }
    }

    fn finish_naming(&mut self, save: bool) -> Reply {
        if let Some(n) = self.naming.take() {
            self.events.push(ListEvent::Text(save.then(|| n.text.trim().to_owned())));
        }
        Reply::tick()
    }

    fn pick(&mut self, row: usize) -> Reply {
        let Some(r) = self.list.rows.get(row) else { return Reply::default() };
        self.events.push(ListEvent::Pick(r.id));
        self.focus = row;
        Reply::tick()
    }

    fn spot(&self) -> Option<Place> {
        self.spots.iter().rev().find(|(r, _)| r.has(self.mouse)).map(|&(_, s)| s)
    }

    fn draw_naming(&self, p: &Painter, spots: &mut Vec<(Rect, Place)>) {
        let Some(n) = &self.naming else { return };
        let a = self.area;
        p.text(&n.title.to_uppercase(), Rect::new(a.x, a.y + 4.0, a.w, 20.0), mono(10.5, DIM));
        let count = format!("{} / {}", n.text.chars().count(), n.longest);
        p.text(&count, Rect::new(a.x, a.y + 4.0, a.w - 6.0, 20.0), mono(10.5, FAINT).plain().align(Align::Right));
        let field = Rect::new(a.x, a.y + 28.0, a.w - 6.0, 52.0);
        p.fill(field, 16.0, Fill::Plain(rgb(0x000000, 0.32)));
        p.line(field, 16.0, 1.2, Fill::Plain(rgb(0xFFD54A, 0.75)));
        let inside = Rect::new(field.x + 16.0, field.y, field.w - 32.0, field.h);
        let s = style(16.0, 550, TEXT);
        if n.text.is_empty() {
            let hint = self.language.say("Type a name…", "Digite um nome…", "Escribe un nombre…");
            p.middle(hint, inside, Style { color: FAINT, ..s });
        } else {
            p.middle(&n.text, inside, s);
        }
        if self.now / 500 % 2 == 0 {
            let x = inside.x + p.fonts.measure(&n.text, s, 1000.0)[0].min(inside.w) + 1.0;
            p.stroke([x, field.y + 15.0], [x, field.bottom() - 15.0], 1.5, ACCENT);
        }
        let save = Rect::new(a.x, field.bottom() + 16.0, a.w - 6.0, 50.0);
        big_button(p, save, self.language.say("Save preset  →", "Salvar predefinição  →", "Guardar preajuste  →"), true);
        spots.push((save, Place::Save));
        let cancel = Rect::new(a.x, save.bottom() + 12.0, a.w - 6.0, 40.0);
        let lit = self.spot() == Some(Place::Cancel);
        p.middle(self.language.say("Cancel", "Cancelar", "Cancelar"), cancel, style(14.0, 550, if lit { TEXT } else { DIM }).align(Align::Center));
        spots.push((cancel, Place::Cancel));
    }
}

const LABEL_GAP: f32 = 32.0;

impl View for Rows {
    fn place(&mut self, _: &Fonts, room: [f32; 2]) -> Rect {
        let content = if self.naming.is_some() { 230.0 } else { self.high() };
        let h = (LIST_HEAD + content + 52.0).min(room[1] - 140.0).max(300.0_f32.min(room[1]));
        self.frame = Rect::new(36.0, (room[1] - h) / 2.0, LIST_WIDE, h);
        self.area = Rect::new(18.0, LIST_HEAD, LIST_WIDE - 30.0, h - LIST_HEAD - 50.0);
        self.frame
    }

    fn draw(&mut self, p: &Painter) {
        let (w, h) = (self.frame.w, self.frame.h);
        let hover = self.spot();
        ground(p, Rect::new(0.0, 0.0, w, h), RADIUS);
        let orb = [44.0, 58.0];
        p.glow(orb, [46.0, 46.0], rgb(YELLOW, 0.40), Rect::new(0.0, 0.0, 120.0, LIST_HEAD), RADIUS);
        p.dot(orb, 27.0, Fill::Slant(&GOLD));
        let photo = self.list.photo.as_ref().is_some_and(|points| {
            p.dot(orb, 25.0, Fill::Plain(rgb(0x171203, 1.0)));
            p.portrait(orb, 25.0, points)
        });
        if !photo {
            // A figure: the head and the shoulders.
            p.dot(orb, 25.0, Fill::Slant(&GOLD));
            p.dot([orb[0], orb[1] - 6.0], 5.4, Fill::Plain(rgb(0x171203, 0.92)));
            p.fill(Rect::new(orb[0] - 9.5, orb[1] + 2.0, 19.0, 10.0), 5.0, Fill::Plain(rgb(0x171203, 0.92)));
        }
        p.dot([85.0, 33.0], 3.0, Fill::Plain(ACCENT));
        p.text(&self.list.heading.to_uppercase(), Rect::new(95.0, 25.0, w - 150.0, 20.0), mono(10.5, FAINT));
        p.text(&self.list.title, Rect::new(81.0, 40.0, w - 100.0, 36.0), style(23.0, 700, TEXT));
        p.text(&self.list.note, Rect::new(82.0, 73.0, w - 100.0, 24.0), style(13.0, 500, DIM));
        let mut spots = Vec::new();
        let close = Rect::new(w - 46.0, 16.0, 30.0, 30.0);
        p.fill(close, 15.0, Fill::Plain(rgb(0xFFFFFF, if hover == Some(Place::Close) { 0.18 } else { 0.08 })));
        let (cx, cy) = (close.x + 15.0, close.y + 15.0);
        p.stroke([cx - 4.5, cy - 4.5], [cx + 4.5, cy + 4.5], 1.6, TEXT);
        p.stroke([cx - 4.5, cy + 4.5], [cx + 4.5, cy - 4.5], 1.6, TEXT);
        spots.push((close, Place::Close));

        let foot = Rect::new(20.0, h - 34.0, w - 100.0, 20.0);
        if self.naming.is_some() {
            self.draw_naming(p, &mut spots);
            let keys = self.language.say([("ENTER", "save"), ("ESC", "cancel")], [("ENTER", "salvar"), ("ESC", "cancelar")], [("ENTER", "guardar"), ("ESC", "cancelar")]);
            hints(p, foot, &keys);
            self.spots = spots;
            return;
        }

        let count = self.list.rows.len();
        self.focus = self.focus.min(count.saturating_sub(1));
        let area = self.area;
        let content = self.high();
        if std::mem::take(&mut self.reveal) && count > 0 {
            let top = self.top(self.focus);
            // (With the first value its heading comes into sight, too.)
            reveal(&mut self.scroll, (top - LABEL_GAP).max(0.0), top + LIST_ROW, area.h);
        }
        self.scroll = self.scroll.clamp(0.0, (content - area.h).max(0.0));
        p.clipped(area, || {
            let first = self.list.rows.iter().position(|r| !r.action);
            for (i, row) in self.list.rows.iter().enumerate() {
                let r = Rect::new(area.x, area.y + self.top(i) - self.scroll, area.w - 8.0, LIST_ROW);
                if first == Some(i) && self.has_two_parts() {
                    let title = self.language.say("PRESETS", "PREDEFINIÇÕES", "PREAJUSTES");
                    p.text(title, Rect::new(r.x + 4.0, r.y - 21.0, r.w, 20.0), mono(10.5, FAINT));
                }
                if r.bottom() < area.y || r.y > area.bottom() {
                    continue;
                }
                let lit = i == self.focus;
                card(p, r, 15.0, lit);
                let mut room = r.w - 34.0;
                if !row.tag.is_empty() {
                    let wide = p.fonts.measure(&row.tag, style(11.5, 650, TEXT), 200.0)[0] + 22.0;
                    pill(p, Rect::new(r.right() - wide - 13.0, r.y + 13.0, wide, 24.0), &row.tag, row.look);
                    room -= wide + 6.0;
                }
                if row.action {
                    p.dot([r.x + 24.0, r.y + LIST_ROW / 2.0], 12.0, Fill::Plain(rgb(AMBER, 0.32)));
                    p.arrow([r.x + 24.0, r.y + LIST_ROW / 2.0], 8.0, 0, ACCENT);
                    p.middle(&row.label, Rect::new(r.x + 46.0, r.y, room - 30.0, r.h), style(14.5, 580, TEXT));
                } else {
                    let weight = if row.look == Tag::Active { 680 } else { 520 };
                    p.middle(&row.label, Rect::new(r.x + 17.0, r.y, room, r.h), style(14.5, weight, TEXT));
                }
                let top = r.y.max(area.y);
                spots.push((Rect::new(r.x, top, r.w, (r.bottom().min(area.bottom()) - top).max(0.0)), Place::Row(i)));
            }
        });
        if content > area.h {
            let high = (area.h * area.h / content).max(30.0);
            let at = area.y + (area.h - high) * self.scroll / (content - area.h);
            p.fill(Rect::new(area.right() - 1.0, at, 4.0, high), 2.0, Fill::Plain(rgb(0xFFE9A8, 0.40)));
            spots.push((Rect::new(area.right() - 5.0, at, 14.0, high), Place::Bar));
        }
        let keys = self.language.say([("↑ ↓", "move"), ("ENTER", "use"), ("ESC", "close")], [("↑ ↓", "mover"), ("ENTER", "usar"), ("ESC", "fechar")], [("↑ ↓", "mover"), ("ENTER", "usar"), ("ESC", "cerrar")]);
        hints(p, foot, &keys);
        if count > 0 {
            let small = mono(11.5, FAINT).plain();
            let of = format!(" / {count}");
            let wide = p.fonts.measure(&of, small, 100.0)[0];
            p.middle(&of, Rect::new(w - 100.0, h - 34.0, 80.0, 20.0), small.align(Align::Right));
            p.middle(&(self.focus + 1).to_string(), Rect::new(w - 100.0, h - 34.0, 80.0 - wide, 20.0), Style { color: ACCENT, ..small }.align(Align::Right));
        }
        self.spots = spots;
    }

    fn event(&mut self, event: Event) -> Reply {
        if self.naming.is_some() {
            match event {
                Event::Key(vk::ENTER) => return self.finish_naming(true),
                Event::Key(vk::ESC) => return self.finish_naming(false),
                Event::Key(vk::BACK) => {
                    if let Some(n) = &mut self.naming {
                        n.text.pop();
                    }
                    return Reply::draw();
                }
                Event::Char(c) => {
                    if let Some(n) = &mut self.naming
                        && (c.is_ascii_alphanumeric() || " -_".contains(c))
                        && n.text.chars().count() < n.longest
                    {
                        n.text.push(c);
                    }
                    return Reply::draw();
                }
                Event::Key(_) | Event::Wheel(_) => return Reply::default(),
                _ => {}
            }
        }
        let count = self.list.rows.len();
        match event {
            Event::Moved(to) => {
                if let Some(last) = &mut self.drag {
                    self.scroll += (to[1] - *last) * self.high() / self.area.h.max(1.0);
                    self.drag = Some(to[1]);
                    self.mouse = to;
                    return Reply::draw();
                }
                let before = self.spot();
                self.mouse = to;
                let now = self.spot();
                if let Some(Place::Row(i)) = now {
                    self.focus = i;
                }
                if now == before { Reply::default() } else { Reply::draw() }
            }
            Event::Down(at) => {
                self.mouse = at;
                match self.spot() {
                    Some(Place::Row(i)) => self.pick(i),
                    Some(Place::Close) => {
                        self.events.push(ListEvent::Closed);
                        Reply::close()
                    }
                    Some(Place::Save) => self.finish_naming(true),
                    Some(Place::Cancel) => self.finish_naming(false),
                    Some(Place::Bar) => {
                        self.drag = Some(at[1]);
                        Reply::default()
                    }
                    None => Reply::default(),
                }
            }
            Event::Up => {
                self.drag = None;
                Reply::default()
            }
            Event::Wheel(by) => {
                self.scroll -= by * 80.0;
                Reply::draw()
            }
            Event::Key(k @ (vk::UP | vk::DOWN | vk::PAGE_UP | vk::PAGE_DOWN)) if count > 0 => {
                self.focus = match k {
                    vk::UP => self.focus.checked_sub(1).unwrap_or(count - 1),
                    vk::DOWN => (self.focus + 1) % count,
                    vk::PAGE_UP => self.focus.saturating_sub(8),
                    _ => (self.focus + 8).min(count - 1),
                };
                self.reveal = true;
                Reply::draw()
            }
            Event::Key(vk::ENTER | vk::SPACE) => self.pick(self.focus),
            Event::Key(key) if key == vk::ESC || key == menu_key() => {
                self.events.push(ListEvent::Closed);
                Reply::close()
            }
            _ => Reply::default(),
        }
    }

    fn tick(&mut self, now: u64) -> bool {
        let blinks = self.naming.is_some() && self.now / 500 != now / 500;
        self.now = now;
        blinks
    }
}

// ================================================================== the panel of a scene

/// It only shows; the keys are read by the mod.
#[derive(Default, PartialEq)]
pub(crate) struct Panel {
    hud: Hud,
    /// The colour it was drawn in.
    hue: u32,
}

const PANEL_WIDE: f32 = 372.0;
const PANEL_HEAD: f32 = 100.0;
const PANEL_ROW: f32 = 34.0;
const PANEL_TITLE: Style = style(19.0, 680, TEXT);
const PANEL_KEY: Style = mono(11.5, TEXT).plain();

impl Panel {
    pub fn new(hud: Hud, hue: u32) -> Self {
        Self { hud, hue }
    }
}

impl View for Panel {
    fn place(&mut self, _: &Fonts, room: [f32; 2]) -> Rect {
        let h = PANEL_HEAD + self.hud.keys.len() as f32 * PANEL_ROW + 16.0;
        Rect::new((room[0] - PANEL_WIDE - 40.0).max(0.0), ((room[1] - h) * 0.52).max(0.0), PANEL_WIDE, h)
    }

    fn draw(&mut self, p: &Painter) {
        let w = PANEL_WIDE;
        let h = PANEL_HEAD + self.hud.keys.len() as f32 * PANEL_ROW + 16.0;
        ground(p, Rect::new(0.0, 0.0, w, h), RADIUS);
        p.dot([29.0, 31.0], 3.6, Fill::Plain(ACCENT));
        p.text(&self.hud.heading.to_uppercase(), Rect::new(41.0, 23.0, w - 65.0, 20.0), mono(11.0, DIM));
        p.text(&self.hud.title, Rect::new(24.0, 43.0, w - 48.0, 30.0), PANEL_TITLE);
        p.text(&self.hud.note, Rect::new(24.0, 70.0, w - 48.0, 24.0), style(12.5, 480, DIM));
        let keys = self.hud.keys.iter().map(|k| p.fonts.measure(&k.key, PANEL_KEY, 300.0)[0] + 16.0).fold(34.0, f32::max).min(150.0);
        for (i, key) in self.hud.keys.iter().enumerate() {
            let y = PANEL_HEAD + i as f32 * PANEL_ROW;
            if i > 0 {
                p.stroke([24.0, y], [w - 24.0, y], 1.0, rgb(0xFFFFFF, 0.055));
            }
            let k = Rect::new(24.0, y + 5.0, keys, 24.0);
            p.fill(k, 8.0, Fill::Plain(rgb(0xFFFFFF, 0.11)));
            p.middle(&key.key, k, PANEL_KEY.align(Align::Center));
            let value = style(12.5, 620, ACCENT);
            let wide = if key.value.is_empty() { 0.0 } else { p.fonts.measure(&key.value, value, 160.0)[0].min(140.0) + 4.0 };
            p.middle(&key.value, Rect::new(w - 24.0 - wide, y, wide, PANEL_ROW), value.align(Align::Right));
            p.middle(&key.what, Rect::new(k.right() + 12.0, y, w - 44.0 - k.right() - wide, PANEL_ROW), style(13.5, 520, TEXT));
        }
    }

    fn event(&mut self, _: Event) -> Reply {
        Reply::default()
    }
}

/// What some keys do, small and in the corner. The key is on the right, as in the game's own hints.
#[derive(Default, PartialEq)]
pub(crate) struct Tips {
    tips: Vec<HudKey>,
    /// The colour it was drawn in.
    hue: u32,
    size: [f32; 2],
}

const TIPS_ROW: f32 = 38.0;
const TIPS_EDGE: f32 = 10.0;
const TIPS_WHAT: Style = style(14.0, 600, TEXT);
const TIPS_VALUE: Style = style(13.0, 620, ACCENT);

impl Tips {
    pub fn new(tips: Vec<HudKey>, hue: u32) -> Self {
        Self { tips, hue, size: [0.0; 2] }
    }

    /// Whether it looks the same. (The size only follows from the rest.)
    pub fn same(&self, other: &Self) -> bool {
        self.hue == other.hue && self.tips == other.tips
    }

    fn key_wide(fonts: &Fonts, key: &str) -> f32 {
        (fonts.measure(key, PANEL_KEY, 200.0)[0] + 16.0).clamp(28.0, 110.0)
    }
}

impl View for Tips {
    fn place(&mut self, fonts: &Fonts, room: [f32; 2]) -> Rect {
        let wide = self.tips.iter().map(|t| {
            let value = if t.value.is_empty() { 0.0 } else { fonts.measure(&t.value, TIPS_VALUE, 400.0)[0] + 12.0 };
            fonts.measure(&t.what, TIPS_WHAT, 400.0)[0] + value + 14.0 + Self::key_wide(fonts, &t.key)
        });
        let w = (wide.fold(0.0, f32::max) + 40.0).ceil().clamp(220.0, 520.0);
        self.size = [w, self.tips.len() as f32 * TIPS_ROW + 2.0 * TIPS_EDGE];
        Rect::new((room[0] - w - 40.0).max(0.0), (room[1] - self.size[1] - 40.0).max(0.0), w, self.size[1])
    }

    fn draw(&mut self, p: &Painter) {
        let [w, h] = self.size;
        ground(p, Rect::new(0.0, 0.0, w, h), RADIUS);
        for (i, tip) in self.tips.iter().enumerate() {
            let y = TIPS_EDGE + i as f32 * TIPS_ROW;
            if i > 0 {
                p.stroke([18.0, y], [w - 18.0, y], 1.0, rgb(0xFFFFFF, 0.055));
            }
            let kw = Self::key_wide(p.fonts, &tip.key);
            let k = Rect::new(w - 18.0 - kw, y + 6.0, kw, 26.0);
            p.fill(k, 8.0, Fill::Plain(rgb(0xFFFFFF, 0.13)));
            p.middle(&tip.key, k, PANEL_KEY.align(Align::Center));
            let end = k.x - 14.0;
            let vw = if tip.value.is_empty() { 0.0 } else { p.fonts.measure(&tip.value, TIPS_VALUE, 400.0)[0].ceil() + 2.0 };
            p.middle(&tip.value, Rect::new(end - vw, y, vw, TIPS_ROW), TIPS_VALUE.align(Align::Right));
            let what = if vw > 0.0 { end - vw - 10.0 } else { end };
            p.middle(&tip.what, Rect::new(18.0, y, (what - 18.0).max(0.0), TIPS_ROW), TIPS_WHAT.align(Align::Right));
        }
    }

    fn event(&mut self, _: Event) -> Reply {
        Reply::default()
    }
}

/// A message that comes and goes by itself.
pub(crate) struct Message {
    pub toast: Toast,
    size: [f32; 2],
}

const MESSAGE_WIDE: f32 = 380.0;
const MESSAGE_TEXT: Style = style(16.0, 560, TEXT).wrap();

impl Message {
    pub fn new(toast: Toast) -> Self {
        Self { toast, size: [0.0; 2] }
    }
}

impl View for Message {
    fn place(&mut self, fonts: &Fonts, room: [f32; 2]) -> Rect {
        let h = 50.0 + fonts.measure(&self.toast.text, MESSAGE_TEXT, MESSAGE_WIDE - 48.0)[1] + 22.0;
        self.size = [MESSAGE_WIDE, h];
        Rect::new(40.0, (room[1] * 0.40 - h / 2.0).max(10.0), MESSAGE_WIDE, h)
    }

    fn draw(&mut self, p: &Painter) {
        let [w, h] = self.size;
        ground(p, Rect::new(0.0, 0.0, w, h), RADIUS);
        p.dot([29.0, 31.0], 3.6, Fill::Plain(ACCENT));
        p.text(&self.toast.title.to_uppercase(), Rect::new(41.0, 23.0, w - 65.0, 20.0), mono(11.0, DIM));
        p.text(&self.toast.text, Rect::new(24.0, 48.0, w - 48.0, h - 48.0), MESSAGE_TEXT);
    }

    fn event(&mut self, _: Event) -> Reply {
        Reply::default()
    }
}

/// The sign over somebody's head; its point is at the place.
pub(crate) struct Marker {
    pub at: [f32; 2],
}

impl View for Marker {
    fn place(&mut self, _: &Fonts, room: [f32; 2]) -> Rect {
        let (w, h) = (64.0, 78.0);
        let x = (self.at[0] * room[0] - w / 2.0).clamp(0.0, (room[0] - w).max(0.0));
        Rect::new(x, (self.at[1] * room[1] - h).clamp(0.0, (room[1] - h).max(0.0)), w, h)
    }

    fn draw(&mut self, p: &Painter) {
        let all = Rect::new(0.0, 0.0, 64.0, 78.0);
        p.glow([32.0, 32.0], [32.0, 32.0], rgb(YELLOW, 0.55), all, 0.0);
        p.dot([32.0, 32.0], 25.0, Fill::Plain(rgb(0x0C0B08, 0.86)));
        p.line(Rect::new(7.0, 7.0, 50.0, 50.0), 25.0, 2.2, Fill::Slant(&GOLD));
        p.sign(Rect::new(14.0, 14.0, 36.0, 36.0));
        for (wide, color) in [(6.0, rgb(0x0C0B08, 0.7)), (3.2, ACCENT)] {
            p.stroke([24.0, 64.0], [32.0, 73.0], wide, color);
            p.stroke([32.0, 73.0], [40.0, 64.0], wide, color);
        }
    }

    fn event(&mut self, _: Event) -> Reply {
        Reply::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Button, Row};
    use std::sync::Mutex;

    static SET: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

    // (Each test has a thread of its own, and with it a memory of its own.)
    thread_local!(static LAST_TAB: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) });

    fn source() -> MenuSource {
        MenuSource {
            groups: || {
                let item = |key: &str, label: &str, kind| Item { key: key.into(), label: label.into(), help: String::new(), note: None, kind };
                vec![
                    Group {
                        name: "Intimidade".into(),
                        items: vec![
                            item("a", "Cenas", Kind::Switch(false)),
                            item("b", "Intensidade", Kind::Slider { index: 5, steps: 10, value: "50%".into(), max: "100%".into() }),
                            item("c", "Vibração", Kind::Choice { values: vec!["Baixa".into(), "Média".into(), "Alta".into()], index: 0 }),
                        ],
                        locked: false,
                        addon: None,
                    },
                    Group { name: "Cinza".into(), items: vec![], locked: true, addon: Some("Falta algo.".into()) },
                    Group { name: "OBody".into(), items: vec![item("d", "Corpos", Kind::Switch(true))], locked: false, addon: None },
                ]
            },
            set: |key, value| SET.lock().unwrap().push((key.into(), value)),
            value: |_, index| Some(format!("{}%", index * 10)),
            language: || Language::Portuguese,
            set_language: |_| {},
            is_introduced: || true,
            introduced: |_| {},
            load_place: || None,
            save_place: |_| {},
            load_tab: || LAST_TAB.with_borrow(Clone::clone),
            save_tab: |name| LAST_TAB.set(Some(name.to_owned())),
            in_menus: || false,
        }
    }

    #[test]
    fn the_menu_by_keys() {
        SET.lock().unwrap().clear();
        let mut m = Menu::new(source());
        let mut press = |k| m.event(Event::Key(k));
        press(vk::DOWN); // Shows the focus on the first row.
        press(vk::ENTER);
        press(vk::DOWN);
        press(vk::RIGHT);
        press(vk::DOWN);
        press(vk::ENTER); // The list of values...
        press(vk::DOWN);
        press(vk::DOWN);
        press(vk::ENTER);
        assert!(!press(vk::PAGE_DOWN).close);
        // (Past the grey one.)
        assert_eq!(m.group, 2);
        // Opened again, it is where it was.
        assert_eq!(Menu::new(source()).group, 2);
        assert!(m.event(Event::Key(vk::ESC)).close);
        let set: Vec<_> = SET.lock().unwrap().drain(..).collect();
        assert_eq!(set, [("a".into(), 1), ("b".into(), 6), ("c".into(), 2)]);
    }

    #[test]
    fn the_first_pages_are_in_the_middle_and_the_welcome_where_the_menu_was() {
        let fonts = Fonts::new().unwrap();
        let moved = || MenuSource { load_place: || Some([10.0, 20.0, 700.0, 500.0]), ..source() };
        let first = Menu::new(moved()).begun(true).place(&fonts, [1920.0, 1080.0]);
        assert_eq!(first, Rect::new(470.0, 220.0, 980.0, 640.0));
        let later = Menu::new(moved()).begun(false).place(&fonts, [1920.0, 1080.0]);
        let size = crate::DEFAULT_MENU_SIZE as f32 / 100.0;
        assert_eq!(later, Rect::new(10.0 / size, 20.0 / size, 700.0, 500.0));
    }

    #[test]
    fn another_size_comes_softly_and_keeps_the_middle() {
        let fonts = Fonts::new().unwrap();
        let mut m = Menu::new(source());
        m.size = 1.0;
        m.place(&fonts, [1920.0, 1080.0]);
        m.resize(1000);
        let before = m.size();
        assert!(m.resize(1012) && m.size() < before && m.size() > 0.75);
        for i in 0..80 {
            m.resize(1024 + 12 * i);
        }
        assert!(!m.resize(3000));
        let (size, f) = (m.size(), m.frame);
        assert_eq!(size, crate::DEFAULT_MENU_SIZE as f32 / 100.0);
        assert!(((f.x + f.w / 2.0) * size - 960.0).abs() < 0.2 && ((f.y + f.h / 2.0) * size - 540.0).abs() < 0.2);
        assert_eq!((f.w, f.h), (980.0, 640.0));
    }

    #[test]
    fn the_knob_of_the_size_stays_under_the_mouse() {
        let fonts = Fonts::new().unwrap();
        let mut m = Menu::new(source());
        let room = [1920.0 / m.size, 1080.0 / m.size];
        m.place(&fonts, room);
        let (bar, s, f) = (Rect::new(600.0, 300.0, 200.0, 5.0), m.size, m.frame);
        m.grip = Some((Rect::new((f.x + 600.0) * s, (f.y + 300.0) * s, 200.0 * s, 5.0 * s), bar));
        let seen = m.grip.unwrap().0;
        for size in [0.5, 0.9, 1.2, 0.6, s] {
            m.scale_to(size);
            let part = (size - 0.5) / 0.7;
            assert!(((m.frame.x + 600.0 + 200.0 * part) * size - (seen.x + seen.w * part)).abs() < 0.1);
            assert!(((m.frame.y + 300.0) * size - seen.y).abs() < 0.1);
            // The value is read off the bar as it was.
            assert!(((m.held(bar).x + m.frame.x) * size - seen.x).abs() < 0.1);
        }
        // And back at the first size it is where it was.
        assert!((m.frame.x - f.x).abs() < 0.1 && (m.frame.y - f.y).abs() < 0.1);
    }

    #[test]
    fn a_dragged_bar_says_its_value_at_once() {
        let mut m = Menu::new(MenuSource { set: |_, _| {}, ..source() });
        let bar = Rect::new(0.0, 0.0, 100.0, 5.0);
        m.drag = Some(Drag::Slide(1, bar));
        for (x, wanted) in [(70.0, "70%"), (20.0, "20%")] {
            m.moved([x, 0.0]);
            assert!(matches!(&m.item(1).unwrap().kind, Kind::Slider { value, .. } if value == wanted));
        }
    }

    #[test]
    fn a_grey_tab_cannot_be_opened() {
        LAST_TAB.set(Some("Cinza".into()));
        let mut m = Menu::new(source());
        assert_eq!(m.group, 0);
        m.spots.push((Rect::new(0.0, 0.0, 50.0, 20.0), Spot::Group(1)));
        m.spots.push((Rect::new(0.0, 30.0, 50.0, 20.0), Spot::Group(2)));
        m.event(Event::Down([9.0, 9.0]));
        assert_eq!(m.group, 0);
        m.event(Event::Down([9.0, 39.0]));
        assert_eq!(m.group, 2);
        m.event(Event::Key(vk::PAGE_UP));
        assert_eq!(m.group, 0);
    }

    #[test]
    fn the_bar_of_the_mods_goes_from_end_to_end() {
        let mut m = Menu::new(source());
        m.side = Rect::new(16.0, 88.0, 200.0, 400.0);
        // (All of it fits: no bar.)
        assert!(handle(m.side, 400.0, 0.0).is_none());
        m.side_all = 1000.0;
        let bar = handle(m.side, m.side_all, 0.0).unwrap();
        assert_eq!((bar.y, bar.h), (88.0, 160.0));
        m.spots.push((Rect::new(bar.x - 5.0, 88.0, 15.0, 400.0), Spot::SideBar));
        // Held at a place of the handle, nothing jumps.
        m.event(Event::Down([bar.x + 1.0, 100.0]));
        assert_eq!(m.side_scroll, 0.0);
        m.event(Event::Moved([bar.x + 40.0, 220.0]));
        assert!((m.side_scroll - 300.0).abs() < 0.1, "{}", m.side_scroll);
        m.event(Event::Moved([bar.x, 5000.0]));
        assert_eq!(m.side_scroll, 600.0);
        m.event(Event::Up);
        // Beside the handle, it comes to the mouse.
        m.event(Event::Down([bar.x + 1.0, 90.0]));
        assert_eq!(m.side_scroll, 0.0);
    }

    #[test]
    fn the_search_ignores_accents_and_looks_into_every_mod() {
        let mut m = Menu::new(source());
        m.typing = true;
        for c in "vibracao".chars() {
            m.event(Event::Char(c));
        }
        assert_eq!(m.rows(), [(0, 2)]);
        m.event(Event::Key(vk::ESC));
        assert_eq!(m.rows().len(), 3);
        assert!(m.event(Event::Key(menu_key())).close);
    }

    #[test]
    fn a_dialog_answers_once() {
        static SAID: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let button = |t: &str| Button { title: t.into(), detail: String::new() };
        let dialog = Dialog {
            heading: "x".into(),
            text: "y".into(),
            buttons: vec![button("a"), button("b"), button("c")],
            answer: |i| SAID.lock().unwrap().push(i),
            hearts: false, free: false, wait_ms: 0,
        };
        let fonts = Fonts::new().unwrap();
        let mut ask = Ask::new(dialog);
        let frame = ask.place(&fonts, [1920.0, 1080.0]);
        assert!(frame.w < 500.0 && frame.h < 400.0, "{frame:?}");
        assert!(!ask.event(Event::Down([5.0, 5.0])).close);
        assert!(!ask.event(Event::Key(0x39)).close);
        let second = ask.buttons[1];
        assert!(ask.event(Event::Down([second.x + 9.0, second.y + 9.0])).close);
        ask.event(Event::Key(vk::ESC));
        assert_eq!(*SAID.lock().unwrap(), [1]);
    }

    #[test]
    fn a_dialog_nobody_answers_is_left_after_its_time() {
        static SAID: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let button = |t: &str| Button { title: t.into(), detail: String::new() };
        let dialog = |wait_ms| Dialog {
            heading: "x".into(),
            text: "y".into(),
            buttons: vec![button("a"), button("b"), button("c")],
            answer: |i| SAID.lock().unwrap().push(i),
            hearts: false, free: false, wait_ms,
        };
        let mut ask = Ask::new(dialog(30_000));
        let mut now = 5_000;
        ask.tick(now);
        // Another program was in front for an hour: that does not count.
        now += 3_600_000;
        ask.tick(now);
        for _ in 0..590 {
            now += 50;
            ask.tick(now);
        }
        assert!(ask.answered.is_none() && ask.left_ms < 1_000, "{}", ask.left_ms);
        for _ in 0..20 {
            now += 50;
            ask.tick(now);
        }
        assert_eq!((ask.answered, SAID.lock().unwrap().as_slice()), (Some(2), &[2][..]));
        let mut ask = Ask::new(dialog(0));
        (0..2_000).for_each(|i| assert!(!ask.tick(i * 50)));
        assert!(ask.answered.is_none());
    }

    #[test]
    fn a_proposal_is_small_near_the_middle_and_not_answered_by_jumping() {
        static SAID: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let button = |t: &str| Button { title: t.into(), detail: "Convidar para a sua casa".into() };
        let dialog = Dialog {
            heading: "Jack of Hearts".into(),
            text: "Ela se aproxima de você sorrindo. Como vai responder?".into(),
            buttons: vec![button("Ser discreto"), button("Ser ousado"), button("Ir embora")],
            answer: |i| SAID.lock().unwrap().push(i),
            hearts: true, free: false, wait_ms: 0,
        };
        let fonts = Fonts::new().unwrap();
        let mut ask = Ask::new(dialog);
        for room in [[1920.0, 1080.0], [1440.0, 1080.0]] {
            let f = ask.place(&fonts, room);
            assert!(f.w < 350.0 && f.h < 280.0, "{f:?}");
            assert!((f.x + f.w / 2.0 - room[0] / 2.0).abs() < 1.0 && f.x > ask.around());
            assert!((f.y + f.h / 2.0 - room[1] / 2.0).abs() < 150.0, "{f:?}");
        }
        assert!(ask.deaf_ms() >= 500);
        assert!(!ask.event(Event::Key(vk::SPACE)).close);
        assert!(ask.event(Event::Key(0x32)).close);
        assert_eq!(*SAID.lock().unwrap(), [1]);
    }

    #[test]
    fn the_list_picks_by_id_and_takes_a_name() {
        let row = |id, action| Row { id, label: id.to_string(), tag: String::new(), look: Tag::Plain, action };
        let list = List { rows: vec![row(1, true), row(7, false), row(8, false)], ..List::default() };
        let mut l = Rows::new(list, Language::Portuguese);
        l.place(&Fonts::new().unwrap(), [1920.0, 1080.0]);
        l.event(Event::Key(vk::DOWN));
        l.event(Event::Key(vk::ENTER));
        l.ask("Nome".into(), 5);
        for c in "Ví da!123".chars() {
            l.event(Event::Char(c));
        }
        l.event(Event::Key(vk::BACK));
        l.event(Event::Key(vk::ENTER));
        assert!(l.event(Event::Key(vk::ESC)).close);
        assert_eq!(l.events, [ListEvent::Pick(7), ListEvent::Text(Some("V da".into())), ListEvent::Closed]);
    }
}
