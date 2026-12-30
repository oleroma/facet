//! The bar on top of the picture while two versions are compared.

use super::bits::{Kit, More, NOTHING, ROUND, Slider};
use super::title::pair;
use crate::compare::blended;
use crate::icons;
use crate::state::State;
use crate::theme::*;
use crate::words::num;
use facet_view::Mode;
use rune::{El, Icon, Phase, col, el, icon, row, text};

/// A way to compare: its name, its icon and what it does.
pub const MODES: [(Mode, &str, &Icon, &str); 7] = [
    (Mode::Changes, "Changes", &icons::ZAP, "New version, with added material in green and removed material in red"),
    (Mode::Heat, "Heatmap", &icons::THERMOMETER, "Distance between the two surfaces as a colour scale"),
    (Mode::Overlay, "Overlay", &icons::LAYERS, "Both versions in the same space"),
    (Mode::Swipe, "Swipe", &icons::SPLIT, "Drag a line between old and new"),
    (Mode::Side, "Side by side", &icons::COLUMNS_2, "Two views that move together"),
    (Mode::Morph, "Morph", &icons::BLEND, "Watch the old shape turn into the new one"),
    (Mode::Blink, "Blink", &icons::EYE, "Switch back and forth, so differences jump out"),
];
/// The blink slider counts speed, so it runs against the time that each version shows.
const SLOWEST: f64 = 1400.;

pub fn bar(s: &State, k: &Kit) -> El {
    let small = s.small();
    let room = s.viewer.camera.size[0] as f32;
    let (left, right) = if small { (66., 8.) } else { (64., 12.) };
    let tight = room <= 860. || small;
    let widest = room - left - right;
    let mode = |i: usize, (m, name, i_, about): (Mode, &'static str, &'static Icon, &str)| {
        let on = s.look().mode == m;
        let ink = if on { k.t.on_accent } else { k.t.soft };
        let words = (!tight).then(|| text(name).font(if on { medium(13.) } else { TEXT }).color(ink).group_color(if on { ink } else { k.t.ink }));
        row()
            .key(name)
            .h(k.pick(30., 38.))
            .px(if small { 9. } else { 10. })
            .gap(6.)
            .items_center()
            .radius(ROUND)
            .role("radio")
            .checked(on)
            .label(name)
            .help(about)
            .help_keys([(i + 1).to_string()])
            .fill(if on { k.t.accent } else { NOTHING })
            .hover_fill(if on { k.t.accent } else { k.t.hover })
            .hover_group()
            .child(icon(i_, 15.).color(ink).group_color(if on { ink } else { k.t.ink }))
            .children(words)
            .on_press(move |s: &mut State| s.set_mode(m))
    };
    let modes = k
        .bar(row())
        .key("modes")
        .padding(4.)
        .gap(1.)
        .items_center()
        .max_w(widest)
        .when(small, |e| e.w_full().justify_between())
        .children(MODES.into_iter().enumerate().map(|(i, m)| mode(i, m)))
        .child(k.ico(&icons::CLOSE, "Stop comparing", false).help_keys(["Esc"]).ml(if small { 0. } else { 4. }).on_press(State::stop_compare));
    let tune = row().px(12.).py(5.).gap(if small { 14. } else { 16. }).items_center().children(tuning(s, k, tight));
    let tune = if small || room < 1000. { k.bar(el()).max_w(widest).child(tune.scroll_x().max_w(widest)) } else { k.bar(tune) };
    col().key("compare").pin(Some(left), Some(if small { 8. } else { 12. }), Some(right), None).gap(8.).items_center().child(modes).child(tune.key("tune"))
}

fn tuning(s: &State, k: &Kit, tight: bool) -> Vec<El> {
    let Some(f) = s.found() else { return vec![] };
    let (l, d) = (s.look(), &f.diff);
    let wide = if s.small() { 132. } else { 148. };
    let percent = |v: f32| format!("{:.0}%", v * 100.);
    let boxed = |e: El| el().w(wide).child(e);
    let mut out = vec![];
    if k.touch {
        // There is no space bar to hold on a phone.
        let on = s.viewer.hold_old;
        let hold = if on { k.ghosty(None, "Hold for old", true) } else { k.line(None, "Hold for old") };
        out.push(hold.key("hold").touch_drags_at_once().on_drag(|s: &mut State, d, _| s.hold(d.phase != Phase::Up)));
    }
    if !s.small() {
        out.extend(pair(s, k));
    }
    if matches!(l.mode, Mode::Morph | Mode::Overlay) {
        let name = if l.mode == Mode::Morph { "Old to new" } else { "Mix" };
        out.push(boxed(k.slider(Slider::new(name, l.blend as f64, (0., 1.), percent(l.blend)).step(0.005), |s, v| {
            s.playing = None;
            s.set(|l| l.blend = v as f32);
        })));
    }
    if l.mode == Mode::Morph {
        out.push(k.ghosty(None, if s.playing.is_some() { "Stop" } else { "Play" }, s.playing.is_some()).on_press(State::play));
    }
    if matches!(l.mode, Mode::Changes | Mode::Heat) {
        /// Closer to 1 than this, nothing is exaggerated.
        const OFF: f64 = 1.02;
        let v = l.exaggerate as f64;
        let shown = match v {
            ..OFF => "Off".into(),
            ..10. => format!("×{v:.1}"),
            _ => format!("×{v:.0}"),
        };
        out.push(boxed(k.slider(Slider::new("Exaggerate", v, (1., 100.), shown).log().reset(1.), |s, v| s.set(|l| l.exaggerate = if v < OFF { 1. } else { v as f32 }))));
    }
    if blended(l.mode) && l.mode != Mode::Morph {
        out.push(boxed(k.slider(Slider::new("Unchanged", l.fade as f64, (0., 1.), percent(l.fade)).step(0.01).reset(1.), |s, v| s.set(|l| l.fade = v as f32))));
    }
    if l.mode == Mode::Blink {
        let speed = SLOWEST - l.blink_ms as f64;
        let shown = format!("{:.2} s", l.blink_ms as f64 / 1000.);
        out.push(boxed(k.slider(Slider::new("Speed", speed, (200., 1250.), shown), |s, v| s.set(|l| l.blink_ms = (SLOWEST - v) as u32))));
    }
    let (lo, hi) = (d.diag * 1e-6, d.max_dev.max(d.diag * 1e-4));
    let tol = l.tol.max(lo);
    out.push(boxed(k.slider(Slider::new("Ignore below", tol, (lo, hi), num(tol)).log().reset(d.noise_floor()), State::set_tolerance)));
    if !tight && !k.touch {
        let key = row().px(5.).py(1.).radius(4.).fill(k.t.hover).child(text("Space").font(mono(11.)).color(k.t.soft));
        out.push(row().gap(5.).items_center().child(key).child(text("hold for old").font(SMALL).color(k.t.faint)));
    }
    out
}
