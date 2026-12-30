//! What the keyboard does.

use crate::place::Panel;
use crate::state::{Capture, State};
use crate::ui::{COMPARE_KEYS, cut, home, pick_file};
use rune::{Key, KeyEvent, Tx};

/// The letter of a key, also on a keyboard for another alphabet.
fn letter(e: &KeyEvent, tx: &Tx) -> Option<char> {
    let typed = match &e.key {
        Key::Text(t) => t.chars().next(),
        Key::Command(c) => Some(*c),
        _ => None,
    }?;
    let c = if typed.is_ascii() { typed } else { tx.key_base().filter(char::is_ascii).unwrap_or(typed) };
    Some(c.to_ascii_lowercase())
}

/// What lies on top of the picture, and closes first.
enum Top {
    Link,
    Choice,
    Branches,
    Repositories,
    Measure,
    Panel(Panel),
    Compare,
}

impl State {
    fn top(&self) -> Option<Top> {
        let (small, shown) = (self.small(), self.shown());
        [
            (self.hub.linking, Top::Link),
            (self.choosing.is_some(), Top::Choice),
            (self.hub.branching, Top::Branches),
            (small && shown.tree && self.hub.browsing && self.tree.is_some(), Top::Repositories),
            (small && shown.tree, Top::Panel(Panel::Tree)),
            (self.measuring, Top::Measure),
            (small && shown.view, Top::Panel(Panel::View)),
            (self.compare.is_some(), Top::Compare),
        ]
        .into_iter()
        .find_map(|(open, top)| open.then_some(top))
    }
    pub fn can_close(&self) -> bool {
        self.top().is_some()
    }
    /// What Escape and Android's Back do. Says whether there was anything to close.
    pub fn close_top(&mut self) -> bool {
        match self.top() {
            None => return false,
            Some(Top::Link) => self.hub.linking = false,
            Some(Top::Choice) => self.choosing = None,
            Some(Top::Branches) => self.hub.branching = false,
            Some(Top::Repositories) => self.hub.browsing = false,
            Some(Top::Measure) => self.measure(),
            Some(Top::Panel(p)) => self.toggle(p),
            Some(Top::Compare) => self.stop_compare(),
        }
        true
    }
}

pub fn press(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    let m = e.mods;
    let k = letter(e, tx);
    if m.ctrl || m.cmd {
        match k {
            Some('o') => pick_file(s, tx),
            Some('c') if m.shift => s.take_picture(Capture::Copy),
            Some('f') if s.tree.is_some() && !s.hub.linking && s.choosing.is_none() => {
                if !s.shown().tree {
                    s.toggle(Panel::Tree);
                }
                s.go_find(tx);
            }
            _ => return false,
        }
        return true;
    }
    const FULL_SCREEN: u8 = 11;
    match e.key {
        Key::Function(FULL_SCREEN) => {
            tx.toggle_full_screen();
            return true;
        }
        Key::Escape => return s.close_top(),
        _ if s.hub.linking || s.choosing.is_some() || m.alt => return false,
        Key::Home => home(s),
        Key::Left if s.model.is_some() => s.step(-1),
        Key::Right if s.model.is_some() => s.step(1),
        Key::Up if s.model.is_some() => s.step_version(-1, tx),
        Key::Down if s.model.is_some() => s.step_version(1, tx),
        _ => return k.is_some_and(|k| typed(s, k, m.shift, tx.key_repeat())),
    }
    true
}

fn typed(s: &mut State, k: char, shift: bool, again: bool) -> bool {
    if s.comparing() {
        if k == ' ' {
            if !again {
                s.hold(true);
            }
            return true;
        }
        if let Some(mode) = k.to_digit(10).and_then(|n| COMPARE_KEYS.get((n as usize).wrapping_sub(1))) {
            s.set_mode(mode.0);
            return true;
        }
    }
    match k {
        'f' => s.viewer.frame(false),
        'e' => s.set(|l| l.edges = !l.edges),
        'w' => s.set(|l| l.wire = !l.wire),
        'g' => s.set(|l| l.grid = !l.grid),
        'o' => s.set(|l| l.ortho = !l.ortho),
        'b' => s.set(|l| l.bounds = !l.bounds),
        'x' => cut(s),
        't' => s.toggle(Panel::Tree),
        'h' => s.toggle(Panel::History),
        'v' => s.toggle(Panel::View),
        's' => s.cycle_shade(if shift { -1 } else { 1 }),
        'm' if s.model.is_some() => s.measure(),
        'n' if s.model.is_some() => s.step_region(1),
        'p' if s.model.is_some() => s.step_region(-1),
        _ => return false,
    }
    true
}

pub fn release(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if matches!(&e.key, Key::Text(t) if t == " ") && s.viewer.hold_old {
        s.hold(false);
        return true;
    }
    false
}
