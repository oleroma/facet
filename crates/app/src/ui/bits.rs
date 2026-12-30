//! The small parts that the interface is made of.

use crate::icons;
use crate::state::State;
use crate::theme::*;
use rune::{Color, Cursor, El, Icon, Key, LoopSpec, Phase, Side, TextEdit, Tx, col, el, icon, row, text, text_input};
use std::f32::consts::FRAC_PI_2;

/// The colors, and whether fingers are used: then everything is bigger, and hints are written out.
#[derive(Clone, Copy)]
pub struct Kit {
    pub t: Theme,
    pub touch: bool,
}

pub const NOTHING: Color = Color::TRANSPARENT;
pub const ROUND: f32 = 7.;

/// One of the choices of a [`Kit::seg`].
pub type Choice<T> = (T, &'static str);

/// What a slider sets.
pub struct Slider<'a> {
    pub label: &'a str,
    pub value: f64,
    pub range: (f64, f64),
    /// Steps grow with the value.
    pub log: bool,
    pub step: f64,
    /// Where a double click goes.
    pub reset: Option<f64>,
    pub shown: String,
}

impl Slider<'_> {
    pub fn new(label: &str, value: f64, range: (f64, f64), shown: String) -> Slider<'_> {
        Slider { label, value, range, log: false, step: 0., reset: None, shown }
    }
    pub fn log(self) -> Self {
        Slider { log: true, ..self }
    }
    pub fn step(self, step: f64) -> Self {
        Slider { step, ..self }
    }
    pub fn reset(self, to: f64) -> Self {
        Slider { reset: Some(to), ..self }
    }
}

impl Kit {
    /// A size for a mouse, or the one for a finger.
    pub fn pick(&self, mouse: f32, finger: f32) -> f32 {
        if self.touch { finger } else { mouse }
    }

    pub fn plain(&self, s: impl Into<String>) -> El {
        text(s.into()).font(TEXT).color(self.t.ink)
    }
    pub fn soft(&self, s: impl Into<String>) -> El {
        text(s.into()).font(SMALL).color(self.t.soft)
    }
    /// Text that may take several lines.
    pub fn about(&self, s: impl Into<String>) -> El {
        text(s.into()).font(SMALL).color(self.t.faint).wrap().w_full().my(4.)
    }
    pub fn note(&self, s: impl Into<String>) -> El {
        text(s.into()).font(TEXT).color(self.t.soft).wrap().align(rune::Align::Center).w_full().px(10.).py(18.)
    }
    pub fn problem(&self, s: impl Into<String>) -> El {
        row()
            .w_full()
            .gap(8.)
            .padding(10.)
            .items_start()
            .role("alert")
            .child(icon(&icons::ALERT, 16.).color(self.t.del).mt(1.))
            .child(text(s.into()).font(TEXT).color(self.t.ink).wrap().grow(1.).min_w(0.))
    }

    /// A button with nothing but an icon.
    pub fn ico(&self, i: &'static Icon, name: &str, on: bool) -> El {
        let size = self.pick(30., 40.);
        let ink = if on { self.t.ink } else { self.t.soft };
        el().size(size, size)
            .center()
            .radius(ROUND)
            .fill(if on { self.t.raise } else { NOTHING })
            .hover_fill(self.t.hover)
            .hover_group()
            .label(name)
            .help(name)
            .child(icon(i, 16.).color(ink).group_color(self.t.ink))
    }

    /// A button with words, and an icon if it helps.
    pub fn ghosty(&self, i: Option<&'static Icon>, words: impl Into<String>, on: bool) -> El {
        let ink = if on { self.t.on_accent } else { self.t.ink };
        row()
            .h(self.pick(28., 36.))
            .px(10.)
            .gap(6.)
            .center()
            .radius(ROUND)
            .fill(if on { self.t.accent } else { NOTHING })
            .hover_fill(if on { self.t.accent } else { self.t.hover })
            .children(i.map(|i| icon(i, 15.).color(ink)))
            .child(text(words.into()).font(TEXT).color(ink))
    }
    pub fn line(&self, i: Option<&'static Icon>, words: impl Into<String>) -> El {
        self.ghosty(i, words, false).border(1., self.t.line)
    }
    pub fn wide(&self, words: impl Into<String>) -> El {
        self.line(None, words).w_full().h(self.pick(32., 42.)).mt(6.)
    }
    pub fn primary(&self, words: impl Into<String>) -> El {
        let t = &self.t;
        row().w_full().h(self.pick(38., 46.)).center().radius(9.).fill(t.accent).hover_brightness(0.92).child(text(words.into()).font(bold(14.)).color(t.on_accent))
    }

    /// The glass that floats on the picture.
    pub fn bar(&self, e: El) -> El {
        e.fill(self.t.glass).border(1., self.t.line).radius(11.)
    }
    pub fn rule(&self) -> El {
        el().h(1.).w_full().fill(self.t.line)
    }

    pub fn seg<T: Copy + PartialEq + 'static>(&self, items: &[Choice<T>], value: impl Fn(T) -> bool, on: impl Fn(&mut State, T) + Clone + 'static) -> El {
        let t = &self.t;
        let one = |(v, name): &Choice<T>| {
            let (v, on, picked) = (*v, on.clone(), value(*v));
            el().key(*name)
                .h(self.pick(25., 36.))
                .grow(1.)
                .min_w(0.)
                .px(4.)
                .center()
                .radius(6.)
                .role("radio")
                .checked(picked)
                .hover_group()
                .fill(if picked { t.panel } else { NOTHING })
                .shadow(1., 2., Color::BLACK.alpha(if picked { 0.25 } else { 0. }))
                .child(text(*name).font(SMALL).color(if picked { t.ink } else { t.soft }).group_color(t.ink))
                .on_press(move |s: &mut State| on(s, v))
        };
        row().w_full().padding(2.).radius(8.).fill(t.raise).children(items.iter().map(one))
    }
    pub fn field(&self, label: &str, inside: El) -> El {
        col().w_full().gap(5.).py(5.).child(self.soft(label)).child(inside)
    }

    pub fn slider(&self, p: Slider, on: impl Fn(&mut State, f64) + Clone + 'static) -> El {
        let t = &self.t;
        let (lo, hi) = p.range;
        let (log, step) = (p.log, p.step);
        let flat = move |v: f64| if log { v.max(lo).ln() } else { v };
        let share = ((flat(p.value) - flat(lo)) / (flat(hi) - flat(lo)).max(1e-12)).clamp(0., 1.) as f32;
        let at = move |f: f64| {
            let v = flat(lo) + (flat(hi) - flat(lo)) * f.clamp(0., 1.);
            match (log, step > 0.) {
                (true, _) => v.exp(),
                (false, true) => (lo + ((v - lo) / step).round() * step).clamp(lo, hi),
                (false, false) => v,
            }
        };
        let thumb = self.pick(12., 20.);
        let (drag, keys, back) = (on.clone(), on.clone(), on);
        let reset = p.reset;
        let track = el()
            .w_full()
            .h(self.pick(16., 28.))
            .items_center()
            .role("slider")
            .label(p.label)
            .a11y_value(p.shown.clone())
            .focusable(true)
            .touch_drag_axis(true)
            // The middle of the thumb follows the pointer, so half of it is left out on both sides.
            .on_drag(move |s: &mut State, d, _| {
                if d.phase != Phase::Up {
                    drag(s, at(((d.x - thumb / 2.) / (d.w - thumb).max(1.)) as f64));
                }
            })
            .on_key(move |s: &mut State, k, _| {
                const KEY_STEP: f64 = 0.02;
                let by = match k.key {
                    Key::Left | Key::Down => -KEY_STEP,
                    Key::Right | Key::Up => KEY_STEP,
                    _ => return false,
                };
                keys(s, at(share as f64 + by));
                true
            })
            .child(
                row()
                    .w_full()
                    .h(3.)
                    .radius(2.)
                    .child(el().h(3.).grow(share.max(1e-4)).radius(2.).fill(t.ink))
                    .child(el().size(thumb, thumb).my((3. - thumb) / 2.).mx(-1.).radius(thumb / 2.).fill(t.ink))
                    .child(el().h(3.).grow((1. - share).max(1e-4)).radius(2.).fill(t.hover)),
            );
        let track = match reset {
            Some(v) => track.on_double_press(move |s: &mut State| back(s, v)),
            None => track,
        };
        col()
            .w_full()
            .py(self.pick(5., 7.))
            .key(p.label.to_string())
            .child(row().w_full().justify_between().gap(8.).child(self.soft(p.label)).child(text(p.shown).font(SMALL).color(t.ink)))
            .child(track)
    }

    pub fn toggle(&self, label: &str, hint: &str, on: bool, set: impl Fn(&mut State, bool) + 'static) -> El {
        let t = &self.t;
        let (w, h) = if self.touch { (40., 24.) } else { (30., 18.) };
        let knob = h - 4.;
        let words = col().grow(1.).min_w(0.).child(text(label.to_string()).font(TEXT).color(t.soft).wrap());
        // Without a mouse there is no way to see a hint, so it is written out.
        let words = if self.touch && !hint.is_empty() { words.child(text(hint.to_string()).font(SMALL).color(t.faint).wrap()) } else { words };
        let e = row()
            .key(label.to_string())
            .w_full()
            .min_h(self.pick(29., 44.))
            .gap(12.)
            .items_center()
            .role("switch")
            .label(label)
            .checked(on)
            .child(words)
            .child(
                row()
                    .size(w, h)
                    .padding(2.)
                    .radius(h / 2.)
                    .fill(if on { t.accent } else { t.hover })
                    .when(on, El::justify_end)
                    .child(el().size(knob, knob).radius(knob / 2.).fill(if on { t.on_accent } else { t.soft })),
            )
            .on_press(move |s: &mut State| set(s, !on));
        if hint.is_empty() || self.touch { e } else { e.help(hint).help_side(Side::Left) }
    }

    /// A field to type in, with `key` to send the keyboard to it.
    pub fn typing(&self, key: &'static str, edit: &TextEdit, hint: &str, style: rune::TextStyle, of: fn(&mut State) -> &mut TextEdit) -> El {
        text_input(edit, style).key(key).label(hint).placeholder(hint, self.t.faint).color(self.t.ink).caret_color(self.t.ink).cursor(Cursor::Text).on_edit(of)
    }
    pub fn find(&self, key: &'static str, edit: &TextEdit, hint: &str, of: fn(&mut State) -> &mut TextEdit) -> (El, El) {
        let h = self.pick(30., 44.);
        let frame = row().h(h).px(9.).gap(7.).items_center().radius(ROUND).border(1., self.t.line).child(icon(&icons::SEARCH, 15.).color(self.t.soft));
        (frame, self.typing(key, edit, hint, TEXT, of).grow(1.).min_w(0.))
    }

    pub fn loading(&self) -> El {
        col().w_full().gap(8.).py(6.).role("status").label("Loading").children((0..4).map(|_| self.shine(el().w_full().h(44.).radius(9.))))
    }
    /// The look of something on its way.
    pub fn shine(&self, e: El) -> El {
        let t = &self.t;
        let glow = el().pin(Some(0.), Some(0.), None, Some(0.)).w_full().linear_gradient(FRAC_PI_2, [(0., t.raise), (0.5, t.hover), (1., t.raise)]);
        e.fill(t.raise).clip().child(glow.looping(LoopSpec::slide(1.6, [-400., 0.], [400., 0.])))
    }

    /// The bar of a dialog or a panel with its name.
    pub fn head(&self) -> El {
        row().w_full().min_h(self.pick(45., 48.)).px(10.).gap(2.).items_center()
    }
    pub fn tab(&self, name: &str, count: Option<String>, on: bool, off: bool) -> El {
        let t = &self.t;
        row()
            .key(name.to_string())
            .h(self.pick(28., 38.))
            .px(9.)
            .gap(6.)
            .items_center()
            .radius(ROUND)
            .role("tab")
            .checked(on)
            .fill(if on { t.raise } else { NOTHING })
            .hover_fill(if off { NOTHING } else { t.hover })
            .disabled(off)
            .opacity(if off { 0.4 } else { 1. })
            .child(text(name.to_string()).font(if on { medium(13.) } else { TEXT }).color(if on { t.ink } else { t.soft }))
            .children(count.map(|c| self.soft(c)))
    }
}

/// What elements lack.
pub trait More: Sized {
    /// Hides what is outside of its box.
    fn clip(self) -> Self;
    /// Changes it only in some cases.
    fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { self }
    }
}
impl More for El {
    fn clip(self) -> Self {
        self.clip_soft(0.)
    }
}

/// Opens a page in the browser, and says so when that does not work.
pub fn browse(s: &mut State, url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        s.complain(format!("The browser could not be opened: {e}"));
    }
}

pub fn conic(share: f32, size: f32, on: Color, off: Color) -> El {
    let share = share.clamp(0., 1.);
    el().size(size, size).radius(size / 2.).fill(off).conic_gradient([0.5, 0.5], 0., [(0., on), (share, on), (share, off), (1., off)])
}
