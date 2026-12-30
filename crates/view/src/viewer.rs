//! What the view shows: the models, the comparison and the camera. It knows nothing of the graphics card.

use crate::camera::{Camera, HOME_AZ, HOME_EL, Lens, Place, Pose};
use crate::look::{Look, Mode, Section, Shade, color};
use facet_engine::diff::{Diff, Region};
use facet_engine::model::{FirstLook, Model, Up};
use facet_engine::scene::{PLAIN, Rgba, Scene};
use facet_engine::vec::{IDENTITY, M4, V3, add, apply, axis_angle, dist, dot, len, scale, sub, turn};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

/// Something with a surface to draw.
#[derive(Clone)]
pub enum Shape {
    Model(Arc<Model>),
    /// A big model that is not read to the end yet.
    Early(Arc<FirstLook>, Up),
}

impl Shape {
    pub fn up(&self) -> Up {
        match self {
            Shape::Model(m) => m.up,
            Shape::Early(_, up) => *up,
        }
    }
    pub fn bounds(&self) -> (V3, V3) {
        match self {
            Shape::Model(m) => (m.stats.min, m.stats.max),
            Shape::Early(l, _) => (l.min, l.max),
        }
    }
    pub fn soup(&self) -> &[f32] {
        match self {
            Shape::Model(m) => &m.soup,
            Shape::Early(l, _) => &l.soup,
        }
    }
    pub fn normals(&self) -> &[[i16; 4]] {
        match self {
            Shape::Model(m) => &m.normals,
            Shape::Early(l, _) => &l.normals,
        }
    }
    pub fn facets(&self) -> &[[i16; 4]] {
        match self {
            Shape::Model(m) => &m.facets,
            Shape::Early(l, _) => &l.normals,
        }
    }
    pub fn edges(&self) -> &[f32] {
        match self {
            Shape::Model(m) => &m.edges,
            Shape::Early(..) => &[],
        }
    }
    pub fn scene(&self) -> Option<&Scene> {
        match self {
            Shape::Model(m) => m.scene.as_ref(),
            Shape::Early(..) => None,
        }
    }
    pub fn model(&self) -> Option<&Arc<Model>> {
        match self {
            Shape::Model(m) => Some(m),
            Shape::Early(..) => None,
        }
    }
    /// Tells it from others for as long as it is here.
    pub(crate) fn id(&self) -> usize {
        match self {
            Shape::Model(m) => Arc::as_ptr(m) as usize,
            Shape::Early(l, _) => Arc::as_ptr(l) as usize,
        }
    }
}

/// What a model that comes into the view means for the camera.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    /// Shows the whole model from the usual side.
    Fresh,
    /// Another model, seen from where the camera is.
    Switched,
    /// The same model again, such as after its file changed.
    Again,
}

/// Which version a part of the view shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    /// The only one there is.
    One,
    Old,
    New,
    Mix,
}

/// One of the two pictures that are blended for Overlay, Morph and a faded unchanged part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    All,
    Old,
    New,
    Bare,
}

/// A part of the picture, as shares of its size from the top left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pane {
    /// What the camera fills.
    pub full: [f64; 4],
    /// The part of it that shows.
    pub shown: [f64; 4],
    pub which: Which,
}

/// How to draw the triangles of one part.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin {
    pub color: Rgba,
    pub xray: bool,
    /// Lies a little behind, to close the joints of what is in front.
    pub back: bool,
    /// A color over the changed part, and how much of it.
    pub tint: Option<(Rgba, f32)>,
    /// Triangles cut differently on an unchanged face look like the rest of that face.
    pub shared: bool,
    pub morph: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    /// The whole model in one color.
    Body,
    /// The whole model with the materials of its file.
    Original,
    /// The unchanged part.
    Same,
    Changed,
    /// The part that is gone.
    Ghost,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Draw {
    pub old: bool,
    pub surface: Surface,
    pub skin: Skin,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Strokes {
    Outline,
    /// Edges of the changed part; `fine` adds those that lie flat inside a surface.
    Changed {
        fine: bool,
    },
    Points,
    Travel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Line {
    pub old: bool,
    pub strokes: Strokes,
    pub color: Rgba,
    pub opacity: f32,
    pub width: f32,
    pub morph: f32,
    /// How strongly it shows through what is in front of it.
    pub behind: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heat {
    Off,
    Signed,
    Plain,
}

/// Everything that one part of the view shows.
#[derive(Clone, PartialEq, Debug)]
pub struct Shown {
    pub draws: Vec<Draw>,
    pub lines: Vec<Line>,
    pub heat: Heat,
    pub bare: bool,
    pub warp: f32,
}

const LINES_BEHIND: f32 = 0.2;
const POINTS_BEHIND: f32 = 0.22;
const CHANGED_WIDTH: f32 = 1.5;
const TRAVEL_WIDTH: f32 = 1.4;
const OVERLAY_TINT: f32 = 0.72;
/// Less of a layer than this cannot be seen.
const NO_SHARE: f32 = 0.002;

pub struct Hit {
    /// In the world, and in the model's own space.
    pub point: V3,
    pub local: V3,
    pub face: usize,
    pub model: Arc<Model>,
}

pub struct Viewer {
    pub camera: Camera,
    look: Look,
    now: Option<Shape>,
    old: Option<Shape>,
    diff: Option<Arc<Diff>>,
    /// Where the two versions meet when they are swiped, from 0 to 1.
    pub split: f64,
    pub blink_old: bool,
    pub hold_old: bool,
    /// What is on screen, in the world.
    pub min: V3,
    pub max: V3,
    /// From the model to the world, where Y is up.
    pub root: M4,
    /// The way up that someone chose for this model, instead of the usual one of its format.
    up: Option<Up>,
    /// Counts changes of what is shown, other than the camera's.
    pub version: u64,
}

impl Default for Viewer {
    fn default() -> Self {
        let mut v = Viewer {
            camera: Camera::default(),
            look: Look::default(),
            now: None,
            old: None,
            diff: None,
            split: 0.5,
            blink_old: false,
            hold_old: false,
            min: [-1.; 3],
            max: [1.; 3],
            root: IDENTITY,
            up: None,
            version: 0,
        };
        v.measure();
        v.frame(true);
        v
    }
}

impl Viewer {
    pub fn look(&self) -> &Look {
        &self.look
    }
    pub fn now(&self) -> Option<&Shape> {
        self.now.as_ref()
    }
    pub fn old(&self) -> Option<&Shape> {
        self.old.as_ref()
    }
    pub fn diff(&self) -> Option<&Arc<Diff>> {
        self.diff.as_ref()
    }
    pub fn center(&self) -> V3 {
        self.camera.home
    }
    pub fn radius(&self) -> f64 {
        self.camera.radius
    }

    pub fn set_look(&mut self, l: Look) {
        if self.look == l {
            return;
        }
        let c = &mut self.camera;
        (c.fov, c.ortho, c.inertia, c.pad_speed) = (l.fov as f64, l.ortho, l.inertia, l.pad_speed as f64);
        c.turn_keys.clone_from(&l.turn_keys);
        self.look = l;
        self.version += 1;
    }

    /// Shows a model. The first one is always shown whole.
    pub fn set_model(&mut self, shape: Option<Shape>, entry: Entry) {
        let entry = if self.now.is_none() { Entry::Fresh } else { entry };
        (self.old, self.diff) = (None, None);
        self.now = shape;
        if entry != Entry::Again {
            self.up = None;
        }
        self.stand();
        if entry == Entry::Fresh {
            self.frame(true);
        }
    }

    /// Which way of the model is up on screen.
    pub fn up(&self) -> Up {
        self.up.or(self.now.as_ref().map(Shape::up)).unwrap_or(Up::Y)
    }
    pub fn set_up(&mut self, up: Up) {
        self.up = Some(up);
        self.stand();
        self.frame(true);
    }
    fn stand(&mut self) {
        self.root = if self.up() == Up::Z { axis_angle([1., 0., 0.], -FRAC_PI_2) } else { IDENTITY };
        self.measure();
    }

    pub fn set_diff(&mut self, d: Option<(Arc<Model>, Arc<Diff>)>) {
        (self.old, self.diff) = d.map_or((None, None), |(old, d)| (Some(Shape::Model(old)), Some(d)));
        self.measure();
    }

    fn measure(&mut self) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for s in [&self.now, &self.old].into_iter().flatten() {
            let (a, b) = s.bounds();
            for i in 0..8 {
                let p = apply(&self.root, [0, 1, 2].map(|k| if i >> k & 1 == 1 { b[k] } else { a[k] }));
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        if !lo[0].is_finite() {
            (lo, hi) = ([-1.; 3], [1.; 3]);
        }
        (self.min, self.max) = (lo, hi);
        self.camera.home = scale(add(lo, hi), 0.5);
        self.camera.radius = (dist(lo, hi) / 2.).max(1e-6);
        self.version += 1;
    }

    // ---- What is where ----

    /// Side by side is one above the other where the picture is taller than wide.
    pub fn stacked(&self) -> bool {
        self.camera.size[1] > self.camera.size[0]
    }

    pub fn panes(&self) -> Vec<Pane> {
        const WHOLE: [f64; 4] = [0., 0., 1., 1.];
        let one = |which| vec![Pane { full: WHOLE, shown: WHOLE, which }];
        if self.diff.is_none() {
            return one(Which::One);
        }
        if self.hold_old {
            return one(Which::Old);
        }
        let two = |a: [f64; 4], b: [f64; 4], full: Option<[f64; 4]>| {
            vec![Pane { full: full.unwrap_or(a), shown: a, which: Which::Old }, Pane { full: full.unwrap_or(b), shown: b, which: Which::New }]
        };
        match self.look.mode {
            Mode::Swipe => two([0., 0., self.split, 1.], [self.split, 0., 1. - self.split, 1.], Some(WHOLE)),
            Mode::Side if self.stacked() => two([0., 0., 1., 0.5], [0., 0.5, 1., 0.5], None),
            Mode::Side => two([0., 0., 0.5, 1.], [0.5, 0., 0.5, 1.], None),
            Mode::Blink => one(if self.blink_old { Which::Old } else { Which::New }),
            _ => one(Which::Mix),
        }
    }

    /// Did the mesh keep its structure, so that its vertices can be seen moving? Stray pairs would make spikes.
    fn flows(&self) -> bool {
        self.diff.as_ref().is_some_and(|d| d.counts.f_moved > 4 * (d.counts.f_added + d.counts.f_removed))
    }

    /// The pictures to blend for one pane, with their share. Blending finished pictures needs no random pattern, so there
    /// is no grain, moving or still.
    pub fn layers(&self, which: Which) -> Vec<(Layer, f32)> {
        let l = &self.look;
        if which != Which::Mix {
            return vec![(Layer::All, 1.)];
        }
        let list = match l.mode {
            Mode::Overlay => [(Layer::Old, 1. - l.blend), (Layer::New, l.blend)],
            Mode::Morph if !self.flows() => [(Layer::Old, 1. - l.blend), (Layer::New, l.blend)],
            Mode::Morph => [(Layer::Bare, 0.), (Layer::All, 1.)],
            _ => [(Layer::Bare, 1. - l.fade), (Layer::All, l.fade)],
        };
        list.into_iter().filter(|x| x.1 > NO_SHARE).collect()
    }

    /// Decides what one pane shows.
    pub fn compose(&self, which: Which, layer: Layer) -> Shown {
        let l = &self.look;
        let (orig, xray) = (l.shade == Shade::Original, l.shade == Shade::Xray);
        let mut out = Shown { draws: vec![], lines: vec![], heat: Heat::Off, bare: false, warp: 1. };
        let skin = |old: bool| Skin { color: l.color, xray, back: false, tint: None, shared: false, morph: if old { 0. } else { 1. } };
        let has_scene = |s: Option<&Shape>| s.is_some_and(|s| s.scene().is_some());
        let outline = |old| Line {
            old,
            strokes: Strokes::Outline,
            color: color(if !xray {
                "#0b0d10"
            } else if l.dark {
                "#d6dbe4"
            } else {
                "#333a44"
            }),
            opacity: if xray { 0.5 } else { 0.8 },
            width: l.edge_width,
            morph: 1.,
            behind: 0.,
        };
        let (Some(_), true) = (&self.diff, which != Which::One) else {
            if self.now.is_some() {
                out.draws.push(Draw { old: false, surface: if orig && has_scene(self.now()) { Surface::Original } else { Surface::Body }, skin: skin(false) });
                out.lines.extend(l.edges.then(|| outline(false)));
            }
            return out;
        };
        let mix = which == Which::Mix;
        out.heat = match l.mode {
            Mode::Heat if l.heat_signed => Heat::Signed,
            Mode::Heat => Heat::Plain,
            _ => Heat::Off,
        };
        out.bare = layer == Layer::Bare && !l.topo;
        let morph = if mix && l.mode == Mode::Morph && self.flows() { l.blend } else { 1. };
        out.warp = if mix && matches!(l.mode, Mode::Changes | Mode::Heat) { l.exaggerate } else { 1. };
        let in_place = out.warp == 1. && morph == 1.;
        let sees_old = which == Which::Old || layer == Layer::Old;
        // Outline of the whole model; the changed places have their own edges on top.
        out.lines.extend((l.edges && in_place).then(|| outline(sees_old)));
        let use_scene = orig && !mix && has_scene(if which == Which::Old { self.old() } else { self.now() });
        if use_scene {
            let old = which == Which::Old;
            out.draws.push(Draw { old, surface: Surface::Original, skin: skin(old) });
        }
        for old in [true, false] {
            if mix || (which == Which::Old) == old {
                self.compose_side(&mut out, old, mix, layer, morph, use_scene, skin(old));
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn compose_side(&self, out: &mut Shown, old: bool, mix: bool, layer: Layer, morph: f32, use_scene: bool, skin: Skin) {
        let l = &self.look;
        let mode = l.mode;
        let in_place = out.warp == 1. && morph == 1.;
        if !use_scene {
            if (!mix || !old) && layer != Layer::Bare {
                // The changed part is cut finer than its neighbours, and rounding leaves pinholes along the joint.
                // The whole model just behind it closes them, as long as nothing is moved away from its place.
                let under = !skin.xray && in_place && layer != Layer::Old;
                let draw = if under { Draw { old, surface: Surface::Body, skin: Skin { back: true, ..skin } } } else { Draw { old, surface: Surface::Same, skin } };
                out.draws.push(draw);
            }
            if !mix || (layer == Layer::Old) == old {
                let colors = l.palette.colors();
                let tint = (mix && mode == Mode::Overlay).then(|| (color(if old { colors.del } else { colors.add }), OVERLAY_TINT));
                let morph = match (old, mix && mode == Mode::Morph && self.flows()) {
                    (true, true) => l.blend,
                    (true, false) => 0.,
                    (false, _) => morph,
                };
                out.draws.push(Draw { old, surface: Surface::Changed, skin: Skin { tint, morph, shared: mix && matches!(mode, Mode::Morph | Mode::Overlay), ..skin } });
            }
            if mix && old && mode == Mode::Changes && l.ghost && out.warp == 1. {
                out.draws.push(Draw { old, surface: Surface::Ghost, skin: Skin { xray: false, ..skin } });
            }
        }
        let lines = mode != Mode::Blink && !(mix && mode == Mode::Morph) && mode != Mode::Overlay && (!old || !mix || (mode == Mode::Changes && l.ghost && out.warp == 1.));
        let behind = |k: f32| if l.xray_changes { k } else { 0. };
        let line = |strokes, width, k| Line { old, strokes, color: PLAIN, opacity: 1., width, morph: if old { 0. } else { morph }, behind: behind(k) };
        let travel = mix && !old && l.travel && matches!(mode, Mode::Changes | Mode::Heat | Mode::Morph);
        out.lines.extend((lines && l.diff_edges).then(|| line(Strokes::Changed { fine: l.diff_points || l.topo }, CHANGED_WIDTH, LINES_BEHIND)));
        out.lines.extend((lines && l.diff_points && !(old && mix)).then(|| line(Strokes::Points, 0., POINTS_BEHIND)));
        out.lines.extend(travel.then(|| line(Strokes::Travel, TRAVEL_WIDTH, LINES_BEHIND)));
    }

    /// The plane that cuts the model, in the world: what it keeps is where `x·n + w` is above zero.
    pub fn section(&self) -> Option<(V3, f64)> {
        let l = &self.look;
        let axis = match l.section {
            Section::Off => return None,
            Section::X => [1., 0., 0.],
            Section::Y => [0., 1., 0.],
            Section::Z => [0., 0., 1.],
        };
        let n = turn(&self.root, axis);
        let (a, b) = (dot(n, self.min), dot(n, self.max));
        let at = a.min(b) + (a - b).abs() * l.section_at as f64;
        Some(if l.section_flip { (n, -at) } else { (scale(n, -1.), at) })
    }

    // ---- Camera and picking ----

    /// The part of the view that shows the picture under a point: all of it, or one half when side by side.
    pub fn place_at(&self, x: f64, y: f64) -> Place {
        let [w, h] = self.camera.size;
        let inside = |p: &&Pane| (p.shown[0] * w..(p.shown[0] + p.shown[2]) * w).contains(&x) && (p.shown[1] * h..(p.shown[1] + p.shown[3]) * h).contains(&y);
        let panes = self.panes();
        let [px, py, pw, ph] = panes.iter().find(inside).unwrap_or(&panes[0]).full;
        Place { x: px * w, y: py * h, w: pw * w, h: ph * h }
    }

    /// Moves on by `dt` seconds. Says whether the camera moved.
    pub fn tick(&mut self, dt: f64) -> bool {
        let [x, y] = self.camera.mouse.unwrap_or_default();
        self.camera.tick(dt, self.place_at(x, y))
    }

    fn aspect(&self) -> f64 {
        let [w, h] = self.camera.size;
        let half = match (self.diff.is_some() && self.look.mode == Mode::Side, self.stacked()) {
            (false, _) => 1.,
            (true, true) => 2.,
            (true, false) => 0.5,
        };
        w.max(1.) / h.max(1.) * half
    }

    /// Shows the whole model, from the usual side when `instant`.
    pub fn frame(&mut self, instant: bool) {
        let Pose { az, el, .. } = self.camera.pose;
        let (az, el) = if instant { (HOME_AZ, HOME_EL) } else { (az, el) };
        self.frame_from(az, el, instant);
    }
    pub fn frame_from(&mut self, az: f64, el: f64, instant: bool) {
        let c = &self.camera;
        let to = Pose { target: c.home, dist: c.fit_dist(c.radius, self.aspect()), az, el };
        self.camera.go(to, instant);
    }

    /// Flies to a place on the model and looks at it from its outer side.
    pub fn focus(&mut self, r: &Region) {
        /// Room around the place, and the closest it goes, compared with the model.
        const ROOM: f64 = 1.9;
        const CLOSEST: f64 = 0.035;
        let c = &self.camera;
        let out = sub(apply(&self.root, r.peak), c.home);
        let fit = |r| c.fit_dist(r, self.aspect());
        let mut to = Pose { target: apply(&self.root, r.center), dist: fit((r.radius * ROOM).max(c.radius * CLOSEST)).min(fit(c.radius)), ..c.pose };
        if len(out) > c.radius * 0.08 {
            let out = scale(out, 1. / len(out));
            // Only turn when the place faces away; keeping the angle keeps the person oriented.
            if dot(out, c.dir()) < 0.35 {
                (to.az, to.el) = (out[0].atan2(out[2]) + 0.35, (out[1].asin() + 0.25).clamp(-0.9, 1.1));
            }
        }
        self.camera.go(to, false);
    }

    /// The camera of the part of the view under a point.
    fn lens_at(&self, x: f64, y: f64) -> (Lens, Place) {
        let p = self.place_at(x, y);
        (self.camera.lens(p.w / p.h), p)
    }

    /// Where a place in the world is on the screen, in points, if it is in front of the camera.
    pub fn project(&self, p: V3) -> Option<[f64; 2]> {
        let [w, h] = self.camera.size;
        let [x, y] = self.camera.lens(w / h).project(p)?;
        Some([(x + 1.) / 2. * w, (1. - y) / 2. * h])
    }

    /// Like `project`, in the half that shows the new version when side by side.
    pub fn project_now(&self, p: V3) -> Option<[f64; 2]> {
        let [w, h] = self.camera.size;
        let [px, py, pw, ph] = self.panes().last()?.full;
        let [x, y] = self.camera.lens(w * pw / (h * ph)).project(p)?;
        Some([(px + (x + 1.) / 2. * pw) * w, (py + (1. - y) / 2. * ph) * h])
    }

    /// The version that shows at a point.
    fn shape_at(&self, x: f64, y: f64) -> Option<&Shape> {
        let [w, h] = self.camera.size;
        let inside = |p: &&Pane| x / w >= p.shown[0] && y / h >= p.shown[1];
        let old = self.panes().iter().rfind(inside).is_some_and(|p| p.which == Which::Old);
        if old { self.old() } else { self.now() }
    }

    /// The place on the model under a point of the screen.
    pub fn hit(&self, x: f64, y: f64) -> Option<Hit> {
        let model = self.shape_at(x, y)?.model()?;
        let (lens, p) = self.lens_at(x, y);
        let (from, dir) = lens.ray((x - p.x) / p.w * 2. - 1., 1. - (y - p.y) / p.h * 2.);
        let back = facet_engine::vec::invert(&self.root)?;
        let (from, dir) = (apply(&back, from), turn(&back, dir));
        // What the section cut away is not there, so the ray starts where the rest begins.
        let (mut start, mut end) = (0., f64::INFINITY);
        if let Some((n, w)) = self.section() {
            let n = turn(&back, n);
            let (d, slope) = (dot(n, from) + w, dot(n, dir));
            let meets = -d / slope;
            match (d > 0., slope > 0.) {
                (true, true) => {}
                (true, false) => end = meets,
                (false, true) => start = meets,
                (false, false) => return None,
            }
        }
        let from = add(from, scale(dir, start));
        let (t, face) = model.tree().bvh.ray(&model.topo, from, dir, end - start)?;
        let local = add(from, scale(dir, t));
        Some(Hit { point: apply(&self.root, local), local, face, model: model.clone() })
    }

    /// Is anything solid in front of this place in the world?
    pub fn occluded(&self, p: V3) -> bool {
        /// How much closer something must be, compared with the model: the place lies on a surface itself.
        const BEFORE: f64 = 0.012;
        let (Some(m), Some(back)) = (self.now().and_then(Shape::model), facet_engine::vec::invert(&self.root)) else { return false };
        let c = &self.camera;
        let from = if c.ortho { add(p, scale(c.dir(), c.radius * 6.)) } else { add(c.pose.target, scale(c.dir(), c.pose.dist)) };
        let way = sub(p, from);
        let far = len(way);
        m.tree().bvh.ray(&m.topo, apply(&back, from), turn(&back, scale(way, 1. / far)), far - c.radius * BEFORE).is_some()
    }
}
