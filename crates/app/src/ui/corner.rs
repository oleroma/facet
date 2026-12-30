//! Bottom left: what the open model is, or what changed.

use super::bits::{Kit, conic};
use super::stage::change_name;
use crate::icons;
use crate::state::{Found, State};
use crate::theme::*;
use crate::words::{int, num, num_like, plural};
use facet_engine::diff::MOST_REGIONS;
use facet_view::Mode;
use facet_view::look::Section;
use rune::{Color, El, col, el, row, text};
use std::f32::consts::FRAC_PI_2;

/// Turned less than this, in radians, a model counts as only moved.
const TURNED: f64 = 0.002;

pub fn corner(s: &State, k: &Kit) -> El {
    let small = s.small();
    let brief = small && s.brief;
    let e = match s.found() {
        Some(f) => summary(s, f, k, brief),
        None => stats(s, k, brief),
    };
    let cutting = s.look().section != Section::Off;
    let tight = s.viewer.camera.size[0] <= 1080.;
    let bottom = match (small, s.comparing(), cutting) {
        (true, true, false) => 8.,
        (true, true, true) => 66.,
        (true, false, false) => 78.,
        (true, false, true) => 140.,
        (false, _, true) if tight => 146.,
        (false, _, false) if tight => 92.,
        (false, ..) => 14.,
    };
    let e = k.bar(e).key("corner").pin(Some(if small { 66. } else { 12. }), None, None, Some(bottom));
    if small { e.on_press(|s: &mut State| s.brief = !s.brief) } else { e }
}

fn stats(s: &State, k: &Kit, brief: bool) -> El {
    let t = &k.t;
    let Some(m) = &s.model else { return el() };
    let st = &m.stats;
    let line = |name: &str, value: String, color: Color| {
        let e = row().gap(10.);
        let e = if brief { e } else { e.child(text(name.to_string()).font(TEXT).color(t.soft).w(74.)) };
        e.child(text(value).font(TEXT).color(color))
    };
    let size = line("Size", st.size.map(num).join(" × "), t.ink);
    if brief {
        return row().px(10.).py(6.).child(size);
    }
    let last = if st.watertight { line("Volume", num(st.volume), t.ink) } else { line("Open edges", int(st.open_edges), t.changed) };
    let (n, of) = s.samples;
    let drawn = format!("{}× multisampling, refined to {of} samples when still. Loaded in {} ms.", s.look().msaa, s.load_time.as_millis());
    let lines = col().gap(2.).child(size).child(line("Triangles", int(st.triangles), t.ink)).child(line("Vertices", int(st.vertices), t.ink)).child(last);
    let share = if of == 0 { 1. } else { n as f32 / of as f32 };
    row().px(12.).py(9.).gap(12.).items_end().child(lines).child(conic(share, 10., t.soft, t.line).help(drawn))
}

fn summary(s: &State, f: &Found, k: &Kit, brief: bool) -> El {
    let (t, l, d) = (&k.t, s.look(), &f.diff);
    let Some(m) = &s.model else { return el() };
    let aligned = s.compare.as_ref().is_some_and(|c| c.aligned);
    let shape = d.max_dev > l.tol;
    let turned = d.rigid.as_ref().is_some_and(|r| r.angle > TURNED);
    let head = match () {
        _ if d.identical && !f.materials.is_empty() => "Same geometry, different materials".into(),
        _ if d.identical => "No difference".into(),
        _ if d.unrelated && !aligned && d.rigid.is_none() => "These versions share almost no geometry".into(),
        _ if turned => "The whole model was turned and moved".into(),
        _ if d.rigid.is_some() => "The whole model was moved".into(),
        _ if !shape => "Same shape, different triangles".into(),
        _ if f.regions.len() >= MOST_REGIONS => format!("Over {MOST_REGIONS} places changed"),
        _ => format!("{} changed", plural(f.regions.len(), "place")),
    };
    let head = text(head).font(bold(15.)).color(t.ink).wrap();
    let big = if brief { 14. } else { 22. };
    let most = shape.then(|| row().gap(5.).items_end().child(k.soft("up to")).child(text(num(d.max_dev)).font(bold(big).lh(big * 1.2)).color(t.ink)).child(k.soft("model units")));
    let walk = (!f.regions.is_empty()).then(|| walk(s, k, brief));
    if brief {
        return row().px(11.).py(9.).gap(6.).items_center().child(col().gap(2.).max_w(190.).child(head).children(most)).children(walk);
    }
    let soft = |words: String| text(words).font(TEXT).color(t.soft).wrap();
    let mut e = col().w(if s.small() { 230. } else { 262. }).px(14.).py(13.).gap(7.).child(head).children(most);
    if let Some(r) = &d.rigid {
        // Zero is zero, not the dust that is left of it.
        let by = r.shift.map(|v| num_like(if v.abs() < d.diag * 1e-6 { 0. } else { v }, d.diag / 10.)).join(", ");
        let angle = if turned { format!(", {}°", num_like(r.angle.to_degrees(), 1.)) } else { String::new() };
        e = e.child(soft(format!("By {by}{angle}")));
    }
    if let Some(c) = &s.compare
        && (aligned || d.rigid.is_some() || d.unrelated)
    {
        let (old, new) = (c.old.clone(), c.new.clone());
        let words = if aligned { "Lined up. Undo" } else { "Line them up" };
        let button = if aligned { k.ghosty(Some(&icons::CROSSHAIR), words, true) } else { k.line(Some(&icons::CROSSHAIR), words) };
        e = e.child(button.on_press(move |s: &mut State| s.compare(old.clone(), new.clone(), !aligned, false)));
    }
    if !d.identical {
        let (c, same) = (&d.shown, d.shown.same);
        let percent = if (0.9995..1.).contains(&same) { ">99.9%".into() } else { format!("{:.1}%", same * 100.) };
        let cell = |n: String, words: &str, color| row().w_frac(0.5).gap(4.).child(text(n).font(bold(13.)).color(color)).child(text(words.to_string()).font(TEXT).color(t.soft));
        e = e.child(
            col()
                .gap(2.)
                .child(row().child(cell(int(c.added), "new faces", t.add)).child(cell(int(c.removed), "removed", t.del)))
                .child(row().child(cell(int(c.moved), "moved", t.changed)).child(cell(percent, "unchanged", t.ink))),
        );
    }
    if d.noise > 0. && l.tol >= d.noise * 0.999 {
        const WHY: &str = "The model was exported with other triangles. Curved surfaces differ by about this much without any change to the design.";
        e = e.child(soft(format!("Ignoring up to {}, from new triangles", num(d.noise))).help(WHY));
    }
    let grown = m.stats.volume - f.old.stats.volume;
    if m.stats.watertight && f.old.stats.watertight && grown.abs() > m.stats.volume * 1e-7 {
        e = e.child(soft(format!("Volume {}{}", if grown > 0. { '+' } else { '−' }, num(grown.abs()))));
    }
    const MOST_MATERIALS: usize = 4;
    for m in f.materials.iter().take(MOST_MATERIALS) {
        e = e.child(row().gap(4.).child(text(m.name.clone()).font(medium(12.)).color(t.ink).truncate().shrink()).child(k.soft(m.what.clone())));
    }
    if f.materials.len() > MOST_MATERIALS {
        e = e.child(k.soft(format!("and {} more materials", f.materials.len() - MOST_MATERIALS)));
    }
    if l.mode == Mode::Heat && shape {
        e = e.child(heat_scale(s, k));
    }
    e.children(walk)
}

/// Steps through the places that changed.
fn walk(s: &State, k: &Kit, brief: bool) -> El {
    let e = row()
        .gap(2.)
        .mx(-6.)
        .items_center()
        .child(k.ico(&icons::CHEVRON_UP, "Previous change", false).help_keys(["P"]).on_press(|s: &mut State| s.step_region(-1)))
        .child(k.ico(&icons::CHEVRON_DOWN, "Next change", false).help_keys(["N"]).on_press(|s: &mut State| s.step_region(1)));
    let words = s.picked().map_or("Step through the changes".into(), |(_, r)| format!("{}, up to {}", change_name(r), num(r.max_dev)));
    if brief { e } else { e.child(text(words).font(TEXT).color(k.t.soft).ml(4.)) }
}

/// What the colors of the heatmap stand for.
fn heat_scale(s: &State, k: &Kit) -> El {
    let l = s.look();
    let colors: &[u32] = if l.heat_signed {
        &[0x2670e6, 0x3fb6f7, 0xcdcdcd, 0xffb12d, 0xee2f3f]
    } else {
        &[0x30123b, 0x4662d7, 0x35abf8, 0x1ae4b6, 0x72fe5e, 0xc8ef34, 0xfaba39, 0xf66b19, 0xca2a04]
    };
    let stops: Vec<(f32, Color)> = colors.iter().enumerate().map(|(i, c)| (i as f32 / (colors.len() - 1) as f32, Color::srgb(*c))).collect();
    let far = num(l.range);
    let marks = if l.heat_signed { [format!("−{far}"), "0".into(), format!("+{far}")] } else { ["0".into(), num_like(l.range / 2., l.range), far] };
    col()
        .w_full()
        .child(el().w_full().h(10.).radius(3.).linear_gradient(FRAC_PI_2, stops))
        .child(row().w_full().justify_between().children(marks.map(|m| text(m).font(font(11.5)).color(k.t.soft))))
}
