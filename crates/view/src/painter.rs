//! Draws the small pictures of versions.

use crate::camera::{Camera, HOME_AZ, HOME_EL, Lens, look, orthographic};
use crate::gpu::{Kit, Shot, Stage, read_pixels};
use crate::look::Look;
use crate::viewer::{Entry, Shape, Viewer};
use facet_engine::diff::Diff;
use facet_engine::model::Model;
use facet_engine::vec::*;
use rune_gpu as wgpu;
use std::sync::Arc;

pub const WIDTH: u32 = 560;
pub const HEIGHT: u32 = 350;
/// Samples per pixel that the pictures are drawn with.
pub const SAMPLES: u32 = 4;
/// The share of the picture that the model may fill.
const FILL: f64 = 0.92;
/// Corners to look at when placing the camera.
const FRAME_POINTS: usize = 20_000;
const EXPOSURE: f32 = 1.05;
/// Room for markers on dense meshes, in pixels.
const DENSE_ROOM: f64 = 2.;

/// What a version changed.
pub struct Changed {
    pub old: Arc<Model>,
    pub diff: Arc<Diff>,
    pub tol: f64,
}

pub struct Painter {
    stage: Stage,
}

impl Painter {
    pub fn new(device: &wgpu::Device, kit: Arc<Kit>) -> Self {
        Painter { stage: Stage::new(device, kit) }
    }

    /// The new version with its changes and a ghost of what was removed, as red, green, blue and alpha on nothing.
    pub fn paint(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, model: &Arc<Model>, change: Option<Changed>, smooth: bool) -> Option<Vec<u8>> {
        let mut v = Viewer::default();
        v.set_model(Some(Shape::Model(model.clone())), Entry::Fresh);
        let lens = lens(&v, model);
        let mut l = Look { grid: false, smooth, exposure: EXPOSURE, samples: 1, ..Look::default() };
        if let Some(c) = &change {
            (l.tol, l.range) = (c.tol, c.diff.max_dev.max(c.tol * 2.));
        }
        v.set_look(l);
        v.set_diff(change.map(|c| (c.old, c.diff)));
        let shot = Shot { clear: true, lens: Some(lens), room: DENSE_ROOM, ..Shot::new(WIDTH, HEIGHT, 1.) };
        let picture = self.stage.save(device, queue, &v, &shot, 1)?;
        read_pixels(device, queue, &picture)
    }
}

/// The view that every picture has: from the side a model is first shown from, without perspective, with the model filling it.
fn lens(v: &Viewer, m: &Model) -> Lens {
    /// How far the eye is and how far it sees, compared with the model.
    const AWAY: f64 = 3.;
    const DEPTH: f64 = 6.;
    let mut c = Camera::default();
    (c.pose.az, c.pose.el) = (HOME_AZ, HOME_EL);
    let ([right, above], from) = (c.basis(), c.dir());
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let step = (m.soup.len() / 3 / FRAME_POINTS).max(1);
    for p in m.soup.chunks_exact(3).step_by(step) {
        let p = sub(apply(&v.root, [p[0] as f64, p[1] as f64, p[2] as f64]), v.center());
        for (k, x) in [dot(p, right), dot(p, above)].into_iter().enumerate() {
            (lo[k], hi[k]) = (lo[k].min(x), hi[k].max(x));
        }
    }
    let radius = v.radius();
    let aspect = WIDTH as f64 / HEIGHT as f64;
    let half = [0, 1].map(|k| (hi[k] - lo[k]) / 2.);
    let height = half[1].max(half[0] / aspect).max(radius / 100.) / FILL;
    let mid = add(scale(right, (lo[0] + hi[0]) / 2.), scale(above, (lo[1] + hi[1]) / 2.));
    let eye = add(add(v.center(), mid), scale(from, radius * AWAY));
    Lens { view: look(eye, right, above, from), proj: orthographic(height * aspect, height, 0., radius * DEPTH), eye, ortho: true }
}
