//! The settings of the view and of Facet.

use super::bits::{Kit, More, Slider, browse};
use super::{github, history, shades};
use crate::icons;
use crate::platform::{self, PHONE};
use crate::state::State;
use crate::theme::*;
use facet_engine::model::Up;
use facet_library::{archive::in_zip, is_local};
use facet_view::camera::TurnKey;
use facet_view::look::{Backdrop, Palette, Quality, Room, Tone, color};
use facet_view::{Look, Viewer};
use rune::{Color, El, Tx, col, el, row, text};

const COLORS: [&str; 6] = ["#b4bac4", "#e8e4dc", "#d8a679", "#7fa6c9", "#8fb58d", "#5b6069"];

pub fn panel(s: &State, k: &Kit) -> El {
    let reset = k.ghosty(Some(&icons::RESET), "Reset", false).on_press(State::reset_look);
    let head = k.head().justify_between().child(text("Settings").font(bold(13.)).color(k.t.ink).px(6.)).child(reset);
    let parts =
        [Some(hub(s, k)), Some(look(s, k)), Some(light(s, k)), Some(model(s, k)), Some(camera(s, k)), (!PHONE).then(|| trackpad(s, k)), Some(differences(s, k)), Some(app(s, k))];
    let mut inside = vec![];
    for (i, p) in parts.into_iter().flatten().enumerate() {
        if i > 0 {
            inside.push(k.rule().mb(12.));
        }
        inside.push(p);
    }
    let list = col().key("settings-list").w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(10.).children(inside));
    col().key("settings").fill(k.t.panel).clip().child(head).child(k.rule()).child(list)
}

fn part(k: &Kit, name: &str) -> El {
    col().key(name.to_string()).w_full().px(4.).pt(4.).pb(14.).child(text(name.to_string()).font(bold(13.)).color(k.t.ink).mb(6.))
}
/// A switch for one part of the look.
fn flag(s: &State, k: &Kit, name: &str, hint: &str, of: fn(&mut Look) -> &mut bool) -> El {
    let on = *of(&mut s.look().clone());
    k.toggle(name, hint, on, move |s, v| s.set(|l| *of(l) = v))
}
fn percent(v: f32) -> String {
    format!("{v:.2}")
}

fn hub(s: &State, k: &Kit) -> El {
    part(k, "GitHub").child(github::account(s, k))
}

fn look(s: &State, k: &Kit) -> El {
    let l = s.look();
    let quality = [(Quality::CLEAN, "Clean"), (Quality::DETAILED, "Detailed")];
    let msaa = [(1, "Off"), (2, "2×"), (4, "4×"), (8, "8×")];
    let samples = [(1, "Off"), (8, "8"), (24, "24"), (64, "64")];
    let scale = [(0.5, "50%"), (0.75, "75%"), (1., "100%"), (1.5, "150%")];
    part(k, "Look")
        .child(k.seg(&quality, |q| q == l.quality(), |s, q| s.set(|l| l.set_quality(q))))
        .child(k.about("Clean is the fastest and shows changes only. Detailed adds shadows, corner shading and markers."))
        .child(k.field("Antialiasing", k.seg(&msaa, |v| v == l.msaa.max(1), |s, v| s.set(|l| l.msaa = v))))
        .child(k.field("Refine when still", k.seg(&samples, |v| v == l.samples, |s, v| s.set(|l| l.samples = v))))
        .child(k.field("Resolution", k.seg(&scale, |v| v == l.scale, |s, v| s.set(|l| l.scale = v))))
}

fn light(s: &State, k: &Kit) -> El {
    let l = s.look();
    let rooms = [(Room::Studio, "Studio"), (Room::Soft, "Soft"), (Room::Contrast, "Contrast"), (Room::Daylight, "Daylight")];
    let tones = [(Tone::Neutral, "Neutral"), (Tone::Aces, "Film"), (Tone::Agx, "Soft"), (Tone::None, "Off")];
    let corner = if l.ao == 0. { "Off".into() } else { percent(l.ao) };
    part(k, "Light")
        .child(k.seg(&rooms, |v| v == l.room, |s, v| s.set(|l| l.room = v)))
        .child(k.slider(Slider::new("Brightness", l.light as f64, (0., 2.5), percent(l.light)).step(0.02).reset(1.), |s, v| s.set(|l| l.light = v as f32)))
        .child(k.slider(Slider::new("Direction", l.room_turn as f64, (0., 360.), format!("{:.0}°", l.room_turn)).step(1.).reset(0.), |s, v| s.set(|l| l.room_turn = v as f32)))
        .child(k.slider(Slider::new("Exposure", l.exposure as f64, (0.3, 3.), percent(l.exposure)).log().reset(1.), |s, v| s.set(|l| l.exposure = v as f32)))
        .child(k.slider(Slider::new("Corner shading", l.ao as f64, (0., 1.5), corner).step(0.02).reset(0.7), |s, v| s.set(|l| l.ao = v as f32)))
        .child(k.slider(Slider::new("Corner radius", l.ao_radius as f64, (0.02, 0.5), percent(l.ao_radius)).log().reset(0.12), |s, v| s.set(|l| l.ao_radius = v as f32)))
        .child(flag(s, k, "Shadows", "", |l| &mut l.shadow))
        .child(k.field("Tone", k.seg(&tones, |v| v == l.tone, |s, v| s.set(|l| l.tone = v))))
}

fn model(s: &State, k: &Kit) -> El {
    let l = s.look();
    let mut e = part(k, "Model");
    if s.small() {
        e = e.child(el().w_full().mx(-4.).scroll_x().child(shades(s, k)));
    }
    e = e.child(k.field("Colour", colors(s, k))).children(mixer(s, k));
    e = e.child(flag(s, k, "Smooth shading", "Hide the facets of curved surfaces", |l| &mut l.smooth)).child(flag(s, k, "Outline edges", "", |l| &mut l.edges));
    if l.edges {
        let width = Slider::new("Edge width", l.edge_width as f64, (0.5, 4.), format!("{:.1}", l.edge_width)).step(0.1).reset(1.1);
        e = e.child(k.slider(width, |s, v| s.set(|l| l.edge_width = v as f32)));
    }
    const INSIDE_OUT: &str = "Paint faces seen from behind, which usually means flipped normals";
    e.child(flag(s, k, "Wireframe", "", |l| &mut l.wire)).child(flag(s, k, "Mark inside-out faces", INSIDE_OUT, |l| &mut l.backfaces))
}
fn colors(s: &State, k: &Kit) -> El {
    let size = k.pick(24., 32.);
    let now = s.look().color;
    let ring = |on: bool, inside: El| {
        // Room for the ring, which says which color is chosen.
        const ROOM: f32 = 3.;
        let e = el().size(size + ROOM * 2., size + ROOM * 2.).center().radius(size / 2. + ROOM).child(inside);
        if on { e.border(2., k.t.ink) } else { e }
    };
    let round = || el().size(size, size).radius(size / 2.).border(1., Color::BLACK.alpha(0.2));
    let one = |hex: &'static str| {
        let c = u32::from_str_radix(&hex[1..], 16).expect("the color is six digits");
        ring(color(hex) == now, round().fill(Color::srgb(c))).key(hex).label(format!("Colour {hex}")).on_press(move |s: &mut State| {
            s.mixing = None;
            s.set(|l| l.color = color(hex));
        })
    };
    let wheel = [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000];
    let wheel: Vec<(f32, Color)> = wheel.iter().enumerate().map(|(i, c)| (i as f32 / 6., Color::srgb(*c))).collect();
    let own = s.mixing.is_some() || !COLORS.iter().any(|c| color(c) == now);
    let other = ring(own, round().conic_gradient([0.5, 0.5], 0., wheel)).key("other").label("Another colour").help("Another colour");
    row().gap(1.).mx(-3.).children(COLORS.into_iter().map(one)).child(other.on_press(|s: &mut State| s.mixing = if s.mixing.is_none() { Some([0.58, 0.4, 0.75]) } else { None }))
}
/// Three sliders for a color of one's own.
fn mixer(s: &State, k: &Kit) -> Vec<El> {
    let Some(now) = s.mixing else { return vec![] };
    let parts = [("Hue", format!("{:.0}°", now[0] * 360.)), ("Saturation", format!("{:.0}%", now[1] * 100.)), ("Lightness", format!("{:.0}%", now[2] * 100.))];
    let one = |(i, (name, shown)): (usize, (&str, String))| {
        k.slider(Slider::new(name, now[i], (0., 1.), shown), move |s, v| {
            let mut to = s.mixing.unwrap_or(now);
            to[i] = v;
            s.mixing = Some(to);
            s.set(|l| l.color = color(&hex_of(to)));
        })
    };
    parts.into_iter().enumerate().map(one).collect()
}
/// Hue, saturation and value, each from 0 to 1, as a color with six digits.
fn hex_of([h, s, v]: [f64; 3]) -> String {
    let part = |n: f64| {
        let at = (n + h * 6.) % 6.;
        let c = v - v * s * at.min(4. - at).clamp(0., 1.);
        (c * 255.).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", part(5.), part(3.), part(1.))
}

fn camera(s: &State, k: &Kit) -> El {
    let l = s.look();
    let backdrops = [(Backdrop::Auto, "Theme"), (Backdrop::Black, "Black"), (Backdrop::White, "White"), (Backdrop::Blueprint, "Blue")];
    let ups = [(Up::Y, "Y"), (Up::Z, "Z")];
    let up = s.viewer.up();
    part(k, "Camera and backdrop")
        .child(k.slider(Slider::new("Field of view", l.fov as f64, (10., 90.), format!("{:.0}°", l.fov)).step(1.).reset(32.), |s, v| {
            // The model keeps its size on screen.
            let half = |fov: f64| (fov.to_radians() / 2.).tan();
            let mut to = s.viewer.camera.pose;
            to.dist *= half(s.look().fov as f64) / half(v);
            s.viewer.camera.go(to, true);
            s.set(|l| l.fov = v as f32);
        }))
        .child(flag(s, k, "Orthographic", "", |l| &mut l.ortho))
        .child(flag(s, k, "Keep turning after release", "The view glides to a stop when you let go of the mouse", |l| &mut l.inertia))
        .child(flag(s, k, "Grid", "", |l| &mut l.grid))
        .child(k.field("Backdrop", k.seg(&backdrops, |v| v == l.backdrop, |s, v| s.set(|l| l.backdrop = v))))
        .children(s.model.as_ref().map(|_| k.field("Up axis", k.seg(&ups, |v| v == up, |s, v| Viewer::set_up(&mut s.viewer, v)))))
}

fn trackpad(s: &State, k: &Kit) -> El {
    let l = s.look();
    let keys = [(TurnKey::Shift, "Shift"), (TurnKey::Ctrl, "Ctrl"), (TurnKey::Alt, "Alt")];
    let held = l.turn_keys.clone();
    part(k, "Trackpad")
        .child(k.about("Two fingers move the view and pinch to zoom. Lift one of them, or hold a key, to turn it instead."))
        .child(k.field(
            "Turn while holding",
            k.seg(
                &keys,
                |v| held.contains(&v),
                |s, v| {
                    s.set(|l| match l.turn_keys.iter().position(|x| *x == v) {
                        Some(i) => drop(l.turn_keys.remove(i)),
                        None => l.turn_keys.push(v),
                    })
                },
            ),
        ))
        .child(k.slider(Slider::new("Speed", l.pad_speed as f64, (0.25, 4.), format!("{:.2}×", l.pad_speed)).log().reset(1.), |s, v| s.set(|l| l.pad_speed = v as f32)))
}

fn differences(s: &State, k: &Kit) -> El {
    let l = s.look();
    let palettes = [(Palette::Git, "Git"), (Palette::Safe, "Colour-blind"), (Palette::Neon, "Neon")];
    let f = |name, hint, of| flag(s, k, name, hint, of);
    const NOISE: &str = "Also show the small differences that a new export causes on curved surfaces";
    part(k, "Differences")
        .child(k.field("Colours", k.seg(&palettes, |v| v == l.palette, |s, v| s.set(|l| l.palette = v))))
        .child(f("Point out tiny changes", "A numbered ring around changes too small to notice", |l| &mut l.tiny_pins))
        .child(f("Number every change", "", |l| &mut l.pins))
        .child(f("Changed edges", "", |l| &mut l.diff_edges))
        .child(f("Changed points", "", |l| &mut l.diff_points))
        .child(f("Lines from old to new points", "", |l| &mut l.travel))
        .child(f("Removed material", "", |l| &mut l.ghost))
        .child(f("Show changes through the model", "", |l| &mut l.xray_changes))
        .child(k.toggle("Count new triangles as changes", NOISE, l.mesh_noise, |s, v| {
            s.set(|l| l.mesh_noise = v);
            if let Some((old, new, aligned)) = s.compare.as_ref().map(|c| (c.old.clone(), c.new.clone(), c.aligned)) {
                s.compare(old, new, aligned, false);
            }
        }))
        .child(f("Re-triangulated faces", "Faces whose triangles changed while the shape did not", |l| &mut l.topo))
        .child(f("Heatmap shows direction", "Blue is inside the old surface, red is outside", |l| &mut l.heat_signed))
}

fn app(s: &State, k: &Kit) -> El {
    let mut e = part(k, "App");
    if s.small() {
        e = e.child(flag(s, k, "Dark theme", "", |l| &mut l.dark));
    }
    if let Some(f) = s.file.clone().filter(|f| is_local(f) && !in_zip(f)) {
        e = e.child(k.wide("Make Facet the default viewer").on_press(|s: &mut State, tx: &mut Tx| platform::make_default(s, tx)));
        e = e.child(k.wide("Show file in folder").on_press(move |s: &mut State, tx: &mut Tx| platform::reveal(s, &f, tx)));
    }
    if let Some(url) = history::web_page(s) {
        e = e.child(k.wide("Show on GitHub").on_press(move |s: &mut State, tx: &mut Tx| browse(s, &url, tx)));
    }
    if !PHONE {
        e = e.child(k.toggle("Stay ready in the background", "Keeps one hidden window, so files open at once", s.prefs.keep_warm, |s, v| {
            s.prefs.keep_warm = v;
            s.keeper.change(move |p| p.keep_warm = v);
            platform::keep_warm(v);
        }));
    }
    e = e.child(row().w_full().pt(10.).child(k.soft(format!("Facet {}", crate::VERSION))));
    e.children(s.launch.told().map(|t| k.soft(t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mixed_color_has_the_right_digits() {
        assert_eq!(hex_of([0., 1., 1.]), "#ff0000");
        assert_eq!(hex_of([1. / 3., 1., 1.]), "#00ff00");
        assert_eq!(hex_of([0.5, 0., 0.5]), "#808080");
    }
}
