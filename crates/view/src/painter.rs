//! Draws the small pictures of versions.

use crate::camera::{Lens, look, perspective};
use crate::gpu::{Kit, Shot, Stage, read_pixels};
use crate::look::Look;
use crate::viewer::{Shape, Viewer};
use facet_engine::diff::{Change, Diff, Region};
use facet_engine::model::Model;
use facet_engine::vec::*;
use rune_gpu as wgpu;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

pub const WIDTH: u32 = 560;
pub const HEIGHT: u32 = 350;
/// Samples per pixel that the pictures are drawn with.
pub const SAMPLES: u32 = 4;
const FOV: f64 = 26.;
const TURN: f64 = 0.72;
const RISE: f64 = 0.5;
const FROM_BELOW: f64 = -0.35;
/// The share of the picture that the model may fill.
const FILL: f64 = 0.92;
/// Corners to look at when placing the camera.
const FRAME_POINTS: usize = 20_000;
const OUTLINE: f32 = 0.8;
const EXPOSURE: f32 = 1.05;
/// Room for markers on dense meshes, in pixels.
const DENSE_ROOM: f64 = 2.;

/// What a version changed.
pub struct Changed<'a> {
    pub old: Arc<Model>,
    pub diff: Arc<Diff>,
    /// Where the largest change is.
    pub place: Option<&'a Region>,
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
        v.set_model(Some(Shape::Model(model.clone())), false);
        let place = change.as_ref().and_then(|c| c.place);
        let lens = lens(&v, model, place);
        let mut l = Look { grid: false, smooth, exposure: EXPOSURE, samples: 1, ..Look::default() };
        if let Some(c) = &change {
            (l.tol, l.range) = (c.tol, c.diff.max_dev.max(c.tol * 2.));
        }
        v.set_look(l);
        v.set_diff(change.map(|c| (c.old, c.diff)));
        let shot = Shot { clear: true, lens: Some(lens), outline: OUTLINE, room: DENSE_ROOM, ..Shot::new(WIDTH, HEIGHT, 1.) };
        let picture = self.stage.save(device, queue, &v, &shot, 1)?;
        read_pixels(device, queue, &picture)
    }
}

/// A view from above, turned to the side of the largest change.
fn lens(v: &Viewer, m: &Model, place: Option<&Region>) -> Lens {
    let (radius, mut center) = (v.radius(), v.center());
    let (mut turn, mut rise) = (TURN, RISE);
    if let Some(r) = place {
        let p = sub(apply(&v.root, r.center), center);
        if p[0].hypot(p[2]) > radius * 0.2 {
            turn = ((p[0].atan2(p[2]) - TURN) / FRAC_PI_2).round() * FRAC_PI_2 + TURN;
        }
        if p[1] < -radius * 0.3 && r.kind == Change::Added {
            rise = FROM_BELOW;
        }
    }
    let from = [turn.sin() * rise.cos(), rise.sin(), turn.cos() * rise.cos()];
    let right = [turn.cos(), 0., -turn.sin()];
    let above = cross(from, right);
    let slope = (FOV / 2.).to_radians().tan();
    let aspect = WIDTH as f64 / HEIGHT as f64;
    let away = fill(m, v, &mut center, [right, above, from], slope * FILL, aspect);
    let eye = add(center, scale(from, away));
    let proj = perspective(slope, aspect, (away - radius * 1.5).max(away / 100.), away + radius * 1.5);
    Lens { view: look(eye, right, above, from), proj, eye, ortho: false }
}

/// Moves `center` so that the model is in the middle of the picture, and returns how far away it fills it.
fn fill(m: &Model, v: &Viewer, center: &mut V3, axes: [V3; 3], slope: f64, aspect: f64) -> f64 {
    /// What is near looks larger, so moving changes the size a little; a few rounds settle it.
    const ROUNDS: usize = 5;
    let step = (m.soup.len() / 3 / FRAME_POINTS).max(1);
    let seen: Vec<V3> =
        m.soup.chunks_exact(3).step_by(step).map(|p| sub(apply(&v.root, [p[0] as f64, p[1] as f64, p[2] as f64]), *center)).map(|p| axes.map(|a| dot(p, a))).collect();
    let radius = v.radius();
    let (mut away, mut mid) = (radius / slope, [0.; 2]);
    for _ in 0..ROUNDS {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &seen {
            let d = (away - p[2]).max(away / 100.);
            for k in 0..2 {
                let x = (p[k] - mid[k]) / d;
                (lo[k], hi[k]) = (lo[k].min(x), hi[k].max(x));
            }
        }
        for k in 0..2 {
            mid[k] += (lo[k] + hi[k]) / 2. * away;
        }
        away = (away * ((hi[0] - lo[0]) / 2. / (slope * aspect)).max((hi[1] - lo[1]) / 2. / slope)).max(radius / 100.);
    }
    *center = add(*center, add(scale(axes[0], mid[0]), scale(axes[1], mid[1])));
    away
}
