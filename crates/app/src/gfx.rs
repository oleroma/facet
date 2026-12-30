//! Draws the 3D view into its place in the window.

use crate::launch::{Built, Early, make};
use crate::state::{Capture, Line, State};
use crate::thumbs::Shop;
use facet_view::gpu::{Blit, Kit, SAVED_SAMPLES, Shot, Spot, Stage, most_samples, read_pixels};
use rune::compose::{Compositor, DeviceKey, Frame, GpuHandle};
use std::sync::Arc;

/// The mark of the part of the window that shows the model.
pub const SLOT: u32 = 1;
/// A saved picture has this many times the pixels of the window along each side.
const SAVED_SCALE: f32 = 2.;
const LARGEST: f32 = 8192.;

/// Everything that lives on one graphics card.
struct Studio {
    stage: Stage,
    blit: Blit,
}

pub struct Gfx {
    line: Line,
    early: Early,
    /// Who makes the previews, known from the first frame on.
    shop: Option<Arc<Shop>>,
    /// What the last kit was made for: the card and the samples of a pixel.
    made_for: Option<(DeviceKey, u32)>,
    /// Where the thread that makes the kit leaves it.
    built: Built,
    studio: Option<Studio>,
    running: bool,
    told: (u32, u32),
    captured: u64,
    /// Whether the first picture of a model was drawn.
    seen: bool,
}

impl Gfx {
    pub fn new(line: Line, early: Early) -> Self {
        Gfx { line, early, shop: None, made_for: None, built: Arc::default(), studio: None, running: false, told: (0, 0), captured: 0, seen: false }
    }

    /// Has the shaders for this card and this antialiasing made, unless that began before there was a window.
    fn build(&mut self, f: &Frame<'_, State>) {
        let shop = self.shop.insert(f.rt.state.thumbs.shop.clone()).clone();
        let key = f.device_key();
        let samples = most_samples(f.adapter(), f.rt.state.look().msaa);
        if self.made_for == Some((key, samples)) {
            return;
        }
        if self.made_for.is_none_or(|m| m.0 != key) {
            self.studio = None;
            shop.open(None);
        }
        self.made_for = Some((key, samples));
        // A new place, so a thread that still works for another card leaves its kit where nobody looks.
        self.built = Arc::default();
        if let Some(built) = self.early.take(f.device, samples) {
            self.built = built;
            return;
        }
        match f.gpu_handle() {
            Some(gpu) if !rune::is_headless() => {
                let cache = f.pipeline_cache();
                make(self.built.clone(), &self.line, move || gpu.with(|device, _| Kit::new(device, samples, cache.as_ref())));
            }
            _ => *self.built.lock().unwrap() = Some(Arc::new(Kit::new(f.device, samples, None))),
        }
    }

    fn capture(&mut self, f: &Frame<'_, State>, size: [f32; 2], pixel: f32) {
        let s = &f.rt.state;
        let (Some((id, what)), Some(studio)) = (s.capture, &mut self.studio) else { return };
        if id == self.captured {
            return;
        }
        self.captured = id;
        let scale = if what == Capture::Save { SAVED_SCALE } else { 1. };
        let scale = scale.min(LARGEST / size[0].max(size[1]));
        let [w, h] = size.map(|x| (x * scale).round().max(1.) as u32);
        let shot = Shot::new(w, h, pixel * scale);
        let Some(texture) = studio.stage.save(f.device, f.queue, &s.viewer, &shot, SAVED_SAMPLES) else { return };
        let line = self.line.clone();
        let read = move |gpu: GpuHandle| {
            let rgba = gpu.with(|device, queue| read_pixels(device, queue, &texture)).flatten();
            line.tell(move |s, tx| match rgba {
                Some(rgba) => s.keep_picture(what, [w, h], rgba, tx),
                None => s.complain("The picture could not be drawn"),
            });
        };
        if let Some(gpu) = f.gpu_handle() {
            std::thread::Builder::new().name("picture".into()).spawn(move || read(gpu)).expect("a thread can start");
        }
    }
}

impl Compositor<State> for Gfx {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        self.build(f);
        let built = self.built.lock().unwrap().take();
        if let Some(kit) = built {
            if let (Some(shop), Some(gpu), false) = (&self.shop, f.gpu_handle(), rune::is_headless()) {
                shop.open(Some((gpu, kit.clone())));
            }
            self.studio = Some(Studio { stage: Stage::new(f.device, kit), blit: Blit::new(f.device) });
        }
        let rect = f.effect_slot(SLOT).map(|s| (s.rect, s.scale));
        let (Some(studio), Some(([_, _, w, h], scale))) = (&mut self.studio, rect) else {
            self.running = false;
            return f.draw_ui();
        };
        let size = [w, h];
        let shot = Shot::new(size[0].round() as u32, size[1].round() as u32, scale);
        let shown = studio.stage.next(f.device, f.queue, f.encoder, &f.rt.state.viewer, &shot, f.dt);
        self.running = studio.stage.busy() || f.rt.state.viewer.camera.moving() || f.rt.state.playing.is_some();
        if let Some(picture) = studio.stage.picture() {
            studio.blit.show(f.device, &studio.stage.kit, picture);
            if !self.seen && f.rt.state.viewer.now().is_some() {
                self.seen = true;
                let age = f.rt.state.launch.age().filter(|_| f.rt.state.launch.with_model);
                self.line.tell(move |s, _| s.launch.model = age);
            }
        }
        // Every fourth is often enough for the little pie that shows the progress.
        let told = (shown.samples, shown.of);
        if told != self.told && (shown.samples == shown.of || shown.samples % 4 == 1) {
            self.told = told;
            self.line.tell(move |s, _| s.samples = told);
        }
        self.capture(f, size, scale);
        let Some(studio) = &mut self.studio else { return };
        let (device, queue, clear) = (f.device, f.queue, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark != SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            let spot =
                Spot { rect: [x - site.origin[0], y - site.origin[1], w, h], window: [site.size[0] as f32, site.size[1] as f32], encoded: site.srgb_blend, opacity: site.opacity };
            studio.blit.draw(device, queue, &studio.stage.kit, pass, site.format, &spot);
        });
    }

    fn release_gpu(&mut self) {
        self.studio = None;
        self.made_for = None;
        self.built = Arc::default();
        if let Some(shop) = &self.shop {
            shop.open(None);
        }
    }

    fn animating(&self) -> bool {
        self.running
    }
}
