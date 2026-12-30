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

impl State {
    /// What Escape and Android's Back close next, if anything.
    pub fn close_top(&mut self) -> bool {
        let (small, shown) = (self.small(), self.shown());
        if self.hub.linking {
            self.hub.linking = false;
        } else if self.choosing.is_some() {
            self.choosing = None;
        } else if self.hub.branching {
            self.hub.branching = false;
        } else if small && shown.tree {
            if self.hub.browsing && self.tree.is_some() { self.hub.browsing = false } else { self.toggle(Panel::Tree) }
        } else if self.measuring {
            self.measure();
        } else if small && shown.view {
            self.toggle(Panel::View);
        } else if self.compare.is_some() {
            self.stop_compare();
        } else {
            return false;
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
