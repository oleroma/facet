//! Turntable camera: orbit, pan, and zoom towards the cursor or between two fingers. Y is up in the world. Places on the
//! screen are in points from the top left of the view, times are in seconds.

use crate::pad::{Finger, Gesture};
use facet_engine::vec::{IDENTITY, M4, V3, add, cross, dist, len, mix, mul, scale, sub};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// A press that travels less than this, in points, is a click. Fingers are less steady than a mouse.
const CLICK_TRAVEL: f64 = 4.;
const TAP_TRAVEL: f64 = 10.;
/// How far the view turns when the mouse crosses its height, in radians.
const TURN_PER_HEIGHT: f64 = 5.2;
/// Averages a turning speed over this long, because single events are too uneven to give one.
const SPEED_WINDOW: f64 = 0.04;
/// Letting go this long after the last move leaves the view still.
const FLING_WITHIN: f64 = 0.06;
/// How fast a turn that goes on by itself slows down, and the speed at which it ends, in radians per second.
const FLING_SLOWING: f64 = 7.;
const FLING_END: f64 = 0.02;
/// A millimetre on the touchpad moves the view this many points.
const PAD_POINTS_PER_MM: f64 = 8.;
/// A touchpad is small, so spreading the fingers zooms by more than they spread.
const PAD_ZOOM: f64 = 1.5;
/// The touchpad reports at its own pace, not the screen's. Spreading its moves over this long hides that.
const PAD_SMOOTH: f64 = 0.02;
/// Windows turns the same fingers into wheel events, also for a while after they left; a pause this long ends them.
const PAD_WHEEL_GAP: f64 = 0.15;
/// The view counts as in use until this long after it was last moved.
const REST: f64 = 0.4;
/// How fast the camera flies to its goal.
const FLY: f64 = 11.;
const WHEEL_ZOOM: f64 = 0.0014;
const PINCH_WHEEL_ZOOM: f64 = 0.008;
const MOST_WHEEL: f64 = 240.;
const DRAG_ZOOM: f64 = 0.006;
/// The closest and the furthest view, compared with the size of the model.
const NEAREST: f64 = 1e-4;
const FURTHEST: f64 = 60.;
/// Straight up and down have no sideways, so the view stops just before.
const STEEPEST: f64 = FRAC_PI_2 - 1e-4;

/// The angle a model is first shown from.
pub const HOME_AZ: f64 = 0.72;
pub const HOME_EL: f64 = 0.42;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TurnKey {
    Shift,
    Ctrl,
    Alt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grab {
    Turn,
    Pan,
    Zoom,
}

/// A part of the view, from its top left.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub target: V3,
    pub dist: f64,
    pub az: f64,
    pub el: f64,
}

struct Press {
    grab: Grab,
    x: f64,
    y: f64,
    start: [f64; 2],
    travel: f64,
    moved: bool,
    at: f64,
}

#[derive(Clone, Copy)]
struct Pinch {
    x: f64,
    y: f64,
    gap: f64,
}

/// Moves of the touchpad that the view has not made yet; `zoom` is a logarithm.
#[derive(Default)]
struct Owed {
    x: f64,
    y: f64,
    zoom: f64,
    az: f64,
    el: f64,
}

#[derive(Default, Clone, Copy)]
struct Speed {
    az: f64,
    el: f64,
}

impl Speed {
    fn of(self) -> f64 {
        self.az.hypot(self.el)
    }
    fn blend(&mut self, az: f64, el: f64, dt: f64) {
        let w = 1. - (-dt / SPEED_WINDOW).exp();
        self.az += (az / dt - self.az) * w;
        self.el += (el / dt - self.el) * w;
    }
}

pub struct Camera {
    pub pose: Pose,
    pub ortho: bool,
    /// The height of what it sees, in degrees.
    pub fov: f64,
    /// Size and middle of what is on screen, for clip planes.
    pub radius: f64,
    pub home: V3,
    /// Size of the view, in points.
    pub size: [f64; 2],
    /// Keep turning for a moment after the button is released.
    pub inertia: bool,
    /// Holding one of these makes two fingers on the touchpad turn the view instead of moving it.
    pub turn_keys: Vec<TurnKey>,
    pub pad_speed: f64,
    /// Where the mouse is over the view, or nothing when it is elsewhere.
    pub mouse: Option<[f64; 2]>,
    /// When the person last moved the view.
    touched: f64,
    goal: Option<Pose>,
    speed: Speed,
    press: Option<Press>,
    /// Where each finger is. Two of them move and zoom the view together.
    fingers: Vec<(u64, [f64; 2])>,
    pinch: Option<Pinch>,
    pad: Gesture,
    owed: Owed,
    pad_speed_now: Speed,
    pad_at: f64,
    pad_seen: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            pose: Pose { target: [0.; 3], dist: 5., az: HOME_AZ, el: HOME_EL },
            ortho: false,
            fov: 32.,
            radius: 1.,
            home: [0.; 3],
            size: [1., 1.],
            inertia: false,
            turn_keys: vec![TurnKey::Shift],
            pad_speed: 1.,
            mouse: None,
            touched: f64::NEG_INFINITY,
            goal: None,
            speed: Speed::default(),
            press: None,
            fingers: vec![],
            pinch: None,
            pad: Gesture::default(),
            owed: Owed::default(),
            pad_speed_now: Speed::default(),
            pad_at: 0.,
            pad_seen: f64::NEG_INFINITY,
        }
    }
}

fn clamp_el(e: f64) -> f64 {
    e.clamp(-STEEPEST, STEEPEST)
}

/// What the graphics card needs to know of a camera.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    /// From the world to the eye.
    pub view: M4,
    /// From the eye to the screen, with depths from 0 to 1.
    pub proj: M4,
    pub eye: V3,
    pub ortho: bool,
}

impl Camera {
    // ---- A mouse button or one finger ----

    pub fn press(&mut self, grab: Grab, x: f64, y: f64, now: f64) {
        self.hold(now);
        self.press = Some(Press { grab, x, y, start: [x, y], travel: CLICK_TRAVEL, moved: false, at: now });
    }

    pub fn drag(&mut self, x: f64, y: f64, view: Place, now: f64) {
        let Some(p) = &mut self.press else { return };
        let (dx, dy) = (x - p.x, y - p.y);
        if dx == 0. && dy == 0. {
            return;
        }
        // The view follows from the first pixel; a press that travels less than this still counts as a click.
        p.moved |= (x - p.start[0]).hypot(y - p.start[1]) >= p.travel;
        let (grab, dt) = (p.grab, (now - p.at).max(0.001));
        (p.x, p.y, p.at) = (x, y, now);
        self.touched = now;
        match grab {
            Grab::Turn => {
                let k = TURN_PER_HEIGHT / self.size[1];
                self.speed.blend(-dx * k, dy * k, dt);
                self.turn(-dx * k, dy * k);
            }
            Grab::Zoom => self.pose.dist *= (dy * DRAG_ZOOM).exp(),
            Grab::Pan => self.pan(dx, dy, view.h),
        }
    }

    /// Says whether it was a click: a press that went nowhere.
    pub fn release(&mut self, now: f64) -> bool {
        let Some(p) = self.press.take() else { return false };
        if !(self.inertia && p.moved && p.grab == Grab::Turn && now - p.at <= FLING_WITHIN) {
            self.speed = Speed::default();
        }
        !p.moved && p.grab == Grab::Turn
    }

    /// Ends a press that the system took away.
    pub fn cancel(&mut self) {
        self.press = None;
        self.speed = Speed::default();
    }

    // ---- Fingers on the screen ----

    pub fn touch_down(&mut self, id: u64, x: f64, y: f64, now: f64) {
        self.hold(now);
        self.fingers.push((id, [x, y]));
        if self.fingers.len() > 1 {
            self.press = None;
            self.pinch = Some(self.read_pinch());
            return;
        }
        self.press = Some(Press { grab: Grab::Turn, x, y, start: [x, y], travel: TAP_TRAVEL, moved: false, at: now });
    }

    pub fn touch_move(&mut self, id: u64, x: f64, y: f64, view: Place, now: f64) {
        let Some(f) = self.fingers.iter_mut().find(|f| f.0 == id) else { return };
        f.1 = [x, y];
        let Some(was) = self.pinch else { return self.drag(x, y, view, now) };
        // The point between the fingers stays under them, and their distance sets the zoom.
        let to = self.read_pinch();
        self.pan(to.x - was.x, to.y - was.y, view.h);
        self.zoom_at(to.x, to.y, was.gap / to.gap, view);
        self.pinch = Some(to);
        self.touched = now;
    }

    /// Says whether it was a tap. Lifting one of two fingers goes on turning with the other, and never counts as one.
    pub fn touch_up(&mut self, id: u64, now: f64) -> bool {
        self.fingers.retain(|f| f.0 != id);
        if self.pinch.is_none() {
            return self.release(now);
        }
        self.pinch = (self.fingers.len() > 1).then(|| self.read_pinch());
        self.press =
            self.fingers.first().filter(|_| self.pinch.is_none()).map(|&(_, [x, y])| Press { grab: Grab::Turn, x, y, start: [x, y], travel: TAP_TRAVEL, moved: true, at: now });
        self.speed = Speed::default();
        false
    }

    fn read_pinch(&self) -> Pinch {
        let ([ax, ay], [bx, by]) = (self.fingers[0].1, self.fingers[1].1);
        Pinch { x: (ax + bx) / 2., y: (ay + by) / 2., gap: (ax - bx).hypot(ay - by).max(1.) }
    }

    // ---- Wheel and touchpad ----

    /// `dy` is how far a page would scroll, in points; `fine` says that it comes from a pinch or with Ctrl held.
    pub fn wheel(&mut self, x: f64, y: f64, dy: f64, fine: bool, view: Place, now: f64) {
        // Is this what Windows made of fingers that the view already follows?
        if self.pad.active() || now - self.pad_seen < PAD_WHEEL_GAP {
            self.pad_seen = now;
            return;
        }
        self.hold(now);
        self.zoom_at(x, y, (dy.clamp(-MOST_WHEEL, MOST_WHEEL) * if fine { PINCH_WHEEL_ZOOM } else { WHEEL_ZOOM }).exp(), view);
    }

    /// Follows the fingers on a touchpad. `keys` are the modifier keys held at that moment.
    pub fn touchpad(&mut self, fingers: &[Finger], keys: &[TurnKey], now: f64) {
        let held = self.pad.active();
        // Pressing the touchpad makes it a mouse button, which moves the view by itself.
        let ours = self.press.is_none() && (held || self.mouse.is_some());
        let Some(step) = self.pad.read(if ours { fingers } else { &[] }, now) else {
            if held && self.inertia && self.press.is_none() && now - self.pad_at < FLING_WITHIN {
                self.speed = self.pad_speed_now;
            }
            return;
        };
        self.pad_seen = now;
        if step.dx == 0. && step.dy == 0. && step.zoom == 1. {
            if !held {
                (self.pad_speed_now, self.pad_at) = (Speed::default(), now);
            }
            return;
        }
        self.goal = None;
        self.speed = Speed::default();
        self.touched = now;
        let px = PAD_POINTS_PER_MM * self.pad_speed;
        let (mut az, mut el) = (0., 0.);
        if step.alone || self.turn_keys.iter().any(|k| keys.contains(k)) {
            let k = px * TURN_PER_HEIGHT / self.size[1];
            (az, el) = (-step.dx * k, step.dy * k);
            self.owed.az += az;
            self.owed.el += el;
        } else {
            self.owed.x += step.dx * px;
            self.owed.y += step.dy * px;
        }
        self.owed.zoom -= step.zoom.ln() * PAD_ZOOM * self.pad_speed;
        self.pad_speed_now.blend(az, el, (now - self.pad_at).max(0.001));
        self.pad_at = now;
    }

    /// Makes part of the moves the touchpad asked for. Says whether there were any.
    fn pay_owed(&mut self, dt: f64, view: Place) -> bool {
        /// Too little to see, in points.
        const LAST: f64 = 0.1;
        let o = &self.owed;
        let points = o.x.abs() + o.y.abs() + (o.zoom.abs() + o.az.abs() + o.el.abs()) * self.size[1];
        if points == 0. {
            return false;
        }
        let k = if points < LAST { 1. } else { 1. - (-dt / PAD_SMOOTH).exp() };
        let [x, y, zoom, az, el] = [o.x, o.y, o.zoom, o.az, o.el].map(|v| v * k);
        self.pan(x, y, view.h);
        self.turn(az, el);
        if zoom != 0. {
            let [x, y] = self.mouse.unwrap_or([self.size[0] / 2., self.size[1] / 2.]);
            self.zoom_at(x, y, zoom.exp(), view);
        }
        let o = &mut self.owed;
        for v in [&mut o.x, &mut o.y, &mut o.zoom, &mut o.az, &mut o.el] {
            *v *= 1. - k;
        }
        true
    }

    // ---- Moving ----

    fn hold(&mut self, now: f64) {
        self.goal = None;
        self.speed = Speed::default();
        self.touched = now;
    }

    fn turn(&mut self, az: f64, el: f64) {
        self.pose.az += az;
        self.pose.el = clamp_el(self.pose.el + el);
    }

    /// The size of a point of the screen at the target, in a view of this height.
    pub fn point_size(&self, height: f64) -> f64 {
        2. * self.pose.dist * self.slope() / height
    }
    pub fn slope(&self) -> f64 {
        (self.fov.to_radians() / 2.).tan()
    }

    fn pan(&mut self, dx: f64, dy: f64, height: f64) {
        let (s, [right, up]) = (self.point_size(height), self.basis());
        self.pose.target = add(self.pose.target, add(scale(right, -dx * s), scale(up, dy * s)));
    }

    /// Keeps what is under a point of the screen in its place.
    fn zoom_at(&mut self, x: f64, y: f64, k: f64, view: Place) {
        let d = (self.pose.dist * k).clamp(self.radius * NEAREST, self.radius * FURTHEST);
        let (k, s, [right, up]) = (d / self.pose.dist, self.point_size(view.h), self.basis());
        let (ox, oy) = ((x - view.x - view.w / 2.) * s, -(y - view.y - view.h / 2.) * s);
        self.pose.target = add(self.pose.target, add(scale(right, ox * (1. - k)), scale(up, oy * (1. - k))));
        self.pose.dist = d;
    }

    /// Goes closer to a place on the model.
    pub fn approach(&mut self, p: V3) {
        const CLOSER: f64 = 0.6;
        self.go(Pose { target: p, dist: self.pose.dist * CLOSER, ..self.pose }, false);
    }

    /// Flies to a pose, the short way around.
    pub fn go(&mut self, to: Pose, instant: bool) {
        let mut to = Pose { el: clamp_el(to.el), ..to };
        to.az = self.pose.az + (to.az - self.pose.az + PI).rem_euclid(TAU) - PI;
        self.speed = Speed::default();
        self.owed = Owed::default();
        self.goal = (!instant).then_some(to);
        if instant {
            self.pose = to;
        }
    }

    /// Moves on by `dt`. Says whether the camera moved.
    pub fn tick(&mut self, dt: f64, view: Place) -> bool {
        if let Some(g) = self.goal {
            let (k, p) = (1. - (-dt * FLY).exp(), &mut self.pose);
            p.target = mix(p.target, g.target, k);
            p.dist *= (g.dist / p.dist).powf(k);
            p.az += (g.az - p.az) * k;
            p.el += (g.el - p.el) * k;
            if dist(p.target, g.target) < p.dist * 2e-4 && (g.dist / p.dist - 1.).abs() < 5e-4 && (g.az - p.az).abs() + (g.el - p.el).abs() < 2e-4 {
                *p = g;
                self.goal = None;
            }
            return true;
        }
        let paid = self.pay_owed(dt, view);
        if self.press.is_none() && self.speed.of() > FLING_END {
            let Speed { az, el } = self.speed;
            self.turn(az * dt, el * dt);
            let f = (-dt * FLING_SLOWING).exp();
            self.speed = Speed { az: az * f, el: el * f };
            return true;
        }
        paid
    }

    /// Does anything still move the camera without the person doing more?
    pub fn moving(&self) -> bool {
        let o = &self.owed;
        self.goal.is_some() || (self.press.is_none() && self.speed.of() > FLING_END) || [o.x, o.y, o.zoom, o.az, o.el].iter().any(|v| *v != 0.)
    }
    pub fn dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.moved) || self.pinch.is_some() || self.pad.active()
    }
    /// Is a button held, or did the view move a moment ago?
    pub fn busy(&self, now: f64) -> bool {
        self.press.is_some() || self.pinch.is_some() || self.pad.active() || self.goal.is_some() || now - self.touched < REST
    }

    // ---- What it sees ----

    /// From the target to the eye.
    pub fn dir(&self) -> V3 {
        let (Pose { az, el, .. }, c) = (self.pose, self.pose.el.cos());
        [az.sin() * c, el.sin(), az.cos() * c]
    }
    /// The world's directions of right and up on the screen.
    pub fn basis(&self) -> [V3; 2] {
        let right = [self.pose.az.cos(), 0., -self.pose.az.sin()];
        [right, cross(right, scale(self.dir(), -1.))]
    }

    /// Distance at which a sphere of radius r fills the view.
    pub fn fit_dist(&self, r: f64, aspect: f64) -> f64 {
        const ROOM: f64 = 1.04;
        let v = self.fov.to_radians() / 2.;
        let h = (v.tan() * aspect).atan();
        r / v.min(h).sin() * ROOM
    }

    pub fn lens(&self, aspect: f64) -> Lens {
        let (d, [right, up], p) = (self.dir(), self.basis(), self.pose);
        let eye = add(p.target, scale(d, p.dist));
        let off = dist(eye, self.home);
        let h = p.dist * self.slope();
        if self.ortho {
            // The model may be far from the target, and nothing of it may be behind the eye.
            let back = self.radius * 6. + p.dist + dist(p.target, self.home);
            let eye = add(p.target, scale(d, back));
            return Lens { view: look(eye, right, up, d), proj: orthographic(h * aspect, h, 0., back + off + self.radius * 9.), eye, ortho: true };
        }
        let near = (p.dist * 0.004).max(off - self.radius * 2.2).max(self.radius * 1e-5);
        Lens { view: look(eye, right, up, d), proj: perspective(self.slope(), aspect, near, off + self.radius * 9.), eye, ortho: false }
    }
}

/// From the world to an eye with these directions of right, up and backwards.
pub fn look(eye: V3, right: V3, up: V3, back: V3) -> M4 {
    let mut turn = IDENTITY;
    for i in 0..3 {
        (turn[i * 4], turn[i * 4 + 1], turn[i * 4 + 2]) = (right[i], up[i], back[i]);
    }
    mul(&turn, &facet_engine::vec::translation(scale(eye, -1.)))
}
pub fn perspective(slope: f64, aspect: f64, near: f64, far: f64) -> M4 {
    let mut m = [0.; 16];
    (m[0], m[5]) = (1. / (slope * aspect), 1. / slope);
    (m[10], m[11], m[14]) = (far / (near - far), -1., near * far / (near - far));
    m
}
/// Half the width and half the height of what it shows.
pub fn orthographic(w: f64, h: f64, near: f64, far: f64) -> M4 {
    let mut m = IDENTITY;
    (m[0], m[5], m[10], m[14]) = (1. / w, 1. / h, 1. / (near - far), near / (near - far));
    m
}

impl Lens {
    /// Where a place in the world is on the screen, from -1 to 1 with y up, and whether it is in front.
    pub fn project(&self, p: V3) -> Option<[f64; 2]> {
        let v = facet_engine::vec::apply(&self.view, p);
        let c = facet_engine::vec::apply(&self.proj, v);
        let w = if self.ortho { 1. } else { -v[2] };
        (w > 0. && (0. ..=1.).contains(&(c[2] / w))).then(|| [c[0] / w, c[1] / w])
    }
    /// The ray through a place on the screen, given as `project` gives it.
    pub fn ray(&self, x: f64, y: f64) -> (V3, V3) {
        let v = &self.view;
        let axis = |i: usize| [v[i], v[4 + i], v[8 + i]];
        let (right, up, back) = (axis(0), axis(1), axis(2));
        let side = add(scale(right, x / self.proj[0]), scale(up, y / self.proj[5]));
        if self.ortho {
            return (add(self.eye, side), scale(back, -1.));
        }
        let d = sub(side, back);
        (self.eye, scale(d, 1. / len(d)))
    }
}
