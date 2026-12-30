//! Facet: shows 3D models beside their git history, and what changed between two versions.

#[cfg(target_os = "android")]
mod android;
mod column;
mod compare;
#[cfg(not(target_os = "android"))]
pub mod desktop;
mod gfx;
mod github;
mod icons;
mod keys;
mod launch;
mod open;
mod place;
mod platform;
mod prefs;
mod state;
mod theme;
mod thumbs;
#[cfg(windows)]
mod touchpad;
mod ui;
mod words;
mod work;

use facet_view::Mode;
use rune::{App, AppSpec, ColorScheme, Tx, Waker};
use state::{Capture, Line, State};
use std::time::Duration;

/// The number that the build gave this Facet.
pub const VERSION: &str = match option_env!("FACET_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

const SIZE: (f32, f32) = (1440., 900.);
const LEAST: (f32, f32) = (860., 560.);

pub(crate) fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some(LEAST),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(keys::press),
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        ..AppSpec::without_init("Facet", SIZE, ui::view)
    }
}

/// What the app of a phone and that of a computer have in common.
pub(crate) fn hooks(app: App<State>, line: &Line, early: launch::Early) -> App<State> {
    let line = line.clone();
    app.on_key_up_capture(keys::release).on_focus(|s: &mut State, on, _: &mut Tx| if on { s.refresh() } else { s.hold(false) }).compositor(gfx::Gfx::new(line, early))
}

fn setup(s: &mut State, wake: Waker) {
    s.images = Some(rune::ImageCache::new(wake));
}

/// The longest step that motion takes, after a time in which nothing moved.
const LONGEST_STEP: f64 = 0.1;
const ONE_FRAME: f64 = 1. / 60.;
/// How long a morph plays from one version to the other.
const MORPH: f64 = 1.6;

/// Runs before every frame. Says whether anything changed.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Some(report) = s.line.next() {
        report(s, tx);
        changed = true;
    }
    if s.scheme != Some(s.look().dark) {
        s.scheme = Some(s.look().dark);
        tx.set_color_scheme(if s.look().dark { ColorScheme::Dark } else { ColorScheme::Light });
    }
    let gone = now - s.last_tick;
    (s.now, s.last_tick) = (now, now);
    let step = if gone > LONGEST_STEP { ONE_FRAME } else { gone };
    if gone > 0. {
        changed |= s.viewer.tick(step);
    }
    changed |= blink(s, now, tx) | morph(s, now, tx);
    let busy = s.viewer.camera.busy(s.time()) || s.busy.is_some();
    s.thumbs.shop.occupy(busy);
    if busy {
        const LOOK_AGAIN: Duration = Duration::from_millis(300);
        tx.wake_after(LOOK_AGAIN);
    }
    changed
}

fn blink(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !s.comparing() || s.look().mode != Mode::Blink {
        return false;
    }
    let each = s.look().blink_ms as f64 / 1000.;
    let turn = now - s.blink_at >= each;
    if turn {
        s.blink_at = now;
        s.viewer.blink_old = !s.viewer.blink_old;
    }
    tx.wake_after(Duration::from_secs_f64((s.blink_at + each - now).max(0.001)));
    turn
}

fn morph(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(start) = s.playing else { return false };
    // There and back, slow at both ends.
    let t = (now - start) / MORPH % 2.;
    let x = if t > 1. { 2. - t } else { t };
    let mut l = s.look().clone();
    l.blend = (x * x * (3. - 2. * x)) as f32;
    s.viewer.set_look(l);
    tx.wake_after(Duration::from_secs_f64(ONE_FRAME));
    true
}

impl State {
    /// Takes the picture that was asked for, once it is drawn.
    pub(crate) fn keep_picture(&mut self, what: Capture, [w, h]: [u32; 2], rgba: Vec<u8>, tx: &mut Tx) {
        if what == Capture::Copy {
            let Some(images) = &self.images else { return };
            let image = images.rgba(w, h, rgba);
            return tx.copy_image_then(&image, |s: &mut State, r, _| match r {
                Ok(()) => s.say("Picture copied"),
                Err(e) => s.complain(format!("The picture could not be copied: {e}")),
            });
        }
        let name = self.file.as_deref().map_or("model", facet_library::tree::name_of);
        let name = format!("{}.png", name.rsplit_once('.').map_or(name, |n| n.0));
        let pack = move || {
            let mut png = vec![];
            let encoder = image::codecs::png::PngEncoder::new(&mut png);
            image::ImageEncoder::write_image(encoder, &rgba, w, h, image::ExtendedColorType::Rgba8).map(|()| png)
        };
        self.work("picture", pack, move |s, r, tx| match r {
            Ok(png) => platform::save_picture(s, name, png, tx),
            Err(e) => s.complain(format!("The picture could not be saved: {e}")),
        });
    }
}
