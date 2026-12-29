//! The windows of an add-on that draws with plain rectangles, lines of text and small pictures.
//! It says what it draws; here each of its panels becomes one of our windows, in our look and in the
//! player's colour. What a rectangle is for is told by its colour and its shape.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::paint::*;
use crate::views::{Event, Reply, View, card, ground};

/// Places and sizes are parts of the picture (0 to 1), a text's size is a part of its height.
/// Colours are red green blue alpha.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Box { at: [f32; 4], color: u32 },
    /// `align`: 0 begins at the place, 1 has its middle there, 2 ends there.
    Text { text: String, at: [f32; 2], size: f32, color: u32, align: i32 },
    Picture { file: Arc<str>, at: [f32; 4], strength: f32 },
}

const GROUND: u32 = 0x0D1117;
const STRIPS: [u32; 3] = [0x161B22, 0x11161D, 0x0F172A];
const BORDER: u32 = 0x30363D;
const QUIET: u32 = 0x1F2937;
const SEPARATOR: u32 = 0x374151;
/// The add-on's own signal colours. They become the player's.
const SIGNAL: [u32; 3] = [0xEC4899, 0xA855F7, 0x14B8A6];
/// A window lower than this has round ends.
const LOW: f32 = 60.0;
const MOST: usize = 8;

/// One window: a panel, or (`bare`) what lies beside all panels.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sheet {
    pub at: Rect,
    pub bare: bool,
    marks: Vec<Mark>,
    /// The colour it was drawn in.
    hue: u32,
}

/// On quarters of a point: what only trembles is not drawn again.
fn whole(v: f32) -> f32 {
    (v * 4.0).round() / 4.0
}

/// The same in the units of a screen 1080 high.
fn in_units(mark: &Mark, room: [f32; 2]) -> Mark {
    let rect = |at: &[f32; 4]| [whole(at[0] * room[0]), whole(at[1] * room[1]), whole(at[2] * room[0]), whole(at[3] * room[1])];
    match mark {
        Mark::Box { at, color } => Mark::Box { at: rect(at), color: *color },
        Mark::Picture { file, at, strength } => Mark::Picture { file: file.clone(), at: rect(at), strength: *strength },
        Mark::Text { text, at, size, color, align } => {
            Mark::Text { text: text.clone(), at: [whole(at[0] * room[0]), whole(at[1] * room[1])], size: whole(size * room[1]), color: *color, align: *align }
        }
    }
}

/// About where it lies.
fn reach(mark: &Mark) -> Rect {
    match mark {
        Mark::Box { at, .. } | Mark::Picture { at, .. } => Rect::new(at[0], at[1], at[2], at[3]),
        Mark::Text { text, at, size, align, .. } => {
            let w = text.chars().count() as f32 * size * 0.62 + 4.0;
            let x = match align {
                1 => at[0] - w / 2.0,
                2 => at[0] - w,
                _ => at[0],
            };
            Rect::new(x, at[1], w, size * 1.35)
        }
    }
}

fn moved(mark: Mark, by: [f32; 2]) -> Mark {
    let rect = |at: [f32; 4]| [at[0] - by[0], at[1] - by[1], at[2], at[3]];
    match mark {
        Mark::Box { at, color } => Mark::Box { at: rect(at), color },
        Mark::Picture { file, at, strength } => Mark::Picture { file, at: rect(at), strength },
        Mark::Text { text, at, size, color, align } => Mark::Text { text, at: [at[0] - by[0], at[1] - by[1]], size, color, align },
    }
}

/// Which windows it takes. The last one may be bare.
pub(crate) fn sheets(marks: &[Mark], room: [f32; 2], hue: u32) -> Vec<Sheet> {
    let mut all: Vec<Sheet> = Vec::new();
    let mut beside = Vec::new();
    for mark in marks.iter().map(|m| in_units(m, room)) {
        let r = reach(&mark);
        // (Of a text its middle height and the place it was given: how wide it becomes is only guessed.)
        let point = match &mark {
            Mark::Text { at, size, align, .. } => [at[0] - if *align == 2 { 1.0 } else { 0.0 }, at[1] + size * 0.6],
            _ => [r.x + r.w.min(2.0) / 2.0, r.y + r.h.min(2.0) / 2.0],
        };
        let home = all.iter().rposition(|s| s.at.inset(-1.0).has(point));
        if let Mark::Box { color, .. } = mark
            && color >> 8 == GROUND
            && r.w >= 40.0
            && r.h >= 14.0
            && home.is_none_or(|i| r.right() > all[i].at.right() + 2.0 || r.bottom() > all[i].at.bottom() + 2.0)
            && all.len() < MOST
        {
            all.push(Sheet { at: r, bare: false, marks: Vec::new(), hue });
            continue;
        }
        match home {
            Some(i) => {
                let by = [all[i].at.x, all[i].at.y];
                all[i].marks.push(moved(mark, by));
            }
            None => beside.push(mark),
        }
    }
    if let Some(first) = beside.first() {
        let seen = Rect::new(0.0, 0.0, room[0], room[1]);
        let mut at = reach(first);
        for r in beside.iter().map(reach) {
            let (x, y) = (at.x.min(r.x), at.y.min(r.y));
            at = Rect::new(x, y, at.right().max(r.right()) - x, at.bottom().max(r.bottom()) - y);
        }
        let (x, y) = (at.x.max(seen.x), at.y.max(seen.y));
        at = Rect::new(x, y, at.right().min(seen.right()) - x, at.bottom().min(seen.bottom()) - y);
        if at.w > 0.0 && at.h > 0.0 {
            let marks = beside.into_iter().map(|m| moved(m, [at.x, at.y])).collect();
            all.push(Sheet { at, bare: true, marks, hue });
        }
    }
    all
}

/// What a rectangle in a window is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Our window has that already, or does without.
    Nothing,
    /// The row or tab that is chosen.
    Lit,
    /// The empty part of a bar.
    Track,
    /// A quiet field.
    Field,
    Line,
    /// A small sign with a tinted ground.
    Tint,
    /// The full part of a bar.
    Bar,
}

fn look_of(r: Rect, color: u32, sheet: Rect, last_lit: Option<Rect>) -> Look {
    let (kind, alpha) = (color >> 8, color & 0xFF);
    let thin = r.w.min(r.h);
    let across = r.w >= sheet.w - 4.0;
    if kind == GROUND || STRIPS.contains(&kind) {
        return if across { Look::Nothing } else { Look::Field };
    }
    if kind == SEPARATOR {
        return Look::Line;
    }
    if kind == QUIET {
        return if thin <= 14.0 { Look::Track } else { Look::Field };
    }
    // (Its frames and the coloured lines along them: our windows have an edge of their own.)
    if kind == BORDER && thin < 5.0 {
        return Look::Nothing;
    }
    let along_the_edge = (across && r.h < 5.0) || (r.h >= sheet.h * 0.8 && r.w < 9.0);
    // (A line at the side of what is chosen, or under it.)
    let of_the_chosen = thin < 9.0 && last_lit.is_some_and(|lit| lit.inset(-2.0).has([r.x + 0.5, r.y + 0.5]) && (r.w >= lit.w * 0.9 || r.h >= lit.h * 0.8));
    if along_the_edge || of_the_chosen {
        return Look::Nothing;
    }
    if alpha <= 0x70 && r.h >= 14.0 {
        let row = r.w > sheet.w * 0.6;
        return if row || (alpha >= 0x50 && r.h >= 20.0) { Look::Lit } else { Look::Tint };
    }
    Look::Bar
}

fn plain(color: u32) -> Color {
    let part = |shift: u32| ((color >> shift) & 0xFF) as f32 / 255.0;
    [part(24), part(16), part(8), part(0)]
}

fn is_signal(color: u32) -> bool {
    SIGNAL.contains(&(color >> 8))
}

/// None: really this colour, whatever the player chose.
fn ink(color: u32) -> Option<Color> {
    match color >> 8 {
        0xF3F4F6 => Some(TEXT),
        0x9CA3AF => Some(DIM),
        0x6B7280 => Some(FAINT),
        _ if is_signal(color) => Some(ACCENT),
        _ => None,
    }
}

impl Sheet {
    fn boxed(&self, p: &Painter, r: Rect, color: u32, last_lit: &mut Option<Rect>) {
        let exact = plain(color);
        let fill = |r: Rect, radius: f32, c: Color| p.fill(r, radius, Fill::Exact(&[(0.0, c), (1.0, c)]));
        match look_of(r, color, self.at, *last_lit) {
            Look::Nothing => {}
            Look::Lit => {
                *last_lit = Some(r);
                card(p, r, 10.0_f32.min(r.h / 2.0), true);
            }
            Look::Track => p.fill(r, r.w.min(r.h) / 2.0, Fill::Plain(rgb(0xFFFFFF, 0.10))),
            Look::Field => card(p, r, 9.0_f32.min(r.h / 2.0), false),
            Look::Line => {
                let y = r.y + r.h / 2.0;
                p.stroke([r.x.max(14.0), y], [r.right().min(self.at.w - 14.0), y], 1.0, rgb(0xFFFFFF, 0.10));
            }
            Look::Tint if is_signal(color) => p.fill(r, r.h / 2.0, Fill::Plain(rgb(LEMON, 0.16))),
            Look::Tint => fill(r, r.h / 2.0, exact),
            Look::Bar if is_signal(color) && exact[3] > 0.9 => p.fill(r, r.w.min(r.h) / 2.0, Fill::Across(&GOLD)),
            Look::Bar if is_signal(color) => p.fill(r, r.w.min(r.h) / 2.0, Fill::Plain([ACCENT[0], ACCENT[1], ACCENT[2], exact[3]])),
            Look::Bar => fill(r, (r.w.min(r.h) / 2.0).min(6.0), exact),
        }
    }

    fn written(&self, p: &Painter, text: &str, at: [f32; 2], size: f32, color: u32, align: i32) {
        let edge = if self.bare { 0.0 } else { 7.0 };
        let (from, wide, align) = match align {
            1 => {
                let half = if self.bare { self.at.w } else { (at[0].min(self.at.w - at[0]) - edge).max(8.0) };
                (at[0] - half, half * 2.0, Align::Center)
            }
            2 => (edge, at[0] - edge, Align::Right),
            _ => (at[0], self.at.w - at[0] - edge, Align::Left),
        };
        let themed = ink(color);
        let main = matches!(color >> 8, 0xF3F4F6) || themed.is_none() || is_signal(color);
        let s = style((size * 0.96).max(6.0), if main { 600 } else { 500 }, themed.unwrap_or(TEXT)).align(align);
        let r = Rect::new(from, at[1], wide.max(8.0), size * 1.6);
        match themed {
            Some(_) => p.text(text, r, s),
            None => {
                let c = plain(color);
                p.text_with(text, r, s, Fill::Exact(&[(0.0, c), (1.0, c)]))
            }
        };
    }
}

impl View for Sheet {
    fn place(&mut self, _: &Fonts, _: [f32; 2]) -> Rect {
        self.at
    }

    fn draw(&mut self, p: &Painter) {
        let all = Rect::new(0.0, 0.0, self.at.w, self.at.h);
        if !self.bare {
            ground(p, all, self.radius());
        }
        let mut last_lit = None;
        for mark in &self.marks {
            match mark {
                Mark::Box { at, color } => self.boxed(p, Rect::new(at[0], at[1], at[2], at[3]), *color, &mut last_lit),
                Mark::Text { text, at, size, color, align } => self.written(p, text, *at, *size, *color, *align),
                Mark::Picture { file, at, strength } => {
                    if let Some(picture) = picture(p, file) {
                        p.picture(&picture, Rect::new(at[0], at[1], at[2], at[3]), *strength);
                    }
                }
            }
        }
    }

    fn event(&mut self, _: Event) -> Reply {
        Reply::default()
    }

    fn radius(&self) -> f32 {
        if self.at.h < LOW { self.at.h / 2.0 } else { 20.0 }
    }
}

impl Sheet {
    /// Whether it looks the same, wherever it is.
    pub fn same_picture(&self, other: &Self) -> bool {
        self.marks == other.marks && self.hue == other.hue && self.bare == other.bare && (self.at.w, self.at.h) == (other.at.w, other.at.h)
    }
}

// ------------------------------------------------------------------ its pictures

const PICTURES: usize = 128;

thread_local!(static SEEN: RefCell<HashMap<Arc<str>, Option<ID2D1Bitmap>>> = RefCell::default());

/// They belong to the device they were made on.
pub(crate) fn forget_pictures() {
    SEEN.with_borrow_mut(HashMap::clear);
}

/// Read once. None: it cannot be read.
fn picture(p: &Painter, file: &Arc<str>) -> Option<ID2D1Bitmap> {
    if let Some(known) = SEEN.with_borrow(|all| all.get(file).cloned()) {
        return known;
    }
    let read = p.read_picture(file);
    SEEN.with_borrow_mut(|all| {
        if all.len() >= PICTURES {
            all.clear();
        }
        all.insert(file.clone(), read.clone());
    });
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: [f32; 2] = [1920.0, 1080.0];

    fn boxed(at: [f32; 4], color: u32) -> Mark {
        Mark::Box { at, color }
    }
    fn text(at: [f32; 2], align: i32) -> Mark {
        Mark::Text { text: "abc".into(), at, size: 0.014, color: 0xF3F4F6FF, align }
    }

    #[test]
    fn every_panel_is_a_window_and_the_rest_has_one() {
        let marks = [
            boxed([0.1, 0.1, 0.3, 0.5], 0x0D1117D8),
            boxed([0.1, 0.1, 0.3, 0.002], 0x30363DD8),
            text([0.11, 0.12], 0),
            // A field in it is no window of its own.
            boxed([0.12, 0.2, 0.2, 0.03], 0x0D1117F0),
            boxed([0.3, 0.93, 0.4, 0.026], 0x0D1117CC),
            text([0.5, 0.935], 1),
            text([0.39, 0.3], 2),
            text([0.8, 0.5], 1),
        ];
        let all = sheets(&marks, ROOM, 0);
        assert_eq!(all.iter().map(|s| (s.bare, s.marks.len())).collect::<Vec<_>>(), [(false, 4), (false, 1), (true, 1)]);
        assert_eq!(all[0].at, Rect::new(192.0, 108.0, 576.0, 540.0));
        assert_eq!(all[0].marks[1], Mark::Text { text: "abc".into(), at: [19.25, 21.5], size: 15.0, color: 0xF3F4F6FF, align: 0 });
        assert!(all[2].at.has([0.8 * 1920.0, 545.0]) && all[2].at.w < 100.0);
        assert!(sheets(&[], ROOM, 0).is_empty());
    }

    #[test]
    fn a_window_that_only_moves_is_not_drawn_again() {
        let at = |x: f32| sheets(&[boxed([x, 0.1, 0.1, 0.03], 0x0D1117DC), text([x + 0.05, 0.105], 1)], ROOM, 0).remove(0);
        // (By whole points.)
        let (a, b) = (at(0.1), at(0.1 + 10.0 / 1920.0));
        assert!(a.same_picture(&b) && a != b);
        assert!(!a.same_picture(&Sheet { hue: 9, ..a.clone() }));
    }

    #[test]
    fn a_rectangle_is_known_by_colour_and_shape() {
        let sheet = Rect::new(0.0, 0.0, 600.0, 500.0);
        let look = |x, y, w, h, color| look_of(Rect::new(x, y, w, h), color, sheet, Some(Rect::new(10.0, 100.0, 580.0, 34.0)));
        assert_eq!(look(0.0, 0.0, 600.0, 60.0, 0x161B22EE), Look::Nothing);
        assert_eq!(look(0.0, 0.0, 600.0, 3.6, 0xEC4899FF), Look::Nothing);
        assert_eq!(look(0.0, 0.0, 2.0, 500.0, 0x30363DD8), Look::Nothing);
        assert_eq!(look(10.0, 100.0, 580.0, 34.0, 0xEC489938), Look::Lit);
        assert_eq!(look(10.0, 100.0, 6.0, 34.0, 0xEC4899FF), Look::Nothing);
        assert_eq!(look(10.0, 200.0, 90.0, 24.0, 0xEC489955), Look::Lit);
        assert_eq!(look(10.0, 200.0, 90.0, 24.0, 0x1F293788), Look::Field);
        assert_eq!(look(20.0, 30.0, 60.0, 18.0, 0x22C55E38), Look::Tint);
        assert_eq!(look(20.0, 300.0, 300.0, 8.0, 0x1F2937E0), Look::Track);
        assert_eq!(look(20.0, 300.0, 150.0, 8.0, 0x3B82F6FF), Look::Bar);
        assert_eq!(look(0.0, 58.0, 600.0, 1.5, 0x374151AA), Look::Line);
    }
}
