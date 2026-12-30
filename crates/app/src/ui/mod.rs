//! What the window shows.

mod bits;
mod bundles;
mod commits;
mod compare;
mod corner;
mod github;
mod history;
mod settings;
mod stage;
mod title;
mod tree;

use crate::column::{Choosing, Hand};
use crate::icons;
use crate::place::Panel;
use crate::platform::PHONE;
use crate::state::{Capture, State};
use crate::theme::*;
#[cfg(not(target_os = "android"))]
pub use bits::browse;
use bits::{Kit, More, NOTHING};
pub use compare::MODES as COMPARE_KEYS;
use facet_view::Shade;
use facet_view::camera::{HOME_AZ, HOME_EL};
use facet_view::look::Section;
use rune::{BackGestureEvent, Color, Cursor, Cx, El, HelpLook, Icon, LoopSpec, Phase, Side, Tx, canvas, col, el, icon, row, text};
use std::f32::consts::{FRAC_PI_2, PI};
pub use title::pick_file;
pub use tree::{Rows, find_key, model_key};

pub const TITLE: f32 = 44.;
const TITLE_SMALL: f32 = 48.;
/// The share of a tall small screen that a panel below the picture has.
const BELOW: f32 = 0.45;

/// The whole window.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    s.room.set((w, h));
    let k = Kit { t: theme(s.look().dark), touch: cx.touch_controls() || PHONE };
    let t = &k.t;
    cx.help_look(HelpLook::system(t.dark).fill(t.ink).ink(t.bg).radius(6.).padding(8., 4.).font(SMALL).gap(8.).delay(0.35));
    let [top, right, bottom, left] = cx.safe_area();
    let (small, shown) = (s.small(), s.shown());
    let open: Vec<Panel> = [(Panel::Tree, shown.tree), (Panel::View, shown.view), (Panel::History, shown.history)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    let widths = s.prefs.widths.fit(&open, w);
    let height = if small { TITLE_SMALL } else { TITLE };

    // A column that is not on screen cannot say that it takes the file.
    let hidden = match s.dropping {
        Some(Hand::Left) if !shown.tree => Some("Drop to open"),
        Some(Hand::Right) if !shown.history => Some("Drop to compare with it"),
        _ => None,
    };
    let picture = takes_drops(stage::picture(s, &k), beside).children(hidden.map(|words| here(&k, words)));
    let panel = |p: Panel| match p {
        Panel::Tree => holds(s, &k, Hand::Left, tree::column(s, &k, Hand::Left)),
        Panel::View => settings::panel(s, &k),
        Panel::History => holds(s, &k, Hand::Right, history::panel(s, &k)),
    };
    let side = |p: Panel| panel(p).w(widths.of(p)).h_full();
    let edge = || el().w(1.).h_full().fill(t.line);
    let upright = small && w <= 760.;
    let body = if small {
        let below = open.iter().find(|p| **p != Panel::Tree).map(|p| panel(*p));
        let part = match (below, upright) {
            (Some(p), true) => col().child(picture).child(k.rule()).child(p.w_full().h((h - height) * BELOW)),
            (Some(p), false) => row().child(picture).child(edge()).child(p.w(300.).h_full()),
            (None, _) => row().child(picture),
        };
        part.w_full().grow(1.).min_h(0.).items_stretch()
    } else {
        let mut line = row().w_full().grow(1.).min_h(0.).items_stretch();
        if shown.tree {
            line = line.child(side(Panel::Tree)).child(edge());
        }
        line = line.child(picture);
        for p in [Panel::View, Panel::History] {
            if open.contains(&p) {
                line = line.child(edge()).child(side(p));
            }
        }
        line
    };
    let mut all =
        col().size(w, h).pt(top).pr(right).pb(bottom.max(cx.keyboard_inset())).pl(left).fill(t.panel).child(title::title(s, &k, cx).h(height)).child(k.rule()).child(body);
    if !small {
        all = all.children(open.iter().map(|&p| grip(&k, p, &open, widths, w)));
    }
    if small && shown.tree {
        const LEFT: f32 = 48.;
        const WIDEST: f32 = 344.;
        let y = top + height + 1.;
        all = all
            .child(el().pin(Some(0.), Some(y), Some(0.), Some(0.)).fill(Color::BLACK.alpha(0.6)).label("Close").on_press(|s: &mut State| s.toggle(Panel::Tree)))
            .child(tree::column(s, &k, Hand::Left).pin(Some(left), Some(y), None, Some(bottom)).w((w - LEFT).min(WIDEST)));
    }
    // Android closes Facet unless it hears that Back has something to do here.
    if PHONE && s.can_close() {
        all = all.on_back_gesture(|s: &mut State, e, _| if e == BackGestureEvent::Committed { s.close_top() } else { true });
    }
    all.children(github::link_window(s, &k))
}

/// The column that takes what is dropped on the picture: the right one, to compare with it, once there is a main file.
fn beside(s: &State) -> Hand {
    if s.file.is_some() { Hand::Right } else { Hand::Left }
}
fn takes_drops(e: El, to: fn(&State) -> Hand) -> El {
    e.on_drop_hover(move |s: &mut State, on, _| {
        let hand = to(s);
        // The next place may have heard of the drag before this one hears that it left.
        if on {
            s.dropping = Some(hand);
        } else if s.dropping == Some(hand) {
            s.dropping = None;
        }
    })
    .on_drop_files(move |s: &mut State, files, tx| {
        s.dropping = None;
        let Some(path) = files.first().and_then(|p| p.to_str()) else { return };
        let hand = to(s);
        s.open_in(hand, path);
        s.reveal(hand, tx);
    })
}
/// A side panel that takes files and folders, and the other column to trade places with it.
fn holds(s: &State, k: &Kit, hand: Hand, e: El) -> El {
    let e = takes_drops(e, if hand == Hand::Left { |_| Hand::Left } else { |_| Hand::Right });
    let e = e.accepts_payload(move |s: &State, p| s.can_swap() && p.downcast_ref::<Hand>().is_some_and(|from| *from != hand));
    let e = e.on_payload_drop(|s: &mut State, _, _, _| s.swap());
    let words = match hand {
        _ if s.dropping != Some(hand) => return e,
        Hand::Left => "Drop to open here",
        Hand::Right => "Drop to compare with it",
    };
    e.child(here(k, words))
}
/// Marks the place where something can be dropped.
fn here(k: &Kit, words: &str) -> El {
    el().key("drop")
        .pin(Some(8.), Some(8.), Some(8.), Some(8.))
        .center()
        .padding(16.)
        .radius(12.)
        .fill(k.t.bg.alpha(0.82))
        .border(2., k.t.ink)
        .child(text(words.to_string()).font(medium(15.)).color(k.t.ink).align(rune::Align::Center).wrap())
}

/// The edge of a side panel, which can be dragged to make it wider or narrower.
fn grip(k: &Kit, p: Panel, open: &[Panel], widths: crate::place::Widths, room: f32) -> El {
    const WIDTH: f32 = 9.;
    let after = |p: Panel| match p {
        Panel::History => 0.,
        _ if open.contains(&Panel::History) => widths.history + 1.,
        _ => 0.,
    };
    let e = el().key(format!("grip-{p:?}")).w(WIDTH).cursor(Cursor::ResizeColumn).hover_group().role("separator").label("Width of this panel");
    let top = Some(TITLE + 1.);
    let e = match p {
        Panel::Tree => e.pin(Some(widths.tree - WIDTH / 2.), top, None, Some(0.)),
        _ => e.pin(None, top, Some(widths.of(p) + after(p) - WIDTH / 2.), Some(0.)),
    };
    let open: Vec<Panel> = open.to_vec();
    let set = move |s: &mut State, to: f32| {
        s.prefs.widths = widths.dragged(&open, room, p, to);
        let w = s.prefs.widths;
        s.keeper.change(move |x| x.widths = w);
    };
    let reset = set.clone();
    // The repository is on the left, so it grows to the right; the others grow to the left.
    let way = if p == Panel::Tree { 1. } else { -1. };
    e.on_drag(move |s: &mut State, d, _| {
        if d.phase == Phase::Down {
            s.grip = Some((p, widths.of(p)));
        } else if let Some((_, from)) = s.grip {
            set(s, from + way * d.dx);
        }
        if d.phase == Phase::Up {
            s.grip = None;
        }
    })
    .on_double_press(move |s: &mut State| reset(s, crate::place::Widths::default().of(p)))
    .child(el().pin(Some(WIDTH / 2. - 1.), Some(0.), None, Some(0.)).w(2.).fill(NOTHING).group_fill(k.t.soft))
}

// ---- What floats on the picture ----

struct Tool<'a> {
    icon: &'static Icon,
    name: &'a str,
    key: &'a str,
    on: bool,
    off: bool,
}

fn tool(k: &Kit, p: Tool, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let (t, size) = (&k.t, k.pick(34., 40.));
    let e = el()
        .key(p.name.to_string())
        .size(size, size)
        .center()
        .radius(ROUND_TOOL)
        .fill(if p.on { t.accent } else { NOTHING })
        .hover_fill(if p.on { t.accent } else { t.hover })
        .hover_group()
        .label(p.name)
        .checked(p.on)
        .disabled(p.off)
        .opacity(if p.off { 0.4 } else { 1. })
        .child(icon(p.icon, 18.).color(if p.on { t.on_accent } else { t.soft }).group_color(if p.on { t.on_accent } else { t.ink }))
        .on_press(move |s: &mut State, tx: &mut Tx| act(s, tx));
    if k.touch {
        return e;
    }
    let e = e.help(p.name).help_side(Side::Right);
    if p.key.is_empty() { e } else { e.help_keys(p.key.split(' ')) }
}
const ROUND_TOOL: f32 = 7.;

fn rail(s: &State, k: &Kit) -> El {
    let l = s.look();
    let none = s.model.is_none();
    let gap = || k.rule().w(k.pick(26., 32.)).self_center().my(3.);
    let on = |icon, name, key, on| Tool { icon, name, key, on, off: false };
    let act = |icon, name, key| Tool { icon, name, key, on: false, off: none };
    let bar = col()
        .padding(4.)
        .gap(2.)
        .child(tool(k, on(&icons::HOUSE, "Home view", "Home", false), |s, _| home(s)))
        .child(tool(k, on(&icons::MAXIMIZE, "Fit to view", "F", false), |s, _| s.viewer.frame(false)))
        .child(tool(k, on(&icons::BOX, if l.ortho { "Perspective" } else { "Orthographic" }, "O", l.ortho), |s, _| s.set(|l| l.ortho = !l.ortho)))
        .child(gap())
        .child(tool(k, on(&icons::SPLINE, "Outline edges", "E", l.edges), |s, _| s.set(|l| l.edges = !l.edges)))
        .child(tool(k, on(&icons::TRIANGLE, "Wireframe", "W", l.wire), |s, _| s.set(|l| l.wire = !l.wire)))
        .child(tool(k, on(&icons::GRID, "Grid", "G", l.grid), |s, _| s.set(|l| l.grid = !l.grid)))
        .child(tool(k, on(&icons::MOVE, "Dimensions", "B", l.bounds), |s, _| s.set(|l| l.bounds = !l.bounds)))
        .child(gap())
        .child(tool(k, on(&icons::SCISSORS, "Cut open", "X", l.section != Section::Off), |s, _| cut(s)))
        .child(tool(k, Tool { on: s.measuring, ..act(&icons::RULER, "Measure", "M") }, |s, _| s.measure()))
        .child(tool(k, act(&icons::CAMERA, "Save picture", ""), |s, _| s.take_picture(Capture::Save)))
        .child(tool(k, act(&icons::COPY, "Copy picture", "Ctrl Shift C"), |s, _| s.take_picture(Capture::Copy)));
    let bar = if PHONE { bar.child(tool(k, on(&icons::EXPAND, "Full screen", "", false), |_, tx| tx.toggle_full_screen())) } else { bar };
    let bar = k.bar(bar).key("rail");
    if !s.small() {
        return bar.pin(Some(12.), Some(12.), None, None);
    }
    let room = if s.comparing() { 16. } else { 82. };
    let height = s.viewer.camera.size[1] as f32 - room;
    bar.pin(Some(8.), Some(8.), None, None).max_h(height).scroll(Default::default())
}
pub fn home(s: &mut State) {
    s.viewer.frame_from(HOME_AZ, HOME_EL, false);
}
pub fn cut(s: &mut State) {
    s.set(|l| l.section = if l.section == Section::Off { Section::X } else { Section::Off });
}

/// A ball in the look of a shading.
fn ball(shade: Shade) -> El {
    const SIZE: f32 = 22.;
    let c = Color::srgb;
    let e = el().size(SIZE, SIZE).radius(SIZE / 2.);
    match shade {
        Shade::Studio => e.radial_gradient([0.34, 0.28], 0.97 * SIZE, [(0., c(0xffffff)), (0.38, c(0xb7bdc7)), (0.88, c(0x5a616c)), (1., c(0x5a616c))]),
        Shade::Original => {
            let colors = [0xd86a4a, 0xe0b34c, 0x5fa777, 0x4a82c4, 0x9a62b4, 0xd86a4a];
            let stops: Vec<(f32, Color)> = colors.iter().enumerate().map(|(i, x)| (i as f32 / 5., c(*x))).collect();
            e.conic_gradient([0.5, 0.5], 40f32.to_radians(), stops)
        }
        Shade::Clay => e.radial_gradient([0.36, 0.3], 0.95 * SIZE, [(0., c(0xf1dccb)), (0.55, c(0xc08e74)), (1., c(0x6d4a3c))]),
        Shade::Metal => e.linear_gradient(PI, [(0., c(0xf4f6f9)), (0.38, c(0x9aa3b0)), (0.5, c(0x23272d)), (0.6, c(0x6d7683)), (1., c(0xd8dde4))]),
        Shade::Zebra => {
            // Hard stripes: each color starts where the last one ends.
            let stripe = |i: usize| {
                let color = if i.is_multiple_of(2) { c(0xf3f3f3) } else { c(0x17191c) };
                [(i as f32 / 7., color), ((i + 1) as f32 / 7., color)]
            };
            e.linear_gradient(172f32.to_radians(), (0..7).flat_map(stripe).collect::<Vec<_>>())
        }
        Shade::Normals => e.linear_gradient(FRAC_PI_2, [(0., c(0x7bd6b0)), (0.45, c(0x7c82f6)), (1., c(0xf080b8))]),
        Shade::Flat => e.fill(c(0xaab1bc)),
        Shade::Xray => e.radial_gradient([0.5, 0.5], 0.5 * SIZE, [(0., c(0x8ab4e8).alpha(0.13)), (0.3, c(0x8ab4e8).alpha(0.13)), (1., c(0xa9cdf5))]).border(1., c(0xa9cdf5)),
    }
}
fn shade_name(shade: Shade) -> &'static str {
    match shade {
        Shade::Original => "Original",
        Shade::Studio => "Studio",
        Shade::Clay => "Clay",
        Shade::Metal => "Metal",
        Shade::Zebra => "Zebra",
        Shade::Normals => "Normals",
        Shade::Flat => "Flat",
        Shade::Xray => "X-ray",
    }
}
fn shades(s: &State, k: &Kit) -> El {
    /// Below this the picture has no room for the full width.
    const TIGHT: f64 = 860.;
    let t = &k.t;
    let tight = s.viewer.camera.size[0] <= TIGHT;
    let one = |shade: Shade| {
        let on = s.look().shade == shade;
        let e = col()
            .key(shade_name(shade))
            .w(if tight { 46. } else { 56. })
            .pt(5.)
            .pb(4.)
            .gap(3.)
            .items_center()
            .radius(8.)
            .role("radio")
            .checked(on)
            .fill(if on { t.raise } else { NOTHING })
            .hover_fill(if on { t.raise } else { t.hover })
            .hover_group()
            .child(ball(shade))
            .child(text(shade_name(shade)).font(font(if tight { 11. } else { 11.5 })).color(if on { t.ink } else { t.soft }).group_color(t.ink))
            .on_press(move |s: &mut State| s.set_shade(shade));
        if on { e.border(1., t.faint) } else { e }
    };
    row().padding(4.).gap(1.).children(s.shades().into_iter().map(one))
}

fn dock(s: &State, k: &Kit) -> El {
    let l = s.look();
    let width = s.viewer.camera.size[0] as f32 - 16.;
    let mut dock = col().key("dock").pin(Some(0.), None, Some(0.), Some(if s.small() { 8. } else { 14. })).gap(8.).items_center();
    if l.section != Section::Off {
        let axes = [(Section::X, "X"), (Section::Y, "Y"), (Section::Z, "Z")];
        let position = bits::Slider::new("Cut position", l.section_at as f64, (0., 1.), format!("{:.0}%", l.section_at * 100.)).step(0.002);
        dock = dock.child(
            k.bar(row())
                .key("cut")
                .max_w(width)
                .items_center()
                .gap(12.)
                .px(8.)
                .py(5.)
                .child(el().w(96.).child(k.seg(&axes, |a| a == l.section, |s, a| s.set(|l| l.section = a))))
                .child(el().w(if s.small() { 130. } else { 240. }).child(k.slider(position, |s, v| s.set(|l| l.section_at = v as f32))))
                .child(k.ghosty(None, "Flip", false).on_press(|s: &mut State| s.set(|l| l.section_flip = !l.section_flip))),
        );
    }
    // A small screen needs the room while comparing; the shading is in the settings too.
    if s.small() && s.comparing() {
        return dock;
    }
    let bar = k.bar(el()).key("shades").max_w(width);
    dock.child(if s.small() { bar.child(shades(s, k).scroll_x().max_w(width)) } else { bar.child(shades(s, k)) })
}

fn busy(s: &State, k: &Kit) -> Option<El> {
    let (t, b) = (&k.t, s.busy.as_ref()?);
    let glow = el().h(3.).w(80.).linear_gradient(FRAC_PI_2, [(0., t.line), (0.5, t.ink), (1., t.line)]).looping(LoopSpec::slide(1.1, [-80., 0.], [320., 0.]));
    let pill =
        k.bar(col()).min_w(200.).px(14.).pt(9.).pb(11.).gap(7.).role("status").child(k.plain(b.text.clone())).child(el().w_full().h(3.).radius(2.).fill(t.line).clip().child(glow));
    Some(row().key("busy").pin(Some(0.), None, Some(0.), Some(110.)).justify_center().child(pill))
}

fn toast(s: &State, k: &Kit) -> Option<El> {
    const WIDEST: f32 = 420.;
    let (t, x) = (&k.t, s.toast.as_ref()?);
    let e = k
        .bar(row())
        .key("toast")
        .role("alert")
        .items_center()
        .gap(9.)
        .py(9.)
        .pl(14.)
        .pr(9.)
        .children(x.bad.then(|| icon(&icons::ALERT, 16.).color(t.del)))
        .child(k.plain(x.text.clone()).wrap().shrink())
        .child(k.ico(&icons::CLOSE, "Dismiss", false).size(k.pick(24., 40.), k.pick(24., 40.)).on_press(|s: &mut State| s.toast = None));
    let e = if x.bad { e.border(1., t.del) } else { e };
    let w = s.viewer.camera.size[0] as f32;
    Some(if s.small() { e.pin(Some(8.), None, Some(8.), Some(8.)).justify_between() } else { e.pin(None, None, Some(14.), Some(14.)).max_w(WIDEST.min(w - 28.)) })
}

/// What to do next while no model is open.
fn hint(s: &State, k: &Kit) -> Option<El> {
    if s.model.is_some() || s.busy.is_some() || s.no_gpu.is_some() || matches!(s.viewer.now(), Some(facet_view::Shape::Early(..))) {
        return None;
    }
    let words = match &s.left.opening {
        Some(o) if o.error.is_some() => return None,
        Some(o) => format!("Opening {}", o.name),
        None if s.left.tree.is_some() && s.left.choosing != Choosing::Repository => "Choose a model from the list".into(),
        None if PHONE => "Open a repository or a file from the panel".into(),
        None => "Open a repository from the panel, or drop a file here".into(),
    };
    let y = s.viewer.camera.size[1] as f32 * 0.45;
    Some(text(words).font(font(14.)).color(k.t.soft).align(rune::Align::Center).wrap().pin(Some(60.), Some(y), Some(60.), None))
}

/// The mark of Facet: a cube with a green and a red side.
fn mark(k: &Kit) -> El {
    let (ink, add, del) = (k.t.ink, k.t.add, k.t.del);
    let cube = rune::Shape::new()
        .fill([[12., 12.], [12., 22.], [21., 17.], [21., 7.]], add)
        .fill([[12., 12.], [3., 7.], [3., 17.], [12., 22.]], del)
        .stroke_svg("M12 2 21 7v10l-9 5-9-5V7z", 1.6, rune::LineCap::Round, ink)
        .view_box(24., 24.);
    canvas(cube).size(20., 20.)
}
