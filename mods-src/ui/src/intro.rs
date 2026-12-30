//! What comes before the menu: on the very first start the language and the key that opens it, and
//! once in every start of the game a welcome that fades into the menu. It is drawn in the menu's own window.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::paint::*;
use crate::sound::Sound;
use crate::views::{Event, Reply, big_button, card, drop_ground, hints, vk};
use crate::{Language, MENU_KEYS, MenuSource, menu_key, menu_key_name, set_menu_key};

/// The player was welcomed since the game started.
static WELCOMED: AtomicBool = AtomicBool::new(false);

pub(crate) fn welcomed() -> bool {
    WELCOMED.load(Ordering::Acquire)
}

// Where the questions were left, if the player put them away: whether at the key, and which one was
// chosen. (All of the windows live in one thread.)
thread_local!(static LEFT: Cell<Option<(bool, usize)>> = const { Cell::new(None) });

const LANGUAGES: [(Language, &str); 3] =
    [(Language::English, "English"), (Language::Portuguese, "Português (Brasil)"), (Language::Spanish, "Español")];

/// Of the welcome, in milliseconds: it appears, stays, goes, and the menu appears.
const COMES: u64 = 500;
const STAYS: u64 = 1500;
const GOES: u64 = 1900;
const ENDS: u64 = 2500;
/// The greeting of the first page goes through the languages: each one takes so long, and so long of
/// that to appear and to go.
const TURN: u64 = 2600;
const TURNS: u64 = 450;
/// So long a page takes to appear.
const PAGE: u64 = 350;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Language,
    Key,
    Welcome,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Pick(usize),
    /// Opens the list of the keys.
    List,
    Next,
}

pub(crate) struct Intro {
    step: Step,
    pub language: Language,
    key: usize,
    /// The list of the keys is open.
    listed: bool,
    /// A key was pressed that cannot be taken.
    refused: bool,
    /// The language the greetings began with, and when.
    greeting: (usize, u64),
    /// When this page was first seen.
    since: Option<u64>,
    now: u64,
    mouse: [f32; 2],
    spots: Vec<(Rect, Spot)>,
}

/// From 0 at `from` to 1 at `to`, slow at both ends.
fn part(now: u64, from: u64, to: u64) -> f32 {
    let t = (now.saturating_sub(from) as f32 / (to - from) as f32).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Intro {
    /// `first`: the player has not chosen anything yet.
    pub fn new(first: bool, language: Language) -> Self {
        let key = MENU_KEYS.iter().position(|k| k.1 == menu_key()).unwrap_or(0);
        let mut new = Self {
            step: Step::Language,
            language,
            key,
            listed: false,
            refused: false,
            greeting: (LANGUAGES.iter().position(|l| l.0 == language).unwrap_or(0), 0),
            since: None,
            now: 0,
            mouse: [-1.0; 2],
            spots: Vec::new(),
        };
        if !first {
            new.go(Step::Welcome);
        } else if let Some((at_key, key)) = LEFT.take() {
            new.key = key;
            if at_key {
                new.go(Step::Key);
            }
        }
        new
    }

    fn go(&mut self, step: Step) {
        (self.step, self.since, self.refused, self.listed) = (step, None, false, false);
        self.spots.clear();
        if step == Step::Welcome {
            WELCOMED.store(true, Ordering::Release);
        }
    }

    fn age(&self) -> u64 {
        self.since.map_or(0, |since| self.now.saturating_sub(since))
    }

    /// How much of the menu behind it is seen.
    pub fn menu_part(&self) -> f32 {
        if self.step == Step::Welcome { part(self.age(), GOES, ENDS) } else { 0.0 }
    }

    pub fn over(&self) -> bool {
        self.step == Step::Welcome && self.age() >= ENDS
    }

    /// Whether it has to be drawn again.
    pub fn tick(&mut self, now: u64) -> bool {
        self.now = now;
        if self.since.is_none() {
            self.since = Some(now);
            self.greeting = (self.picked_language(), now);
        }
        let turn = now.saturating_sub(self.greeting.1) % TURN;
        // (Once more after all of it is there. In between nothing moves.)
        match self.step {
            Step::Welcome => true,
            Step::Language => turn <= TURNS + 50 || turn >= TURN - TURNS,
            Step::Key => self.age() <= PAGE + 50,
        }
    }

    fn picked_language(&self) -> usize {
        LANGUAGES.iter().position(|l| l.0 == self.language).unwrap_or(0)
    }

    /// Which greeting is seen now, how much of it, and how far below its place it still is.
    fn greeted(&self) -> (Language, f32, f32) {
        let (first, since) = self.greeting;
        let age = self.now.saturating_sub(since);
        let turn = age % TURN;
        let comes = part(turn, 0, TURNS);
        let language = LANGUAGES[(first + (age / TURN) as usize) % LANGUAGES.len()].0;
        (language, comes * (1.0 - part(turn, TURN - TURNS, TURN)), 8.0 * (1.0 - comes))
    }

    fn pick(&mut self, i: usize, source: &MenuSource) {
        match self.step {
            Step::Language => {
                if self.language != LANGUAGES[i].0 {
                    self.language = LANGUAGES[i].0;
                    // (What was chosen is seen at once.)
                    self.greeting = (i, self.now);
                    (source.set_language)(self.language);
                }
            }
            Step::Key => (self.key, self.refused) = (i, false),
            Step::Welcome => {}
        }
    }

    fn picked(&self) -> usize {
        match self.step {
            Step::Language => self.picked_language(),
            _ => self.key,
        }
    }

    fn next(&mut self, source: &MenuSource) -> Reply {
        if self.step == Step::Language {
            self.go(Step::Key);
        } else {
            let (_, vk) = MENU_KEYS[self.key];
            set_menu_key(vk);
            (source.introduced)(self.key);
            self.go(Step::Welcome);
        }
        Reply::tick()
    }

    /// The menu's own key and Esc close the menu during the welcome; anything else goes straight to it.
    pub fn event(&mut self, event: Event, source: &MenuSource) -> Reply {
        if self.step == Step::Welcome {
            return match event {
                Event::Key(key) if key == vk::ESC || key == menu_key() => Reply::close(),
                Event::Key(_) | Event::Down(_) => {
                    self.since = Some(self.now.saturating_sub(self.age().max(GOES)));
                    Reply::draw()
                }
                _ => Reply::default(),
            };
        }
        // (Put away for now: the same key brings it back as it was.)
        if matches!(event, Event::Key(key) if key == menu_key()) {
            LEFT.set(Some((self.step == Step::Key, self.key)));
            return Reply::close();
        }
        let count = if self.step == Step::Language { LANGUAGES.len() } else { MENU_KEYS.len() };
        let by = |n: usize| (self.picked() + n) % count;
        match event {
            Event::Moved(to) => {
                let before = self.under();
                self.mouse = to;
                if self.under() == before { Reply::default() } else { Reply::draw() }
            }
            Event::Down(at) => {
                self.mouse = at;
                match self.under() {
                    Some(Spot::List) => {
                        self.listed = true;
                        Reply::tick()
                    }
                    Some(Spot::Pick(i)) => {
                        self.pick(i, source);
                        self.listed = false;
                        Reply { sound: Some(Sound::Tick), ..Reply::draw() }
                    }
                    Some(Spot::Next) => self.next(source),
                    // (Beside the list: it closes.)
                    None if std::mem::take(&mut self.listed) => Reply::draw(),
                    None => Reply::default(),
                }
            }
            Event::Key(vk::ENTER | vk::SPACE | vk::ESC) if self.listed => {
                self.listed = false;
                Reply::tick()
            }
            Event::Key(vk::UP | vk::LEFT) => {
                self.pick(by(count - 1), source);
                Reply::tick()
            }
            Event::Key(vk::DOWN | vk::RIGHT) => {
                self.pick(by(1), source);
                Reply::tick()
            }
            Event::Key(vk::ENTER | vk::SPACE) => self.next(source),
            Event::Key(vk::ESC) if self.step == Step::Key => {
                self.go(Step::Language);
                Reply::tick()
            }
            Event::Key(key) if self.step == Step::Key => match MENU_KEYS.iter().position(|k| k.1 == key) {
                Some(i) => {
                    self.pick(i, source);
                    self.listed = false;
                    Reply::tick()
                }
                // (Shift, Ctrl, Alt and Windows are pressed for something else.)
                None if matches!(key, vk::ESC | 0x10..=0x12 | 0x5B | 0x5C) => Reply::default(),
                None => {
                    (self.refused, self.listed) = (true, false);
                    Reply::draw()
                }
            },
            _ => Reply::default(),
        }
    }

    fn under(&self) -> Option<Spot> {
        self.spots.iter().find(|(r, _)| r.has(self.mouse)).map(|&(_, s)| s)
    }

    fn say(&self, english: &'static str, portuguese: &'static str, spanish: &'static str) -> &'static str {
        self.language.say(english, portuguese, spanish)
    }

    pub fn draw(&mut self, p: &Painter, w: f32, h: f32) {
        let whole = Rect::new(0.0, 0.0, w, h);
        let mut spots = Vec::new();
        let age = self.age();
        match self.step {
            Step::Welcome => {
                let seen = part(age, 0, COMES) * (1.0 - part(age, STAYS, GOES));
                p.faded(whole, seen, || self.draw_welcome(p, w, h));
            }
            // (Nothing of it is there before the first look: it must not flash.)
            Step::Language => p.faded(whole, part(age, 0, PAGE), || self.draw_languages(p, w, h, &mut spots)),
            Step::Key => p.faded(whole, part(age, 0, PAGE), || self.draw_keys(p, w, h, &mut spots)),
        }
        self.spots = spots;
    }

    fn cat(p: &Painter, middle: [f32; 2], side: f32, whole: Rect) {
        p.glow(middle, [side * 1.3, side * 1.3], rgb(YELLOW, 0.20), whole, 24.0);
        p.sign(Rect::new(middle[0] - side / 2.0, middle[1] - side / 2.0, side, side));
    }

    fn draw_welcome(&self, p: &Painter, w: f32, h: f32) {
        let y = h / 2.0;
        Self::cat(p, [w / 2.0, y - 74.0], 104.0, Rect::new(0.0, 0.0, w, h));
        let text = self.say("Welcome!", "Bem-vindo!", "¡Bienvenido!");
        p.text_with(text, Rect::new(0.0, y + 2.0, w, 64.0), style(44.0, 700, TEXT).align(Align::Center), Fill::Across(&GOLD));
        p.text("TOJI Mods", Rect::new(0.0, y + 66.0, w, 26.0), style(16.0, 500, DIM).align(Align::Center));
    }

    /// The cat, a title and a line below it.
    fn head(p: &Painter, w: f32, h: f32, top: f32, title: &str, text: &str) {
        Self::cat(p, [w / 2.0, top + 38.0], 72.0, Rect::new(0.0, 0.0, w, h));
        Self::title(p, w, top, title, text);
    }

    fn title(p: &Painter, w: f32, top: f32, title: &str, text: &str) {
        p.text(title, Rect::new(20.0, top + 86.0, w - 40.0, 40.0), style(26.0, 700, TEXT).align(Align::Center));
        p.text(text, Rect::new(40.0, top + 124.0, w - 80.0, 24.0), style(14.0, 450, DIM).align(Align::Center));
    }

    fn foot(&self, p: &Painter, w: f32, h: f32, y: f32, keys: &[(&str, &str)], spots: &mut Vec<(Rect, Spot)>) {
        let next = Rect::new(w / 2.0 - 120.0, y, 240.0, 48.0);
        big_button(p, next, self.say("Continue", "Continuar", "Continuar"), self.under() == Some(Spot::Next));
        spots.push((next, Spot::Next));
        hints(p, Rect::new(22.0, h - 31.0, w - 160.0, 20.0), keys);
        let step = if self.step == Step::Language { "1 / 2" } else { "2 / 2" };
        p.middle(step, Rect::new(w - 122.0, h - 31.0, 100.0, 20.0), mono(11.0, FAINT).plain().align(Align::Right));
    }

    fn draw_languages(&self, p: &Painter, w: f32, h: f32, spots: &mut Vec<(Rect, Spot)>) {
        let top = ((h - 440.0) / 2.0 - 12.0).max(8.0);
        Self::cat(p, [w / 2.0, top + 38.0], 72.0, Rect::new(0.0, 0.0, w, h));
        let (language, seen, below) = self.greeted();
        let title = language.say("Welcome to TOJI Mods", "Bem-vindo ao TOJI Mods", "Bienvenido a TOJI Mods");
        let text = language.say("Choose your language.", "Escolha o seu idioma.", "Elige tu idioma.");
        p.faded(Rect::new(0.0, top + 80.0, w, 84.0), seen, || Self::title(p, w, top + below, title, text));
        for (i, (language, name)) in LANGUAGES.into_iter().enumerate() {
            let r = Rect::new(w / 2.0 - 170.0, top + 168.0 + i as f32 * 58.0, 340.0, 50.0);
            card(p, r, 16.0, language == self.language);
            if self.under() == Some(Spot::Pick(i)) {
                p.fill(r, 16.0, Fill::Plain(rgb(0xFFFFFF, 0.035)));
            }
            p.middle(name, r, style(16.0, 600, if language == self.language { TEXT } else { DIM }).align(Align::Center));
            spots.push((r, Spot::Pick(i)));
        }
        let name = menu_key_name().to_uppercase();
        let name = name.as_str();
        let keys = self.language.say(
            [("↑ ↓", "choose"), ("ENTER", "continue"), (name, "hide / show")],
            [("↑ ↓", "escolher"), ("ENTER", "continuar"), (name, "esconder / mostrar")],
            [("↑ ↓", "elegir"), ("ENTER", "continuar"), (name, "ocultar / mostrar")],
        );
        self.foot(p, w, h, top + 362.0, &keys, spots);
    }

    fn draw_keys(&self, p: &Painter, w: f32, h: f32, spots: &mut Vec<(Rect, Spot)>) {
        let top = ((h - 440.0) / 2.0 - 12.0).max(8.0);
        let title = self.say("Which key opens the menu?", "Qual tecla abre o menu?", "¿Qué tecla abre el menú?");
        let text = self.say("Press the key you want, or choose it from the list.", "Aperte a tecla que você quer ou escolha na lista.", "Pulsa la tecla que quieras o elígela en la lista.");
        Self::head(p, w, h, top, title, text);

        let cap = Rect::new(w / 2.0 - 170.0, top + 184.0, 340.0, 54.0);
        let open = self.listed;
        card(p, cap, 16.0, true);
        if open || self.under() == Some(Spot::List) {
            p.fill(cap, 16.0, Fill::Plain(rgb(0xFFFFFF, 0.05)));
        }
        p.middle(&self.key_name(self.key), cap, style(18.0, 650, TEXT).align(Align::Center));
        p.arrow([cap.right() - 26.0, cap.y + cap.h / 2.0], 11.0, if open { 3 } else { 1 }, if open { ACCENT } else { DIM });

        let (note, color) = if self.refused {
            let text = self.say(
                "That key cannot be used here. Choose one from the list.",
                "Essa tecla não pode ser usada. Escolha uma da lista.",
                "Esa tecla no se puede usar. Elige una de la lista.",
            );
            (text, ACCENT)
        } else {
            let text = self.say("You can change it later in Mod Configs.", "Dá para mudar depois na aba Mod Configs.", "Puedes cambiarla después en Mod Configs.");
            (text, FAINT)
        };
        p.text(note, Rect::new(30.0, top + 254.0, w - 60.0, 24.0), style(13.0, 500, color).align(Align::Center));
        let name = menu_key_name().to_uppercase();
        let name = name.as_str();
        let keys = self.language.say(
            [("↑ ↓", "choose"), ("ENTER", "continue"), ("ESC", "back"), (name, "hide / show")],
            [("↑ ↓", "escolher"), ("ENTER", "continuar"), ("ESC", "voltar"), (name, "esconder / mostrar")],
            [("↑ ↓", "elegir"), ("ENTER", "continuar"), ("ESC", "volver"), (name, "ocultar / mostrar")],
        );
        self.foot(p, w, h, top + 362.0, &keys, spots);
        if self.listed {
            self.draw_list(p, h, cap, spots);
        } else {
            spots.push((cap, Spot::List));
        }
    }

    /// Over everything else, and the only thing the mouse finds meanwhile.
    fn draw_list(&self, p: &Painter, h: f32, cap: Rect, spots: &mut Vec<(Rect, Spot)>) {
        const LINE: f32 = 31.0;
        spots.clear();
        let high = MENU_KEYS.len() as f32 * LINE + 12.0;
        let r = Rect::new(cap.x, (cap.bottom() + 6.0).min(h - 12.0 - high), cap.w, high);
        drop_ground(p, r);
        for i in 0..MENU_KEYS.len() {
            let line = Rect::new(r.x + 6.0, r.y + 6.0 + i as f32 * LINE, r.w - 12.0, LINE);
            let lit = line.has(self.mouse);
            if lit {
                p.fill(line.inset(1.0), 10.0, Fill::Across(&[(0.0, rgb(AMBER, 0.55)), (1.0, rgb(YELLOW, 0.30))]));
            }
            if i == self.key {
                p.dot([line.x + 16.0, line.y + LINE / 2.0], 3.2, Fill::Plain(ACCENT));
            }
            let color = if lit || i == self.key { TEXT } else { DIM };
            p.middle(&self.key_name(i), line, style(14.0, 550, color).align(Align::Center));
            spots.push((line, Spot::Pick(i)));
        }
    }

    fn key_name(&self, i: usize) -> String {
        let name = MENU_KEYS[i].0;
        let more = match MENU_KEYS[i].1 {
            _ if i == 0 => self.say("(default)", "(padrão)", "(predeterminada)"),
            crate::SMALL_KEYBOARD => self.say("(recommended for 60%)", "(recomendado para 60%)", "(recomendado para 60%)"),
            _ => return name.to_owned(),
        };
        format!("{name} {more}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local!(static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

    fn source() -> MenuSource {
        MenuSource {
            groups: Vec::new,
            set: |_, _| {},
            value: |_, _| None,
            language: || Language::English,
            set_language: |l| SAID.with_borrow_mut(|s| s.push(format!("{l:?}"))),
            introduced: |key| SAID.with_borrow_mut(|s| s.push(MENU_KEYS[key].0.to_owned())),
            is_introduced: || false,
            load_place: || None,
            save_place: |_| {},
            load_tab: || None,
            save_tab: |_| {},
            in_menus: || false,
        }
    }

    #[test]
    fn the_first_start_asks_for_language_and_key() {
        let mut i = Intro::new(true, Language::English);
        let press = |i: &mut Intro, k| i.event(Event::Key(k), &source());
        press(&mut i, vk::ESC);
        assert_eq!(i.step, Step::Language);
        press(&mut i, vk::DOWN);
        assert_eq!(i.language, Language::Portuguese);
        press(&mut i, vk::ENTER);
        assert_eq!((i.step, i.key, i.key_name(0)), (Step::Key, 0, "F2 (padrão)".to_owned()));
        // One with Alt is chosen by pressing it, too.
        press(&mut i, crate::SMALL_KEYBOARD);
        assert_eq!(i.key_name(i.key), "Alt+1 (recomendado para 60%)");
        i.pick(0, &source());
        // A key that is taken changes nothing, and Shift is not even that.
        press(&mut i, 0x10);
        assert!(!i.refused);
        press(&mut i, 0x77);
        assert!(i.refused && i.key == 0);
        press(&mut i, vk::ESC);
        assert_eq!(i.step, Step::Language);
        press(&mut i, vk::ENTER);
        press(&mut i, vk::LEFT);
        press(&mut i, vk::RIGHT);
        press(&mut i, vk::ENTER);
        assert!(i.step == Step::Welcome && welcomed());
        assert_eq!(SAID.take(), ["Portuguese", "F2"]);
    }

    #[test]
    fn put_away_by_the_menus_key_it_goes_on_where_it_was() {
        let home = Event::Key(menu_key());
        let mut i = Intro::new(true, Language::English);
        assert!(i.event(home, &source()).close);
        let mut i = Intro::new(true, Language::English);
        assert_eq!(i.step, Step::Language);
        i.go(Step::Key);
        i.pick(3, &source());
        i.listed = true;
        assert!(i.event(Event::Key(menu_key()), &source()).close);
        let i = Intro::new(true, Language::Spanish);
        assert!(i.step == Step::Key && i.key == 3 && !i.listed && i.language == Language::Spanish);
        // Nothing was decided by that.
        assert_eq!(SAID.take(), Vec::<String>::new());
    }

    #[test]
    fn the_key_is_chosen_from_a_list() {
        let mut i = Intro::new(true, Language::English);
        i.go(Step::Key);
        let r = |y| Rect::new(0.0, y, 100.0, 20.0);
        i.spots = vec![(r(0.0), Spot::List)];
        i.event(Event::Down([5.0, 5.0]), &source());
        assert!(i.listed);
        i.spots = vec![(r(40.0), Spot::Pick(3))];
        i.event(Event::Down([5.0, 45.0]), &source());
        assert!(!i.listed && i.key == 3);
        // Beside it, or by Esc and Enter, only the list goes.
        for close in [Event::Down([500.0, 500.0]), Event::Key(vk::ESC), Event::Key(vk::ENTER)] {
            i.listed = true;
            i.event(close, &source());
            assert!(!i.listed && i.key == 3 && i.step == Step::Key);
        }
    }

    #[test]
    fn the_greeting_goes_through_the_languages() {
        let mut i = Intro::new(true, Language::Portuguese);
        i.tick(5000);
        let at = |i: &mut Intro, ms| {
            let again = i.tick(5000 + ms);
            let (language, seen, _) = i.greeted();
            (language, seen, again)
        };
        // In the player's own language first. While it stands nothing is drawn.
        assert_eq!(at(&mut i, 1200), (Language::Portuguese, 1.0, false));
        assert!(at(&mut i, TURN - 100).1 < 0.2);
        assert_eq!(at(&mut i, TURN + 1200), (Language::Spanish, 1.0, false));
        assert_eq!(at(&mut i, 2 * TURN + 1200).0, Language::English);
        // Another one chosen: that one, from its beginning.
        i.event(Event::Key(vk::DOWN), &source());
        assert_eq!((i.greeted().0, i.greeted().1), (Language::Spanish, 0.0));
        assert_eq!(at(&mut i, 2 * TURN + 2400), (Language::Spanish, 1.0, false));
    }

    #[test]
    fn the_welcome_fades_into_the_menu() {
        let mut i = Intro::new(false, Language::English);
        assert!(i.tick(9000) && !i.over() && i.menu_part() == 0.0);
        i.tick(9000 + STAYS);
        assert_eq!(i.menu_part(), 0.0);
        i.tick(9000 + (GOES + ENDS) / 2);
        assert!((i.menu_part() - 0.5).abs() < 0.01);
        i.tick(9000 + ENDS);
        assert!(i.over() && i.menu_part() == 1.0);
        // Who does not want to wait goes on to the menu, which still fades in.
        let mut i = Intro::new(false, Language::English);
        i.tick(9000);
        i.event(Event::Down([5.0, 5.0]), &source());
        assert!(i.age() == GOES && !i.over());
        assert!(i.event(Event::Key(vk::ESC), &source()).close);
    }
}