//! The picture of the model: the pointer, fingers and keys that move it, and the labels drawn over it.

use super::bits::{Kit, More};
use super::{busy, compare, corner, dock, drop_here, hint, rail, toast};
use crate::gfx::SLOT;
use crate::state::{Readout, State};
use crate::theme::*;
use crate::words::num;
use facet_engine::diff::{Change, Region};
use facet_engine::model::Up;
use facet_engine::vec::{V3, add, apply, dist, dot, scale};
use facet_view::Mode;
use facet_view::camera::Grab;
use rune::{Color, Cursor, Drag, El, LineCap, Phase, PointerButton, PointerEvent, Shape, TouchEvent, TouchPhase, Tx, WheelEvent, canvas, col, el, row, text};
use std::f64::consts::{FRAC_PI_2, PI};

/// How near a corner a click must be to measure from it, in points.
const MOUSE_SNAP: f64 = 12.;
const TOUCH_SNAP: f64 = 28.;
/// More places than this are not all numbered.
const MOST_PINS: usize = 60;
/// How much closer a double click brings a place.
const CLOSER: f64 = 0.6;

impl State {
    fn size_picture(&mut self, w: f32, h: f32) {
        let first = self.viewer.camera.size[0] <= 1.;
        self.viewer.camera.size = [w as f64, h as f64];
        if first {
            self.viewer.frame(true);
        }
    }

    fn drag(&mut self, d: &Drag, tx: &mut Tx) {
        // Fingers come one by one, so that two of them can zoom.
        if d.touch() {
            return;
        }
        let (x, y, now) = (d.x as f64, d.y as f64, self.time());
        match d.phase {
            Phase::Down => {
                let m = d.press_mods();
                let grab = match tx.button() {
                    PointerButton::Primary if m.ctrl || m.cmd => Grab::Zoom,
                    PointerButton::Primary if !m.shift => Grab::Turn,
                    _ => Grab::Pan,
                };
                self.readout = None;
                self.viewer.camera.press(grab, x, y, now);
                tx.blur();
            }
            Phase::Move => {
                let view = self.viewer.place_at(d.start_x as f64, d.start_y as f64);
                self.viewer.camera.drag(x, y, view, now);
            }
            Phase::Up if d.cancelled() => self.viewer.camera.cancel(),
            Phase::Up => {
                if self.viewer.camera.release(now) && tx.button() == PointerButton::Primary {
                    self.click(x, y, MOUSE_SNAP, d.press_mods().alt);
                    if d.clicks == 2 && !self.measuring {
                        self.fly_to(x, y);
                    }
                }
            }
        }
    }

    fn touch(&mut self, e: &TouchEvent) {
        let (x, y, now) = (e.x as f64, e.y as f64, self.time());
        match e.phase {
            TouchPhase::Started => self.viewer.camera.touch_down(e.id, x, y, now),
            TouchPhase::Moved => {
                let view = self.viewer.place_at(x, y);
                self.viewer.camera.touch_move(e.id, x, y, view, now);
                if self.viewer.camera.dragging() {
                    self.readout = None;
                }
            }
            TouchPhase::Ended => {
                if self.viewer.camera.touch_up(e.id, now) {
                    /// Two taps this close together are one double tap.
                    const DOUBLE: f64 = 0.3;
                    let again = now - self.tapped < DOUBLE;
                    self.tapped = if again { 0. } else { now };
                    self.click(x, y, TOUCH_SNAP, false);
                    if again && !self.measuring {
                        self.fly_to(x, y);
                    } else if !self.measuring && self.comparing() {
                        // A finger has no place to rest above the glass, so a tap asks instead.
                        self.tell(x, y);
                    }
                }
            }
            TouchPhase::Cancelled => self.viewer.camera.cancel(),
        }
    }

    fn wheel(&mut self, e: &WheelEvent) {
        let (x, y) = (e.x as f64, e.y as f64);
        let view = self.viewer.place_at(x, y);
        let dy = e.unrouted_dy.unwrap_or(e.dy) as f64;
        let now = self.time();
        // Rune counts the way the content moves, the camera the way the wheel turns.
        self.viewer.camera.wheel(x, y, -dy, e.precise, view, now);
    }

    fn point_at(&mut self, e: PointerEvent) {
        let (x, y) = (e.x as f64, e.y as f64);
        self.viewer.camera.mouse = Some([x, y]);
        self.readout = None;
        if !e.pressing && !self.viewer.camera.dragging() && self.comparing() && !self.measuring {
            self.tell(x, y);
        }
    }

    /// Says how far the surface at this place is from the other version.
    fn tell(&mut self, x: f64, y: f64) {
        self.readout = None;
        let Some(h) = self.viewer.hit(x, y) else { return };
        let Some(d) = self.distance(h.local, &h.model) else { return };
        let on_new = self.model.as_ref().is_some_and(|m| std::sync::Arc::ptr_eq(m, &h.model));
        let same = d.abs() <= self.look().tol;
        let text =
            if same { "Unchanged".into() } else { format!("{} {} the {} surface", num(d.abs()), if d > 0. { "outside" } else { "inside" }, if on_new { "old" } else { "new" }) };
        self.readout = Some(Readout { x, y, text, grows: (!same).then_some((d > 0.) == on_new) });
    }

    fn click(&mut self, x: f64, y: f64, snap: f64, exact: bool) {
        if !self.measuring {
            return;
        }
        let Some(h) = self.viewer.hit(x, y) else { return };
        // Snap to a corner of the triangle under the pointer when it is close on screen.
        let topo = &h.model.topo;
        let corners = topo.idx[h.face * 3..h.face * 3 + 3].iter().map(|&c| apply(&self.viewer.root, topo.p(c)));
        let near = corners.filter_map(|p| self.viewer.project(p).map(|q| ((q[0] - x).hypot(q[1] - y), p))).min_by(|a, b| a.0.total_cmp(&b.0));
        let point = near.filter(|n| !exact && n.0 < snap).map_or(h.point, |n| n.1);
        self.points.push(point);
    }

    fn fly_to(&mut self, x: f64, y: f64) {
        if let Some(h) = self.viewer.hit(x, y) {
            let mut to = self.viewer.camera.pose;
            (to.target, to.dist) = (h.point, to.dist * CLOSER);
            self.viewer.camera.go(to, false);
        }
    }
}

pub fn picture(s: &State, k: &Kit) -> El {
    let place = if s.launch.bare { el() } else { rune::effect(SLOT) };
    let view = place
        .key("picture")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .label("The model")
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_layout(|s: &mut State, [_, _, w, h]| s.size_picture(w, h))
        .on_drag(|s: &mut State, d, tx| s.drag(d, tx))
        .touch_drags_at_once()
        .on_touch(|s: &mut State, e, _| {
            s.touch(&e);
            true
        })
        .on_wheel(|s: &mut State, e, _| {
            s.wheel(&e);
            true
        })
        .on_pointer_move_local(|s: &mut State, e, _| s.point_at(e))
        .on_hover_change(|s: &mut State, on, _| {
            if !on {
                (s.viewer.camera.mouse, s.readout) = (None, None);
            }
        });
    let mut main = el().key("main").grow(1.).min_w(0.).min_h(0.).clip().fill(k.t.bg).child(view);
    if s.model.is_some() {
        main = main.children(labels(s, k));
    }
    main = main.child(gizmo(s, k)).children(s.model.as_ref().map(|_| corner::corner(s, k)));
    main = main.child(rail(s, k)).children(s.found().map(|_| compare::bar(s, k))).child(dock(s, k));
    let sorry = s.no_gpu.as_ref().map(|why| {
        col().pin(Some(0.), Some(0.), Some(0.), Some(0.)).center().padding(24.).fill(k.t.bg).child(text(why.clone()).font(font(14.)).color(k.t.soft).wrap().max_w(360.))
    });
    main.children(hint(s, k)).children(readout(s, k)).children(sorry).children(busy(s, k)).children(toast(s, k)).children(drop_here(s, k))
}

// ---- Labels ----

fn change_color(k: &Kit, c: Change) -> Color {
    match c {
        Change::Added => k.t.add,
        Change::Removed => k.t.del,
        Change::Reshaped => k.t.changed,
    }
}
pub fn change_name(r: &Region) -> &'static str {
    match r.kind {
        Change::Added => "Added",
        Change::Removed => "Removed",
        Change::Reshaped => "Reshaped",
    }
}
/// The number of a change on its color.
pub fn badge(k: &Kit, r: &Region, i: usize) -> El {
    row().h(20.).min_w(20.).px(5.).center().radius(10.).fill(change_color(k, r.kind)).child(text((i + 1).to_string()).font(bold(11.5)).color(k.t.on_change))
}

fn labels(s: &State, k: &Kit) -> Vec<El> {
    let (l, v) = (s.look(), &s.viewer);
    let [w, h] = v.camera.size.map(|x| x as f32);
    let mut out: Vec<El> = vec![];
    let cmp = s.comparing() && !v.hold_old;
    if cmp && (l.pins || l.tiny_pins) && l.mode != Mode::Blink {
        out.extend(pins(s, k));
    }
    if l.bounds && !(cmp && l.mode == Mode::Side) {
        out.extend(sizes(s));
    }
    out.extend(measured(s));
    let tag = |words: &str, color| k.bar(row()).key(words.to_string()).radius(6.).px(9.).py(3.).child(text(words.to_string()).font(bold(12.)).color(color));
    let high = if s.small() { 122. } else { 106. };
    if v.hold_old && s.comparing() {
        out.push(row().pin(Some(0.), Some(high), Some(0.), None).justify_center().child(tag("Showing the old version", k.t.del)));
    }
    if cmp && l.mode == Mode::Swipe {
        let x = v.split as f32 * w;
        out.push(tag("Old", k.t.del).pin(None, Some(high), Some(w - x + 14.), None));
        out.push(tag("New", k.t.add).pin(Some(x + 14.), Some(high), None, None));
        out.push(swipe(k, x, h));
    }
    if cmp && l.mode == Mode::Side {
        let line = el().fill(k.t.faint);
        if v.stacked() {
            out.push(line.pin(Some(0.), Some(h / 2.), Some(0.), None).h(1.));
            out.push(tag("Old", k.t.del).pin(None, None, Some(14.), Some(h / 2. + 10.)));
            out.push(tag("New", k.t.add).pin(None, Some(h / 2. + 10.), Some(14.), None));
        } else {
            out.push(line.pin(Some(w / 2.), Some(0.), None, Some(0.)).w(1.));
            out.push(tag("Old", k.t.del).pin(None, Some(high), Some(w / 2. + 14.), None));
            out.push(tag("New", k.t.add).pin(Some(w / 2. + 14.), Some(high), None, None));
        }
    }
    out
}

/// The line between the old and the new version, with a handle.
fn swipe(k: &Kit, x: f32, h: f32) -> El {
    let wide = k.pick(24., 48.);
    let handle = row()
        .pin(Some(wide / 2. - 12.), Some(h / 2. - 20.), None, None)
        .size(24., 40.)
        .center()
        .gap(5.)
        .radius(8.)
        .fill(Color::WHITE)
        .shadow(1., 4., Color::BLACK.alpha(0.4))
        .children((0..2).map(|_| el().size(1.5, 14.).fill(Color::srgb(0x333333))));
    el().key("swipe")
        .pin(Some(x - wide / 2.), Some(0.), None, Some(0.))
        .w(wide)
        .cursor(Cursor::ResizeEw)
        .touch_drags_at_once()
        .on_drag(move |s: &mut State, d, _| {
            let room = s.viewer.camera.size[0] as f32;
            if d.phase == Phase::Down {
                d.data = s.viewer.split as f32 * room;
            }
            s.viewer.split = ((d.data + d.dx) / room).clamp(0.02, 0.98) as f64;
        })
        .child(el().pin(Some(wide / 2. - 1.5), Some(0.), None, Some(0.)).w(3.).fill(Color::BLACK.alpha(0.35)))
        .child(el().pin(Some(wide / 2. - 1.), Some(0.), None, Some(0.)).w(2.).fill(Color::WHITE))
        .child(handle)
}

/// Numbers at the places that changed: at the largest change of a big place, with a ring around a small one.
fn pins(s: &State, k: &Kit) -> Vec<El> {
    /// The ring is a little bigger than the place, but never too small to see.
    const ROOM: f64 = 14.;
    const RING: std::ops::RangeInclusive<f64> = 26.0..=420.0;
    const RINGED: f64 = 60.;
    const TINY: f64 = 40.;
    let (v, l) = (&s.viewer, s.look());
    let [w, h] = v.camera.size;
    let right = v.camera.basis()[0];
    let picked = s.found().and_then(|f| f.picked);
    let few = s.regions().len() <= MOST_PINS;
    let mut used: Vec<[f64; 2]> = vec![];
    let mut out = vec![];
    for (i, r) in s.regions().iter().take(MOST_PINS).enumerate() {
        let center = apply(&v.root, r.center);
        let peak = apply(&v.root, r.peak);
        let (Some(p), Some(q)) = (v.project_now(center), v.project_now(add(center, scale(right, r.radius)))) else { continue };
        let size = ((q[0] - p[0]).hypot(q[1] - p[1]) * 2. + ROOM).clamp(*RING.start(), *RING.end());
        let on = picked == Some(i);
        let ringed = size <= RINGED || on;
        let Some([x, y]) = (if ringed { Some(p) } else { v.project_now(peak) }) else { continue };
        let up = if ringed { size } else { 28. };
        if !(l.pins || size < TINY) || !(-20.0..=w + 20.).contains(&x) || !(-20.0..=h + 20.).contains(&y) {
            continue;
        }
        let hidden = few && !v.camera.dragging() && v.occluded(peak);
        if hidden && !l.xray_changes {
            continue;
        }
        // Pins on top of each other would hide their numbers, so later ones step aside.
        const ASIDE: f64 = 23.;
        const FARTHEST: f64 = 200.;
        let mut dx = 0.;
        while dx < FARTHEST && used.iter().any(|u| (u[0] - (x + dx)).abs() < 22. && (u[1] - (y - up / 2.)).abs() < 20.) {
            dx += ASIDE;
        }
        used.push([x + dx, y - up / 2.]);
        let color = change_color(k, r.kind);
        let (x, y, up, dx) = (x as f32, y as f32, up as f32, dx as f32);
        if ringed {
            let ring = el().pin(Some(x - up / 2.), Some(y - up / 2.), None, None).size(up, up).radius(up / 2.).border(if on { 2.5 } else { 1.5 }, color);
            // It is only drawn, so the pointer still turns the model under it.
            out.push(ring.key(format!("ring-{i}")).inert());
        }
        // As wide as its digits need.
        const DIGIT: f32 = 7.;
        let wide = 13. + DIGIT * (i + 1).to_string().len() as f32;
        let number = badge(k, r, i).key(format!("pin-{i}")).w(wide).opacity(if hidden && !on { 0.5 } else { 1. });
        let number = if on { number.border(2., k.t.ink) } else { number };
        let number = number.pin(Some(x + dx - wide / 2.), Some(y - up / 2. - 10.), None, None).help(format!("{}, up to {}", change_name(r), num(r.max_dev)));
        out.push(number.on_press(move |s: &mut State| s.go_region(i)));
    }
    out
}

/// A dark label with its middle at a point.
fn tag_at([x, y]: [f64; 2], words: String) -> El {
    const WIDE: f32 = 220.;
    let label = row().h(24.).px(9.).center().radius(6.).fill(Color::srgb(0x111418)).child(text(words).font(TextStyleMono::BOLD).color(Color::WHITE));
    row().pin(Some(x as f32 - WIDE / 2.), Some(y as f32 - 12.), None, None).w(WIDE).justify_center().inert().child(label)
}
struct TextStyleMono;
impl TextStyleMono {
    const BOLD: rune::TextStyle = rune::TextStyle { weight: 600., ..mono(13.) };
}

/// How long the model is along each axis, on the edges of its box nearest to the camera.
fn sizes(s: &State) -> Vec<El> {
    let v = &s.viewer;
    let (min, max, mid, dir) = (v.min, v.max, v.center(), v.camera.dir());
    let near = |i: usize| if dir[i] > 0. { max[i] } else { min[i] };
    let far = if dir[0] > 0. { min[0] } else { max[0] };
    let at: [(V3, f64); 3] = [([mid[0], min[1], near(2)], max[0] - min[0]), ([near(0), min[1], mid[2]], max[2] - min[2]), ([far, mid[1], near(2)], max[1] - min[1])];
    at.into_iter().filter_map(|(p, n)| Some(tag_at(v.project(p)?, num(n)))).collect()
}

fn measured(s: &State) -> Vec<El> {
    if s.points.is_empty() {
        return vec![];
    }
    let at: Vec<Option<[f64; 2]>> = s.points.iter().map(|p| s.viewer.project(*p)).collect();
    let small = |p: [f64; 2]| p.map(|x| x as f32);
    let mut shape = Shape::new();
    let mut tags = vec![];
    for (p, q) in s.points.chunks_exact(2).zip(at.chunks_exact(2)) {
        let (Some(a), Some(b)) = (q[0], q[1]) else { continue };
        shape = shape.line(small(a), small(b), 4., LineCap::Round, Color::BLACK.alpha(0.67)).line(small(a), small(b), 1.5, LineCap::Round, Color::WHITE);
        tags.push(tag_at([(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.], num(dist(p[0], p[1]))));
    }
    for p in at.into_iter().flatten().map(small) {
        let dot = |r: f32| [p[0] - r, p[1] - r, r * 2., r * 2.];
        shape = shape.rounded_rect(dot(4.75), 4.75, Color::srgb(0x111111)).rounded_rect(dot(3.25), 3.25, Color::WHITE);
    }
    let lines = canvas(shape).key("measured").pin(Some(0.), Some(0.), Some(0.), Some(0.)).inert();
    std::iter::once(lines).chain(tags).collect()
}

/// The words beside the pointer, on the side where there is room.
fn readout(s: &State, k: &Kit) -> Option<El> {
    const AWAY: f32 = 16.;
    const WIDEST: f32 = 260.;
    let r = s.readout.as_ref()?;
    let [w, h] = s.viewer.camera.size.map(|x| x as f32);
    let (x, y) = (r.x as f32, r.y as f32);
    let color = match r.grows {
        None => k.t.ink,
        Some(true) => k.t.add,
        Some(false) => k.t.del,
    };
    let e = k.bar(row()).key("readout").radius(7.).px(9.).py(4.).inert().child(text(r.text.clone()).font(TEXT).color(color));
    let (left, right) = if x + AWAY + WIDEST > w { (None, Some(w - x + AWAY)) } else { (Some(x + AWAY), None) };
    let (top, bottom) = if y + 50. > h { (None, Some(h - y + AWAY)) } else { (Some(y + AWAY), None) };
    Some(e.pin(left, top, right, bottom))
}

// ---- The axes ----

/// A ball that shows how the view is turned. Pressing an end of an axis looks along it.
fn gizmo(s: &State, k: &Kit) -> El {
    /// Half the size of what it is drawn on, and how far the ends are from the middle.
    const HALF: f64 = 40.;
    const REACH: f64 = 27.;
    let c = &s.viewer.camera;
    let ([right, up], front) = (c.basis(), c.dir());
    let z_up = s.viewer.up() == Up::Z;
    let axes: [(&str, V3, u32); 3] =
        [("X", [1., 0., 0.], 0xe0455a), ("Y", if z_up { [0., 0., -1.] } else { [0., 1., 0.] }, 0x3d9a55), ("Z", if z_up { [0., 1., 0.] } else { [0., 0., 1.] }, 0x3f7fe0)];
    // Where to look from, for each end: azimuth and elevation.
    const TOP: f64 = 1.6;
    let from = |name: &str, plus: bool| match (name, z_up, plus) {
        ("X", _, true) => (FRAC_PI_2, 0.),
        ("X", _, false) => (-FRAC_PI_2, 0.),
        ("Y", true, true) => (PI, 0.),
        ("Y", true, false) => (0., 0.),
        ("Z", false, true) => (0., 0.),
        ("Z", false, false) => (PI, 0.),
        (_, _, true) => (0., TOP),
        (_, _, false) => (0., -TOP),
    };
    let size = if s.small() { 72. } else { 84. };
    let zoom = size / (HALF * 2.);
    let mut ends: Vec<_> = axes
        .iter()
        .flat_map(|&(name, d, color)| {
            [1., -1.].map(|way| {
                let at = [HALF + dot(d, right) * way * REACH, HALF - dot(d, up) * way * REACH].map(|x| (x * zoom) as f32);
                (dot(d, front) * way, name, way > 0., at, Color::srgb(color))
            })
        })
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mid = [(HALF * zoom) as f32; 2];
    let mut g = el().key("axes").size(size as f32, size as f32).label("View direction");
    for (_, name, plus, [x, y], color) in ends {
        let r = (if plus { 9. } else { 6. } * zoom) as f32;
        if plus {
            g = g.child(canvas(Shape::new().line(mid, [x, y], 2., LineCap::Butt, color)).pin(Some(0.), Some(0.), Some(0.), Some(0.)).inert());
        }
        let (az, el_) = from(name, plus);
        let end = el()
            .key(format!("{name}{plus}"))
            .pin(Some(x - r), Some(y - r), None, None)
            .size(r * 2., r * 2.)
            .radius(r)
            .center()
            .label(format!("Look along {name}"))
            .fill(if plus { color } else { k.t.bg.mix(color, 0.28) })
            .border(1.2, color)
            .hover_border(k.t.ink)
            .on_press(move |s: &mut State| {
                let to = facet_view::camera::Pose { az, el: el_, ..s.viewer.camera.pose };
                s.viewer.camera.go(to, false);
            });
        g = g.child(if plus { end.child(text(name).font(bold(10. * zoom as f32)).color(Color::WHITE)) } else { end });
    }
    let (side, below) = match (s.small(), s.comparing()) {
        (false, _) => (12., 12.),
        (true, true) => (8., 8.),
        (true, false) if s.look().section != facet_view::look::Section::Off => (8., 140.),
        (true, false) => (8., 78.),
    };
    g.pin(None, None, Some(side), Some(below))
}
