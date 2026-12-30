//! Draws a view: the surfaces, then the lines over them, and then the average of several such pictures once the view is
//! still.

use super::kit::{COLOR, CORNERS, DEPTH, DEPTH_COPY, EXACT, Kit, SCREEN};
use super::model::{Body, Part, Rich, vertices};
use super::room::RoomLight;
use super::uniform::*;
use crate::camera::{Lens, Pose, look, orthographic};
use crate::look::{Look, Room, Shade, Tone, color};
use crate::viewer::{Draw, Heat, Layer, Line, Pane, Shape, Shown, Strokes, Surface, Viewer, Which};
use bytemuck::Zeroable;
use facet_engine::diff::Diff;
use facet_engine::scene::Rgba;
use facet_engine::vec::*;
use rune_gpu as wgpu;
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;

/// How long the camera must rest before the view counts as still, in seconds.
const SETTLE: f64 = 0.12;
/// Pictures that a saved one is averaged from.
pub const SAVED_SAMPLES: u32 = 32;
const SHADOW_SIZE: u32 = 2048;
/// No limit to the room for markers.
const ROOMY: f64 = 1e6;
/// Exponent of the curve from the size of a change to the strength of its color.
const CURVE: f32 = 0.45;
const KEY: V3 = [-0.55, 1.15, 0.75];
const KEY_POWER: f32 = 1.7;
const ROOM_POWER: f32 = 0.62;
const AMBIENT: f32 = 0.12;
const BODY_ROUGHNESS: f32 = 0.52;
const BODY_METALNESS: f32 = 0.02;
const POINT_SIZE: f32 = 4.;
const CHANGED_GROWS: f32 = 2.2;
const TRAVEL_GROWS: f32 = 2.;
const INK: &str = "#0b0d10";

/// Nothing at all.
pub const NONE: wgpu::Color = wgpu::Color::TRANSPARENT;

/// Left, top, width and height in pixels.
type Rect = [u32; 4];

/// Starts a pass over a target that it first fills with a color, or over a depth picture alone.
pub fn pass<'e>(encoder: &'e mut wgpu::CommandEncoder, label: &str, target: Option<(&wgpu::TextureView, wgpu::Color)>, depth: Option<&wgpu::TextureView>) -> wgpu::RenderPass<'e> {
    let color = target.map(|(view, c)| wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(c), store: wgpu::StoreOp::Store },
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: if color.is_some() { std::slice::from_ref(&color) } else { &[] },
        depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

/// What of a picture depends on where it goes.
#[derive(Clone, Copy)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    /// Pixels per point: how wide a line of width 1 is.
    pub pixel: f32,
    /// Leaves out the backdrop.
    pub clear: bool,
    /// Looks from here instead of from the camera of the viewer.
    pub lens: Option<Lens>,
    /// How strong the outline is, compared with how it usually is.
    pub outline: f32,
    /// The most room for markers on dense meshes, in pixels.
    pub room: f64,
}

impl Shot {
    pub fn new(width: u32, height: u32, pixel: f32) -> Self {
        Shot { width, height, pixel, clear: false, lens: None, outline: 1., room: ROOMY }
    }
}

fn target(device: &wgpu::Device, label: &str, [width, height]: [u32; 2], format: wgpu::TextureFormat, samples: u32) -> wgpu::Texture {
    let read = if samples > 1 && format != DEPTH { wgpu::TextureUsages::empty() } else { wgpu::TextureUsages::TEXTURE_BINDING };
    let copy = if format == SCREEN { wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::empty() };
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | read | copy,
        view_formats: &[],
    })
}
fn seen(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&Default::default())
}

/// The pictures that the surfaces need on their way to the screen.
struct Targets {
    size: [u32; 2],
    exact: bool,
    many: Option<wgpu::TextureView>,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    depth_copy: wgpu::TextureView,
    corners: Option<wgpu::TextureView>,
    /// The average so far, and room for the next.
    sums: Option<[wgpu::TextureView; 2]>,
}

impl Targets {
    fn new(device: &wgpu::Device, size: [u32; 2], samples: u32, exact: bool) -> Self {
        let make = |label, format, samples| seen(&target(device, label, size, format, samples));
        Targets {
            size,
            exact,
            many: (samples > 1).then(|| make("samples", COLOR, samples)),
            color: make("surfaces", COLOR, 1),
            depth: make("depth", DEPTH, samples),
            depth_copy: make("depth copy", DEPTH_COPY, 1),
            corners: None,
            sums: None,
        }
    }
}

/// A picture in the making, which gets better with every sample.
#[derive(Default)]
struct Canvas {
    now: Option<Targets>,
    /// Those of the size before, because moving and resting may use different ones.
    spare: Option<Targets>,
    lines: Vec<wgpu::Texture>,
    shares: [f32; 2],
    done: Option<wgpu::Texture>,
    samples: u32,
    /// The last picture was not kept to refine it.
    direct: bool,
}

impl Canvas {
    fn targets(&mut self, device: &wgpu::Device, size: [u32; 2], samples: u32, exact: bool) {
        let fits = |t: &Option<Targets>| t.as_ref().is_some_and(|t| t.size == size && t.exact == exact);
        if fits(&self.now) {
            return;
        }
        self.samples = 0;
        std::mem::swap(&mut self.now, &mut self.spare);
        if !fits(&self.now) {
            self.now = Some(Targets::new(device, size, samples, exact));
        }
    }
    fn ready(t: &Option<wgpu::Texture>, size: [u32; 2]) -> bool {
        t.as_ref().is_some_and(|t| [t.width(), t.height()] == size)
    }
}

/// Models and comparisons that are on the graphics card.
#[derive(Default)]
struct Store {
    bodies: HashMap<usize, (Shape, Body)>,
    diff: Option<(Arc<Diff>, [Part; 2])>,
}

impl Store {
    fn sync(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, kit: &Kit, v: &Viewer) {
        let shapes = [v.old(), v.now()];
        self.bodies.retain(|id, _| shapes.iter().flatten().any(|s| s.id() == *id));
        for s in shapes.into_iter().flatten() {
            let (_, body) = self.bodies.entry(s.id()).or_insert_with(|| (s.clone(), Body::new(device, s)));
            if let (Shade::Original, None, Some(m), Some(scene)) = (v.look().shade, &body.rich, s.model(), s.scene()) {
                body.rich = Some(Rich::new(device, queue, kit, scene, &m.flat.index));
            }
        }
        if !matches!((&self.diff, v.diff()), (Some((a, _)), Some(b)) if Arc::ptr_eq(a, b)) {
            self.diff = v.diff().map(|d| (d.clone(), [Part::new(device, &d.a), Part::new(device, &d.b)]));
        }
    }
    fn body(&self, v: &Viewer, old: bool) -> Option<&Body> {
        let s = if old { v.old() } else { v.now() }?;
        self.bodies.get(&s.id()).map(|b| &b.1)
    }
    fn part(&self, old: bool) -> Option<&Part> {
        self.diff.as_ref().map(|d| &d.1[!old as usize])
    }
}

/// How fast this computer draws, and whether the view moves.
struct Pace {
    /// Seconds since the camera last moved.
    rested: f64,
    /// Smoothed seconds between pictures.
    each: f64,
    running: bool,
    /// Resolution while moving, compared with a still picture. Lowered only on computers that need it.
    cheap: f32,
    slow: f64,
}

impl Pace {
    const START: Pace = Pace { rested: 1., each: 0.016, running: false, cheap: 1., slow: 0. };

    fn moving(&self) -> bool {
        self.rested < SETTLE
    }

    fn step(&mut self, dt: f64, moved: bool) {
        /// Longer than this is a pause and not a slow picture.
        const PAUSE: f64 = 3.;
        const SLOW: f64 = 0.034;
        const TOO_SLOW: f64 = 6.;
        if self.running && dt < PAUSE {
            self.each += (dt - self.each) * 0.25;
        }
        // A single long frame means nothing; several in a row while moving do, sooner the longer they are.
        if self.moving() && self.running && self.cheap > 0.5 {
            self.slow = (self.slow + if dt > SLOW { (dt / SLOW).min(3.) } else { -1. }).max(0.);
            if self.slow >= TOO_SLOW {
                (self.cheap, self.slow) = (self.cheap - 0.25, 0.);
            }
        }
        self.rested = if moved { 0. } else { self.rested + dt };
    }

    fn wanted(&self, v: &Viewer) -> u32 {
        const BLINK_SAMPLES: u32 = 6;
        const VERY_SLOW: f64 = 0.08;
        const LONGEST: f64 = 2.;
        let l = v.look();
        let most = if v.diff().is_some() && l.mode == crate::Mode::Blink { l.samples.min(BLINK_SAMPLES) } else { l.samples };
        // On a slow graphics card, stop refining after about two seconds.
        if self.each > VERY_SLOW { most.min((LONGEST / self.each).ceil() as u32).max(1) } else { most.max(1) }
    }
}

/// Everything that makes a finished picture out of date when it changes.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    pose: Pose,
    size: [f64; 2],
    pixels: [u32; 2],
    pixel: f32,
    version: u64,
    split: f64,
    old: [bool; 2],
}

pub struct Picture {
    pub samples: u32,
    pub of: u32,
}

/// Draws one view, over and over.
pub struct Stage {
    pub kit: Arc<Kit>,
    store: Store,
    rooms: HashMap<Room, RoomLight>,
    main: Canvas,
    shadow: wgpu::TextureView,
    /// What the shadow picture shows, so that it is not drawn again while only the camera moves.
    shadow_of: Option<(u64, [bool; 2], Which, Layer, u32)>,
    bounds: Option<(u64, wgpu::Buffer)>,
    uniforms: Option<wgpu::Buffer>,
    nothing: wgpu::TextureView,
    /// Stands in for the shadow picture while that is drawn.
    no_shadow: wgpu::TextureView,
    pace: Pace,
    last: Option<Seen>,
}

/// One layer of one pane, with the places of its numbers in the arena.
struct Job {
    which: Which,
    full: Rect,
    shown: Rect,
    line_full: Rect,
    line_shown: Rect,
    frame: u32,
    line_frame: Option<u32>,
    shadow: Option<u32>,
    corners: Option<u32>,
    draws: Vec<(Draw, Vec<u32>)>,
    lines: Vec<(Line, u32)>,
    /// The box around the model.
    bounds: Option<u32>,
    grid: bool,
    ground: bool,
    /// For things without numbers of their own.
    plain: u32,
}

impl Stage {
    pub fn new(device: &wgpu::Device, kit: Arc<Kit>) -> Self {
        Stage {
            kit,
            store: Store::default(),
            rooms: HashMap::new(),
            main: Canvas::default(),
            shadow: seen(&target(device, "shadow", [SHADOW_SIZE; 2], DEPTH, 1)),
            shadow_of: None,
            bounds: None,
            uniforms: None,
            nothing: seen(&target(device, "nothing", [1; 2], CORNERS, 1)),
            no_shadow: seen(&target(device, "no shadow", [1; 2], DEPTH, 1)),
            pace: Pace::START,
            last: None,
        }
    }

    /// The finished picture, if there is one.
    pub fn picture(&self) -> Option<&wgpu::Texture> {
        self.main.done.as_ref()
    }

    /// Is there more to draw, even if nothing changes?
    pub fn busy(&self) -> bool {
        self.pace.running
    }

    /// Draws the next picture if there is something new, and says how good it is. `dt` is the time since the last call.
    pub fn next(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, v: &Viewer, shot: &Shot, dt: f64) -> Picture {
        let seen = Seen {
            pose: v.camera.pose,
            size: v.camera.size,
            pixels: [shot.width, shot.height],
            pixel: shot.pixel,
            version: v.version,
            split: v.split,
            old: [v.hold_old, v.blink_old],
        };
        let changed = self.last != Some(seen);
        let moved = self.last.is_some_and(|l| l.pose != seen.pose || (l.split != seen.split && !self.pace.moving()));
        self.last = Some(seen);
        self.pace.step(dt, moved);
        let of = self.pace.wanted(v);
        let mut canvas = std::mem::take(&mut self.main);
        if changed {
            canvas.samples = 0;
        }
        // While moving with nothing new, wait: the full picture is due once the view has come to rest.
        if changed || (!self.pace.moving() && (canvas.samples < of || canvas.direct)) {
            self.draw(device, queue, encoder, v, shot, &mut canvas, self.pace.moving());
        }
        let samples = canvas.samples;
        self.main = canvas;
        self.pace.running = self.pace.moving() || samples < of;
        Picture { samples: if self.pace.moving() { 0 } else { samples }, of }
    }

    /// Forgets the time that passed, after a pause in which nothing was drawn.
    pub fn redraw(&mut self) {
        self.last = None;
    }

    /// Draws one picture from the start, as good as `samples` make it, and sends it off.
    pub fn save(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, v: &Viewer, shot: &Shot, samples: u32) -> Option<wgpu::Texture> {
        let mut canvas = Canvas::default();
        for _ in 0..samples.max(1) {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.draw(device, queue, &mut encoder, v, shot, &mut canvas, false);
            queue.submit([encoder.finish()]);
        }
        canvas.done
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, v: &Viewer, shot: &Shot, canvas: &mut Canvas, moving: bool) {
        let kit = self.kit.clone();
        let l = v.look();
        let screen = [shot.width.max(1), shot.height.max(1)];
        let share = if moving { self.pace.cheap } else { 1. };
        let scale = l.scale * share;
        let size = screen.map(|s| ((s as f32 * scale).round() as u32).max(2));
        let averages = l.samples > 8 || shot.lens.is_none() && shot.clear;
        canvas.targets(device, size, kit.samples, averages && size == screen);

        let panes = v.panes();
        let layers = v.layers(panes[0].which);
        let ao = l.ao > 0. && share == 1. && !matches!(l.shade, Shade::Xray | Shade::Normals | Shade::Flat);
        // A moving picture is replaced at once, so skip the steps that only serve to refine a still one.
        let direct = moving && !ao && layers.len() == 1;
        if direct || canvas.direct {
            canvas.samples = 0;
        }
        canvas.direct = direct;
        let n = canvas.samples;
        let first = n == 0;

        self.store.sync(device, queue, &kit, v);
        self.rooms.entry(l.room).or_insert_with(|| kit.room.light(device, queue, encoder, l.room));
        if self.bounds.as_ref().is_none_or(|b| b.0 != v.version) {
            self.bounds = Some((v.version, vertices(device, &frame_edges(v.min, v.max))));
        }
        if first {
            canvas.shares = [0.; 2];
        }
        let shadows = l.shadow && l.shade != Shade::Xray;
        // Later samples move the light a little, which turns hard shadow borders soft.
        let sun = Sun::new(v, if shadows { n / 2 } else { 0 });
        let jitter = if first { [0.; 2] } else { [halton(n, 2) - 0.5, halton(n, 3) - 0.5] };

        // ---- What to draw, and all numbers for it ----
        let mut arena = Arena::default();
        let look_part = Frames { v, shot, sun: &sun, shadows, screen, size, pixel: [shot.pixel * scale, shot.pixel] };
        let mut plan: Vec<(f32, Vec<Job>, u32)> = vec![];
        let mut sum = 0.;
        for &(layer, part) in &layers {
            sum += part;
            let jobs = panes.iter().filter_map(|p| self.plan(&mut arena, &look_part, p, layer, jitter, first, ao, n)).collect();
            let mut average = FinishU::zeroed();
            average.size = [size[0] as f32, size[1] as f32, 1. / size[0] as f32, 1. / size[1] as f32];
            average.blend = [part / (n as f32 + sum), flag(ao), 0., 0.];
            plan.push((part, jobs, arena.add(&average)));
        }
        let lined: Vec<bool> = plan.iter().map(|p| p.1.iter().any(|j| j.line_frame.is_some())).collect();
        if first {
            for (at, (part, ..)) in plan.iter().enumerate() {
                canvas.shares[at] = if lined[at] { *part } else { 0. };
            }
        }
        let last = arena.add(&finish(l, shot, canvas.shares, size != screen));

        // ---- Send it ----
        let need = arena.bytes.len() as u64;
        if self.uniforms.as_ref().is_none_or(|b| b.size() < need) {
            let size = need.next_power_of_two();
            self.uniforms = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("numbers"),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let numbers = self.uniforms.as_ref().expect("made just now");
        queue.write_buffer(numbers, 0, &arena.bytes);
        let bind = Bind { device, numbers };

        let room = &self.rooms[&l.room];
        use wgpu::BindingResource::{Sampler, TextureView as View};
        let frame_with = |shadow| bind.group::<FrameU>(&kit.frame_layout, &[View(&room.mirror), View(&room.soft), Sampler(&kit.smooth), View(shadow), Sampler(&kit.compare)]);
        let frame = frame_with(&self.shadow);
        let draw = bind.group::<DrawU>(&kit.draw_layout, &[]);
        let single = |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, to: &wgpu::TextureView, group: &wgpu::BindGroup, offsets: &[u32]| {
            let mut p = pass(encoder, "finish", Some((to, NONE)), None);
            p.set_pipeline(pipeline);
            p.set_bind_group(0, group, offsets);
            p.draw(0..3, 0..1);
        };
        let finishing = |a: &wgpu::TextureView, b: &wgpu::TextureView, c: &wgpu::TextureView, d: &wgpu::TextureView| {
            bind.group::<FinishU>(&kit.finish_layout, &[View(a), View(b), View(c), View(d)])
        };

        let targets = canvas.now.as_mut().expect("made just now");
        if ao && targets.corners.is_none() {
            targets.corners = Some(seen(&target(device, "corners", size, CORNERS, 1)));
        }
        if !direct && targets.sums.is_none() {
            let format = if targets.exact { EXACT } else { COLOR };
            targets.sums = Some([0, 1].map(|_| seen(&target(device, "average", size, format, 1))));
        }

        // ---- Draw it ----
        for (at, ((_, jobs, average), &(layer, _))) in plan.iter().zip(&layers).enumerate() {
            for (i, job) in jobs.iter().enumerate() {
                if let Some(light) = job.shadow {
                    let of = (v.version, [v.hold_old, v.blink_old], job.which, layer, sun.index);
                    if self.shadow_of != Some(of) {
                        let elsewhere = frame_with(&self.no_shadow);
                        let mut p = pass(encoder, "shadow", None, Some(&self.shadow));
                        p.set_bind_group(0, &elsewhere, &[light]);
                        self.cast(&mut p, &kit, v, job, &draw);
                        self.shadow_of = Some(of);
                    }
                }
                let clear = i == 0;
                let (view, resolve) = targets.many.as_ref().map_or((&targets.color, None), |m| (m, Some(&targets.color)));
                let mut p = surface_pass(encoder, view, resolve, &targets.depth, clear, i + 1 == jobs.len());
                let [x, y, w, h] = job.full;
                p.set_viewport(x as f32, y as f32, w as f32, h as f32, 0., 1.);
                let [x, y, w, h] = job.shown;
                p.set_scissor_rect(x, y, w, h);
                p.set_bind_group(0, &frame, &[job.frame]);
                self.surfaces(&mut p, &kit, v, job, &draw);
            }
            if lined[at] || ao {
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &kit.resolve_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: View(&targets.depth) }],
                });
                single(encoder, &kit.resolve, &targets.depth_copy, &group, &[]);
            }
            if lined[at] {
                if canvas.lines.len() <= at {
                    canvas.lines.push(target(device, "lines", screen, SCREEN, 1));
                } else if [canvas.lines[at].width(), canvas.lines[at].height()] != screen {
                    canvas.lines[at] = target(device, "lines", screen, SCREEN, 1);
                }
                let group = bind.group::<FrameU>(&kit.line_layout, &[View(&targets.depth_copy)]);
                let to = seen(&canvas.lines[at]);
                let mut p = pass(encoder, "lines", Some((&to, NONE)), None);
                for (job, f) in jobs.iter().filter_map(|j| Some((j, j.line_frame?))) {
                    let [x, y, w, h] = job.line_full;
                    p.set_viewport(x as f32, y as f32, w as f32, h as f32, 0., 1.);
                    let [x, y, w, h] = job.line_shown;
                    p.set_scissor_rect(x, y, w, h);
                    p.set_bind_group(0, &group, &[f]);
                    self.strokes(&mut p, &kit, v, job, &draw);
                }
            }
            if direct {
                break;
            }
            let corners = if let (true, Some(to)) = (ao, &targets.corners) {
                let group = finishing(&targets.depth_copy, &self.nothing, &self.nothing, &self.nothing);
                let mut p = pass(encoder, "corners", Some((to, wgpu::Color::WHITE)), None);
                p.set_pipeline(&kit.corners);
                for (job, c) in jobs.iter().filter_map(|j| Some((j, j.corners?))) {
                    let [x, y, w, h] = job.shown;
                    p.set_scissor_rect(x, y, w, h);
                    p.set_bind_group(0, &group, &[c]);
                    p.draw(0..3, 0..1);
                }
                to
            } else {
                &self.nothing
            };
            let sums = targets.sums.as_mut().expect("made just now");
            let depth = if ao { &targets.depth_copy } else { &self.nothing };
            let group = finishing(depth, &targets.color, corners, &sums[0]);
            single(encoder, if targets.exact { &kit.average_exact } else { &kit.average }, &sums[1], &group, &[*average]);
            sums.reverse();
        }
        canvas.samples = n + 1;

        if !Canvas::ready(&canvas.done, screen) {
            canvas.done = Some(target(device, "picture", screen, SCREEN, 1));
        }
        let lines: Vec<_> = canvas.lines.iter().map(seen).collect();
        let line = |i: usize| lines.get(i).filter(|_| canvas.shares[i] > 0.).unwrap_or(&self.nothing);
        let color = match &targets.sums {
            Some(s) if !direct => &s[0],
            _ => &targets.color,
        };
        let group = finishing(&self.nothing, color, line(0), line(1));
        single(encoder, &kit.screen, &seen(canvas.done.as_ref().expect("made just now")), &group, &[last]);
    }

    #[allow(clippy::too_many_arguments)]
    fn plan(&self, arena: &mut Arena, f: &Frames, pane: &Pane, layer: Layer, jitter: [f64; 2], first: bool, ao: bool, n: u32) -> Option<Job> {
        let (v, l) = (f.v, f.v.look());
        let (full, shown) = (place(pane.full, f.size), place(pane.shown, f.size));
        let (line_full, line_shown) = (place(pane.full, f.screen), place(pane.shown, f.screen));
        if [shown, line_shown].iter().any(|r| r[2] == 0 || r[3] == 0) {
            return None;
        }
        let what = v.compose(pane.which, layer);
        let lens = f.shot.lens.unwrap_or_else(|| v.camera.lens(full[2] as f64 / full[3] as f64));
        let mut moved = lens;
        let at = if lens.ortho { 12 } else { 8 };
        moved.proj[at] += jitter[0] * 2. / full[2] as f64;
        moved.proj[at + 1] += jitter[1] * 2. / full[3] as f64;
        let surfaces = f.frame(&what, &moved, full, full, f.pixel[0]);
        let lined = !what.lines.is_empty() || (l.bounds && v.now().is_some());
        let line_frame = (first && lined).then(|| arena.add(&f.frame(&what, &lens, full, line_full, f.pixel[1])));
        let corners = ao.then(|| {
            /// Places to look at around each pixel, in the first picture and in those that refine it.
            const MANY: f32 = 12.;
            const FEW: f32 = 8.;
            let mut c = FinishU::zeroed();
            let [w, h] = f.size.map(|s| s as f32);
            c.proj = mat(&moved.proj);
            c.unproj = mat(&invert(&moved.proj).unwrap_or(IDENTITY));
            c.rect = [full[0] as f32 / w, full[1] as f32 / h, full[2] as f32 / w, full[3] as f32 / h];
            c.size = [w, h, 1. / w, 1. / h];
            c.ao = [v.radius() as f32 * l.ao_radius, n as f32, l.ao * 1.5, if first { MANY } else { FEW }];
            arena.add(&c)
        });
        let across = 2. * v.camera.pose.dist * (l.fov as f64 / 2.).to_radians().tan();
        let room = |old: bool| {
            let spacing = self.store.part(old).map_or(0., |p| p.spacing);
            if spacing > 0. { (spacing / across * f.screen[1] as f64 * 0.8).min(f.shot.room) as f32 } else { ROOMY as f32 }
        };
        let draws = what
            .draws
            .iter()
            .map(|d| {
                let rich = || self.store.body(v, d.old).and_then(|b| b.rich.as_ref());
                let list = match d.surface {
                    Surface::Original => rich().map_or(vec![], |r| r.stuffs.iter().map(|s| arena.add(&s.draw)).collect()),
                    _ => vec![arena.add(&skin(d))],
                };
                (*d, list)
            })
            .collect();
        let lines = if line_frame.is_some() { what.lines.iter().map(|s| (*s, arena.add(&stroke(s, room(s.old), f.shot.outline)))).collect() } else { vec![] };
        Some(Job {
            which: pane.which,
            full,
            shown,
            line_full,
            line_shown,
            frame: arena.add(&surfaces),
            line_frame,
            shadow: f.shadows.then(|| arena.add(&FrameU { view: mat(&mul(&f.sun.view, &v.root)), proj: mat(&f.sun.proj), ..surfaces })),
            corners,
            draws,
            lines,
            bounds: (line_frame.is_some() && l.bounds && v.now().is_some()).then(|| arena.add(&bounds_look())),
            grid: l.grid,
            ground: f.shadows,
            plain: arena.add(&DrawU::zeroed()),
        })
    }

    fn cast(&self, p: &mut wgpu::RenderPass, kit: &Kit, v: &Viewer, job: &Job, draw: &wgpu::BindGroup) {
        for (d, at) in &job.draws {
            let Some(body) = self.store.body(v, d.old) else { continue };
            p.set_bind_group(1, draw, &[at.first().copied().unwrap_or(job.plain)]);
            match d.surface {
                Surface::Ghost => {}
                Surface::Changed => {
                    let Some(s) = self.store.part(d.old) else { continue };
                    p.set_pipeline(&kit.changed_shadow);
                    s.bind(p);
                    p.draw(0..s.corners, 0..1);
                }
                Surface::Same => {
                    let Some(s) = self.store.part(d.old) else { continue };
                    p.set_pipeline(&kit.body_shadow);
                    p.set_vertex_buffer(0, body.pos.slice(..));
                    p.set_index_buffer(s.same.slice(..), wgpu::IndexFormat::Uint32);
                    p.draw_indexed(0..s.same_count, 0, 0..1);
                }
                Surface::Body | Surface::Original => {
                    p.set_pipeline(&kit.body_shadow);
                    p.set_vertex_buffer(0, body.pos.slice(..));
                    p.draw(0..body.corners, 0..1);
                }
            }
        }
    }

    fn surfaces(&self, p: &mut wgpu::RenderPass, kit: &Kit, v: &Viewer, job: &Job, draw: &wgpu::BindGroup) {
        // The changed part first, so that what it covers is skipped instead of shaded twice. What lets others through
        // comes last, after the floor.
        let order = |d: &Draw| match d.surface {
            Surface::Ghost => 4,
            _ if d.skin.xray => 3,
            Surface::Changed => 0,
            _ => 1,
        };
        let mut list: Vec<_> = job.draws.iter().collect();
        list.sort_by_key(|(d, _)| order(d));
        let (solid, clear): (Vec<_>, Vec<_>) = list.into_iter().partition(|(d, _)| order(d) < 2);
        for (d, at) in solid {
            self.surface(p, kit, v, d, at, draw, false);
        }
        p.set_bind_group(1, draw, &[job.plain]);
        for pipeline in [job.ground.then_some(&kit.ground), job.grid.then_some(&kit.grid)].into_iter().flatten() {
            p.set_pipeline(pipeline);
            p.draw(0..4, 0..1);
        }
        for (d, at) in &job.draws {
            if d.surface == Surface::Original {
                self.surface(p, kit, v, d, at, draw, true);
            }
        }
        for (d, at) in clear {
            self.surface(p, kit, v, d, at, draw, true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn surface(&self, p: &mut wgpu::RenderPass, kit: &Kit, v: &Viewer, d: &Draw, at: &[u32], draw: &wgpu::BindGroup, clear: bool) {
        let Some(body) = self.store.body(v, d.old) else { return };
        let pick = |s: &'_ super::kit::Solid| {
            if clear {
                s.clear.clone()
            } else if d.skin.back {
                s.back.clone()
            } else {
                s.solid.clone()
            }
        };
        match d.surface {
            Surface::Original => {
                let Some(rich) = &body.rich else { return };
                for (i, b) in [&body.pos, &body.nrm, &rich.uv, &rich.color].into_iter().enumerate() {
                    p.set_vertex_buffer(i as u32, b.slice(..));
                }
                p.set_pipeline(&pick(&kit.rich));
                for (range, material) in &rich.groups {
                    let Some(stuff) = rich.stuffs.get(*material).filter(|s| s.clear == clear) else { continue };
                    p.set_bind_group(1, draw, &[at[*material]]);
                    p.set_bind_group(2, &stuff.maps, &[]);
                    p.draw(range.clone(), 0..1);
                }
            }
            Surface::Body | Surface::Same => {
                p.set_pipeline(&pick(&kit.body));
                p.set_bind_group(1, draw, &[at[0]]);
                for (i, b) in [&body.pos, &body.nrm, &body.face].into_iter().enumerate() {
                    p.set_vertex_buffer(i as u32, b.slice(..));
                }
                if d.surface == Surface::Body {
                    p.draw(0..body.corners, 0..1);
                } else if let Some(s) = self.store.part(d.old) {
                    p.set_index_buffer(s.same.slice(..), wgpu::IndexFormat::Uint32);
                    p.draw_indexed(0..s.same_count, 0, 0..1);
                }
            }
            Surface::Changed | Surface::Ghost => {
                let Some(s) = self.store.part(d.old) else { return };
                p.set_pipeline(&pick(&kit.changed));
                p.set_bind_group(1, draw, &[at[0]]);
                s.bind(p);
                p.draw(0..s.corners, 0..1);
            }
        }
    }

    fn strokes(&self, p: &mut wgpu::RenderPass, kit: &Kit, v: &Viewer, job: &Job, draw: &wgpu::BindGroup) {
        /// The corners of the strip that each line is.
        const STRIP: std::ops::Range<u32> = 0..4;
        if let (Some(at), Some((_, b))) = (job.bounds, &self.bounds) {
            p.set_pipeline(&kit.outline);
            p.set_bind_group(1, draw, &[at]);
            p.set_vertex_buffer(0, b.slice(..));
            p.draw(STRIP, 0..BOX_EDGES);
        }
        // Points go on top of all lines.
        let mut list: Vec<_> = job.lines.iter().collect();
        list.sort_by_key(|(l, _)| match l.strokes {
            Strokes::Outline => 0,
            Strokes::Changed { .. } => 1,
            Strokes::Travel => 2,
            Strokes::Points => 3,
        });
        for (l, at) in list {
            p.set_bind_group(1, draw, &[*at]);
            let part = self.store.part(l.old);
            let mut go = |pipeline: &wgpu::RenderPipeline, buffers: &[wgpu::Buffer], count: u32| {
                p.set_pipeline(pipeline);
                for (i, b) in buffers.iter().enumerate() {
                    p.set_vertex_buffer(i as u32, b.slice(..));
                }
                if count > 0 {
                    p.draw(STRIP, 0..count);
                }
            };
            match (l.strokes, part) {
                (Strokes::Outline, _) => {
                    if let Some(b) = self.store.body(v, l.old) {
                        go(&kit.outline, std::slice::from_ref(&b.outline), b.outlines);
                    }
                }
                (Strokes::Changed { fine }, Some(s)) => go(&kit.edges, &s.edges, if fine { s.all } else { s.real }),
                (Strokes::Points, Some(s)) => go(&kit.points, &s.points, s.dots),
                (Strokes::Travel, Some(s)) => go(&kit.travel, &s.travel, s.travels),
                (_, None) => {}
            }
        }
    }
}

impl Part {
    fn bind(&self, p: &mut wgpu::RenderPass) {
        for (i, b) in [&self.pos, &self.nrm, &self.face, &self.dev, &self.to].into_iter().enumerate() {
            p.set_vertex_buffer(i as u32, b.slice(..));
        }
    }
}

/// Several views share one picture, so only the first clears it and only the last makes the final colors.
fn surface_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    resolve: Option<&wgpu::TextureView>,
    depth: &wgpu::TextureView,
    clear: bool,
    last: bool,
) -> wgpu::RenderPass<'e> {
    let load = if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
    let deep = if clear { wgpu::LoadOp::Clear(1.) } else { wgpu::LoadOp::Load };
    let store = if last && resolve.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("surfaces"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: resolve.filter(|_| last), ops: wgpu::Operations { load, store } })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations { load: deep, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

struct Bind<'a> {
    device: &'a wgpu::Device,
    numbers: &'a wgpu::Buffer,
}
impl Bind<'_> {
    /// The numbers of type `T` at a place that is told when drawing, and what else a shader reads.
    fn group<T>(&self, layout: &wgpu::BindGroupLayout, more: &[wgpu::BindingResource]) -> wgpu::BindGroup {
        let numbers = wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: self.numbers, offset: 0, size: NonZeroU64::new(size_of::<T>() as u64) });
        let entries: Vec<_> = std::iter::once(numbers).chain(more.iter().cloned()).enumerate().map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource }).collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
    }
}

/// The lamp, and the camera at it that sees where its light goes.
struct Sun {
    dir: V3,
    view: M4,
    proj: M4,
    index: u32,
}

impl Sun {
    fn new(v: &Viewer, index: u32) -> Sun {
        const WIDEST: f64 = 0.09;
        const AWAY: f64 = 4.5;
        let (r, turned) = (v.radius(), turn(&axis_angle([0., 1., 0.], (v.look().room_turn as f64).to_radians()), unit(KEY)));
        let i = (index * 2) as f64;
        let (a, q) = (i * 2.39996, WIDEST * (i * 0.618034).fract().sqrt());
        let dir = unit(add(turned, [a.cos() * q, (a * 1.7).sin() * q * 0.5, a.sin() * q]));
        let right = unit(cross([0., 1., 0.], dir));
        let eye = add(v.center(), scale(dir, r * AWAY));
        Sun { dir, view: look(eye, right, cross(dir, right), dir), proj: orthographic(r * 1.5, r * 1.5, r * 0.1, r * 9.), index }
    }
}

/// What the frames of one picture share.
struct Frames<'a> {
    v: &'a Viewer,
    shot: &'a Shot,
    sun: &'a Sun,
    shadows: bool,
    screen: [u32; 2],
    /// Of the surfaces.
    size: [u32; 2],
    /// Pixels per point of the surfaces and of the lines.
    pixel: [f32; 2],
}

impl Frames<'_> {
    /// `from` is the part of the surfaces' picture that this view fills, `to` the part of the picture being drawn.
    fn frame(&self, what: &Shown, lens: &Lens, from: Rect, to: Rect, pixel: f32) -> FrameU {
        let (v, l) = (self.v, self.v.look());
        let world = lens.view;
        let back = invert(&world).unwrap_or(IDENTITY);
        let (r, p) = (v.radius(), lens.proj);
        let colors = l.palette.colors();
        let clip = v.section().map_or([0.; 4], |(n, w)| {
            let n = turn(&world, n);
            let w = w - dot(n, [world[12], world[13], world[14]]);
            [n[0], n[1], n[2], w].map(|x| x as f32)
        });
        // From the screen of the lamp, whose y goes up, to its picture, whose y goes down.
        let to_picture = mul(&translation([0.5, 0.5, 0.]), &scaling([0.5, -0.5, 1.]));
        let to_shadow = mul(&mul(&to_picture, &mul(&self.sun.proj, &self.sun.view)), &back);
        let mut turn_back = back;
        (turn_back[12], turn_back[13], turn_back[14]) = (0., 0., 0.);
        let to_room = mul(&axis_angle([0., 1., 0.], -(l.room_turn as f64).to_radians()), &turn_back);
        let sun = turn(&world, self.sun.dir);
        let [from, to] = [from, to].map(|r| r.map(|x| x as f32));
        let shade = match l.shade {
            Shade::Studio | Shade::Original | Shade::Xray => 0,
            Shade::Clay => 1,
            Shade::Metal => 2,
            Shade::Zebra => 3,
            Shade::Normals => 4,
            Shade::Flat => 5,
        };
        let heat = match what.heat {
            Heat::Off => 0,
            Heat::Signed => 1,
            Heat::Plain => 2,
        };
        let light_wire = l.shade == Shade::Xray || (l.shade == Shade::Flat && !l.dark);
        let least = (l.tol * 1.01).max(1e-20);
        let compared = v.diff().is_some();
        FrameU {
            view: mat(&mul(&world, &v.root)),
            world: mat(&world),
            proj: mat(&p),
            unproj: mat(&invert(&p).unwrap_or(IDENTITY)),
            to_room: mat(&to_room),
            to_shadow: mat(&to_shadow),
            clip,
            add: color(colors.add),
            del: color(colors.del),
            moved: color(colors.moved),
            topo: with(color(colors.topo), flag(l.topo)),
            wire: with(color(if light_wire { "#59616e" } else { INK }), flag(l.wire)),
            cap: with(color("#8d96a5"), flag(v.section().is_some())),
            key: [sun[0] as f32, sun[1] as f32, sun[2] as f32, KEY_POWER * l.light],
            level: [l.tol as f32, l.range.max(least) as f32, CURVE, what.warp],
            show: [flag(l.diff_points), flag(l.backfaces), flag(what.bare), flag(!l.smooth)],
            light: [ROOM_POWER * l.light, AMBIENT, flag(self.shadows), r as f32 * 0.004],
            kind: [heat, shade, 0, 0],
            screen: [to[2], to[3], to[0], to[1]],
            depth_from: [from[0], from[1], from[0] + from[2] - 1., from[1] + from[3] - 1.],
            depth_scale: [from[2] / to[2], from[3] / to[3], pixel, 0.],
            lens: [p[10] as f32, (2. / (p[5] * from[3] as f64)) as f32, flag(!lens.ortho), 0.],
            grid: [v.center()[0], v.min[1] - r * 0.002, v.center()[2], r * 14.].map(|x| x as f32),
            grid_look: [
                10f64.powf((r / 6.).log10().round()) as f32,
                (r * 5.) as f32,
                (if l.dark { 1. } else { 0.9 }) * (if compared { 0.4 } else { 1. }),
                (v.min[1] - r * 0.0012) as f32,
            ],
            grid_color: with(color(if l.dark { "#8a93a3" } else { "#5b6472" }), if l.dark { 0.42 } else { 0.22 }),
        }
    }
}

fn skin(d: &Draw) -> DrawU {
    let s = &d.skin;
    DrawU {
        color: s.color,
        tint: s.tint.map_or([0.; 4], |(c, k)| with(c, k)),
        a: [flag(d.surface == Surface::Ghost), flag(s.xray), flag(s.shared), s.morph],
        b: [flag(d.old), ROOMY as f32, 0., 0.],
        surface: [BODY_ROUGHNESS, BODY_METALNESS, 0., 0.],
        ..DrawU::zeroed()
    }
}

fn stroke(l: &Line, room: f32, outline: f32) -> DrawU {
    let grows = match l.strokes {
        Strokes::Changed { .. } => CHANGED_GROWS,
        Strokes::Travel => TRAVEL_GROWS,
        _ => 0.,
    };
    let opacity = l.opacity * if l.strokes == Strokes::Outline { outline } else { 1. };
    DrawU { color: with(l.color, opacity), a: [0., 0., 0., l.morph], b: [flag(l.old), room, l.behind, 0.], c: [l.width, grows, POINT_SIZE, 0.], ..DrawU::zeroed() }
}

fn bounds_look() -> DrawU {
    DrawU { color: with(color("#7f8a9c"), 0.8), b: [0., ROOMY as f32, 0., 1.], c: [1., 0., 0., 0.], ..DrawU::zeroed() }
}

fn finish(l: &Look, shot: &Shot, shares: [f32; 2], other_size: bool) -> FinishU {
    let tone = match l.tone {
        Tone::Neutral => 0.,
        Tone::Aces => 1.,
        Tone::Agx => 2.,
        Tone::None => 3.,
    };
    let [inner, outer] = l.backdrop_colors().map(on_screen);
    FinishU {
        blend: [0., 0., flag(other_size), 0.],
        inner: with(inner, l.exposure),
        outer: with(outer, flag(shot.clear)),
        lines: [shares[0], shares[1], tone, 0.],
        ..FinishU::zeroed()
    }
}

/// A color as the screen takes it.
fn on_screen(hex: &str) -> Rgba {
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("the color is six digits") as f32 / 255.;
    [part(1), part(3), part(5), 1.]
}

const BOX_EDGES: u32 = 12;

fn frame_edges(lo: V3, hi: V3) -> Vec<[f32; 6]> {
    let corner = |bits: usize| f32s([0, 1, 2].map(|k| if bits >> k & 1 == 1 { hi[k] } else { lo[k] }));
    let ends = (0..3).flat_map(|k| (0..8).filter(move |i| i >> k & 1 == 0).map(move |i| (i, i | 1 << k)));
    ends.map(|(i, j)| {
        let ([a, b, c], [d, e, f]) = (corner(i), corner(j));
        [a, b, c, d, e, f]
    })
    .collect()
}

/// A part of a picture in whole pixels, so that neighbours neither overlap nor leave a gap.
fn place([x, y, w, h]: [f64; 4], size: [u32; 2]) -> Rect {
    let at = |k: f64, i: usize| (k * size[i] as f64).round().clamp(0., size[i] as f64) as u32;
    let (l, t) = (at(x, 0), at(y, 1));
    [l, t, at(x + w, 0) - l, at(y + h, 1) - t]
}

/// Places that fill a square evenly, however many there are.
fn halton(mut i: u32, base: u32) -> f64 {
    let (mut f, mut r) = (1., 0.);
    while i > 0 {
        f /= base as f64;
        r += f * (i % base) as f64;
        i /= base;
    }
    r
}
