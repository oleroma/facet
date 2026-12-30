//! Turns the fingers on a touchpad into moves of the view: two fingers move and zoom it, both at the same time, and it
//! turns with one while the other is lifted.

/// A finger on the touchpad, in millimetres from its corner.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Finger {
    pub id: u32,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Step {
    pub dx: f64,
    pub dy: f64,
    pub zoom: f64,
    /// One finger goes on alone.
    pub alone: bool,
}

/// Resting fingers tremble, so nothing moves before they travel this far, in millimetres.
const MOVE_TRAVEL: f64 = 0.4;
const PINCH_TRAVEL: f64 = 1.5;
/// Fingers that move together also drift apart a little. Moving this far, in millimetres, forgets the drift.
const DRIFT_FORGET: f64 = 10.;
/// Two fingers never leave at the same moment. The one that stays counts only after this long, in seconds, or every move
/// would end with a turn.
const ALONE_DELAY: f64 = 0.08;

#[derive(Clone, Copy, Default)]
struct Pair {
    x: f64,
    y: f64,
    gap: f64,
}

#[derive(Default)]
pub struct Gesture {
    ids: Vec<u32>,
    /// When one finger went on alone.
    alone_since: f64,
    last: Pair,
    moving: bool,
    zooming: bool,
}

impl Gesture {
    pub fn active(&self) -> bool {
        !self.ids.is_empty()
    }

    /// The move since the last call, in millimetres, and how much the fingers spread. Nothing without two fingers, or
    /// one that is left of two. `time` is in seconds.
    pub fn read(&mut self, fingers: &[Finger], time: f64) -> Option<Step> {
        let alone = fingers.len() == 1 && self.ids.contains(&fingers[0].id);
        // One finger from the start is the mouse, and three or more are gestures of Windows itself.
        if fingers.len() != 2 && !alone {
            self.ids.clear();
            return None;
        }
        // One finger is a pair in one place, which never spreads.
        let (a, b) = (fingers[0], fingers[fingers.len() - 1]);
        let now = Pair { x: (a.x + b.x) / 2., y: (a.y + b.y) / 2., gap: (a.x - b.x).hypot(a.y - b.y).max(1.) };
        let mut step = Step { dx: 0., dy: 0., zoom: 1., alone };
        let same = fingers.len() == self.ids.len() && fingers.iter().all(|f| self.ids.contains(&f.id));
        if !same {
            self.ids = fingers.iter().map(|f| f.id).collect();
            self.alone_since = time;
        }
        if !same || (alone && time - self.alone_since < ALONE_DELAY) {
            self.last = now;
            (self.moving, self.zooming) = (false, false);
            return Some(step);
        }
        let was = &mut self.last;
        let travel = (now.x - was.x).hypot(now.y - was.y);
        // What it takes to start is left out of the move, so the view starts without a jump.
        if self.moving {
            (step.dx, step.dy) = (now.x - was.x, now.y - was.y);
        }
        if self.moving || travel >= MOVE_TRAVEL {
            self.moving = true;
            (was.x, was.y) = (now.x, now.y);
        }
        if self.zooming {
            step.zoom = now.gap / was.gap;
            was.gap = now.gap;
        } else if (now.gap - was.gap).abs() >= PINCH_TRAVEL {
            self.zooming = true;
            was.gap = now.gap;
        } else if self.moving {
            was.gap += (now.gap - was.gap) * (travel / DRIFT_FORGET).min(1.);
        }
        Some(step)
    }
}
