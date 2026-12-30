//! Orders the RB / Q presses made while the loadout wheel is held open.
//!
//! The wheel needs 0.2 to 0.6 s to open, and a moment more after each native tab change. A press in
//! that time used to act on the previous tab: it was lost, or the game went ITEMS -> WEAPONS. Each
//! press is now one step to the right, taken only when the wheel confirms the tab it is on.
//! Pure logic: `wheel.rs` reads the game and applies the returned `Out`.

/// Without a confirmed wheel for this long, LB is held for something else: stop holding presses.
const OPEN_WAIT_MS: u64 = 450;
/// The wheel is up but still reports the last tab: accept it after this long.
const STALE_WAIT_MS: u64 = 250;
/// `undress.rs` must see ITEMS too before EMOTES bypasses it.
const ITEMS_WAIT_MS: u64 = 90;
const PULSE_MS: u64 = 70;
const GAP_MS: u64 = 40;
const SETTLE_MAX_MS: u64 = 400;
const MAX_PENDING: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Weapons,
    Items,
    Emotes,
    Clothes,
}

/// What the wheel reports at this pad update.
#[derive(Clone, Copy)]
pub struct Seen {
    pub now: u64,
    pub tab: Tab,
    /// `_focusedIndex` is a real slot: the wheel is on screen.
    pub up: bool,
    /// The game's own `_tabIndex` is not WEAPONS.
    pub native_items: bool,
    /// When `tab` last became ITEMS.
    pub items_at: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    None,
    EnterEmotes,
    LeaveEmotes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Out {
    /// The RB state handed on to `undress.rs` and the game.
    pub pressed: bool,
    pub act: Act,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Pulse { until: u64, target: Option<Tab> },
    Settle { from: u64, target: Option<Tab> },
}

pub struct Queue {
    opened_at: u64,
    up_at: Option<u64>,
    ready: bool,
    pending: u8,
    phase: Phase,
}

impl Queue {
    pub const fn new() -> Self {
        Self { opened_at: 0, up_at: None, ready: false, pending: 0, phase: Phase::Idle }
    }

    /// LB went down, or up: nothing carries over from one opening to the next.
    pub fn reset(&mut self, now: u64) {
        *self = Self::new();
        self.opened_at = now;
    }

    /// One pad update. `edge`: RB went down at this update; `down`: its physical state.
    pub fn update(&mut self, edge: bool, down: bool, s: Seen) -> Out {
        let out = |pressed| Out { pressed, act: Act::None };
        if edge {
            self.pending = (self.pending + 1).min(MAX_PENDING);
        }
        match self.phase {
            Phase::Pulse { until, target } => {
                if s.now < until {
                    return out(true);
                }
                self.phase = Phase::Settle { from: s.now, target };
                return out(false);
            }
            Phase::Settle { from, target } => {
                let waited = s.now.saturating_sub(from);
                let arrived = match target {
                    None => true,
                    Some(t) => s.tab == t && s.native_items == (t != Tab::Weapons),
                };
                if waited < GAP_MS || (!arrived && waited < SETTLE_MAX_MS) {
                    return out(false);
                }
                self.phase = Phase::Idle;
            }
            Phase::Idle => {}
        }
        if !self.is_ready(s) {
            if self.up_at.is_none() && s.now.saturating_sub(self.opened_at) >= OPEN_WAIT_MS {
                // Not the wheel: the button is the game's again, with a short press not lost.
                if self.pending > 0 && !down {
                    self.pending = 0;
                    return self.pulse(s.now, None, Act::None);
                }
                self.pending = 0;
                return out(down);
            }
            return out(down && self.pending == 0);
        }
        if self.pending == 0 {
            return out(false);
        }
        if s.tab == Tab::Items && s.now.saturating_sub(s.items_at) < ITEMS_WAIT_MS {
            return out(false);
        }
        self.pending -= 1;
        match s.tab {
            Tab::Weapons => self.pulse(s.now, Some(Tab::Items), Act::None),
            Tab::Items => {
                self.phase = Phase::Settle { from: s.now, target: None };
                Out { pressed: false, act: Act::EnterEmotes }
            }
            // `undress.rs` takes this press: it opens CLOTHES and keeps the press from the game.
            Tab::Emotes => self.pulse(s.now, None, Act::LeaveEmotes),
            Tab::Clothes => self.pulse(s.now, Some(Tab::Weapons), Act::None),
        }
    }

    fn pulse(&mut self, now: u64, target: Option<Tab>, act: Act) -> Out {
        self.phase = Phase::Pulse { until: now + PULSE_MS, target };
        Out { pressed: true, act }
    }

    /// The wheel is on screen and its tab is this opening's, not the last one's.
    fn is_ready(&mut self, s: Seen) -> bool {
        if !self.ready && s.up {
            let up_at = *self.up_at.get_or_insert(s.now);
            self.ready = (!s.native_items && s.tab == Tab::Weapons)
                || s.now.saturating_sub(up_at) >= STALE_WAIT_MS;
        }
        self.ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wheel that opens after `open_ms` and changes its native tab `lag` ms after a press.
    struct Wheel {
        q: Queue,
        now: u64,
        open_ms: u64,
        lag: u64,
        tab: Tab,
        native_items: bool,
        items_at: u64,
        was: bool,
        change: Option<(u64, Tab)>,
        visited: Vec<Tab>,
    }

    impl Wheel {
        fn new(open_ms: u64, lag: u64, last: Tab) -> Self {
            let mut q = Queue::new();
            q.reset(1000);
            Self {
                q, now: 1000, open_ms, lag, tab: last, native_items: last != Tab::Weapons,
                items_at: 0, was: false, change: None, visited: Vec::new(),
            }
        }

        fn go(&mut self, t: Tab) {
            self.tab = t;
            self.native_items = t != Tab::Weapons;
            if t == Tab::Items {
                self.items_at = self.now;
            }
            self.visited.push(t);
        }

        /// Runs to `end` ms after opening, RB down in each `(from, to)` range.
        fn run(&mut self, end: u64, presses: &[(u64, u64)]) {
            let mut down_was = false;
            while self.now < 1000 + end {
                self.now += 16;
                let t = self.now - 1000;
                let up = t >= self.open_ms;
                if up && t - 16 < self.open_ms {
                    self.tab = Tab::Weapons;
                    self.native_items = false;
                }
                if self.change.is_some_and(|(at, _)| self.now >= at) {
                    let (_, to) = self.change.take().unwrap();
                    self.go(to);
                }
                let down = presses.iter().any(|&(a, b)| t >= a && t < b);
                let o = self.q.update(down && !down_was, down, Seen {
                    now: self.now, tab: self.tab, up, native_items: self.native_items, items_at: self.items_at,
                });
                down_was = down;
                match o.act {
                    Act::EnterEmotes => self.go(Tab::Emotes),
                    Act::LeaveEmotes => self.go(Tab::Clothes),
                    Act::None => {
                        if o.pressed && !self.was {
                            assert!(up, "a press reached the game before the wheel was up");
                            let to = if self.native_items { Tab::Weapons } else { Tab::Items };
                            self.change = Some((self.now + self.lag, to));
                        }
                    }
                }
                self.was = o.pressed;
            }
        }
    }

    #[test]
    fn early_press_moves_one_tab_right() {
        for last in [Tab::Weapons, Tab::Items] {
            let mut w = Wheel::new(300, 60, last);
            w.run(1500, &[(50, 130)]);
            assert_eq!(w.visited, [Tab::Items]);
        }
    }

    #[test]
    fn fast_presses_never_go_back() {
        for lag in [0, 60, 200] {
            let mut w = Wheel::new(250, lag, Tab::Items);
            w.run(3000, &[(60, 120), (180, 240), (300, 360)]);
            assert_eq!(w.visited, [Tab::Items, Tab::Emotes, Tab::Clothes], "lag {lag}");
        }
    }

    #[test]
    fn four_presses_go_around_once() {
        let mut w = Wheel::new(200, 60, Tab::Weapons);
        w.run(4000, &[(600, 680), (1200, 1280), (1800, 1880), (2400, 2480)]);
        assert_eq!(w.visited, [Tab::Items, Tab::Emotes, Tab::Clothes, Tab::Weapons]);
    }

    #[test]
    fn a_held_press_is_one_step() {
        let mut w = Wheel::new(200, 60, Tab::Weapons);
        w.run(3000, &[(400, 2500)]);
        assert_eq!(w.visited, [Tab::Items]);
    }

    #[test]
    fn without_a_wheel_the_button_is_given_back() {
        let mut q = Queue::new();
        q.reset(1000);
        let s = |now| Seen { now, tab: Tab::Items, up: false, native_items: true, items_at: 0 };
        assert!(!q.update(true, true, s(1100)).pressed);
        assert!(q.update(false, true, s(1460)).pressed);
        assert!(!q.update(false, false, s(1480)).pressed);
        assert!(q.update(true, true, s(1500)).pressed);
    }
}
