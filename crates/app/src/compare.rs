//! Comparing two versions.

use crate::state::{Busy, Capture, Compare, Found, RightTab, Side, State};
use crate::work::Source;
use facet_engine::diff::{BUDGET, Region, compare, regions};
use facet_engine::model::Model;
use facet_engine::rigid::align;
use facet_engine::scene::material_changes;
use facet_engine::vec::V3;
use facet_library::Res;
use facet_view::{Entry, Look, Mode, Shade, Shape};
use rune::Tx;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

/// A comparison that is ready sooner than this shows no message.
const PATIENCE: Duration = Duration::from_millis(120);
/// Half the width needs this much more distance to show the same.
const HALF: f64 = 1.55;

/// Whether both versions are in one picture, where the materials of only one can show.
pub fn blended(m: Mode) -> bool {
    !matches!(m, Mode::Swipe | Mode::Side | Mode::Blink)
}

/// What is needed of a side to load it from another thread.
pub struct Wanted {
    pub key: String,
    pub source: Source,
}

impl State {
    pub fn wanted(&self, side: &Side) -> Option<Wanted> {
        Some(match side {
            Side::Work => Wanted { key: self.work.clone(), source: Source::File(self.file.clone()?) },
            Side::File(a) => Wanted { key: format!("file|{a}"), source: Source::File(a.clone()) },
            Side::Commit(hash) => {
                let revision = self.revisions.iter().find(|r| r.hash == *hash)?.clone();
                let root = self.repo.as_ref()?.as_ref().ok()?.root.clone();
                Wanted { key: hash.clone(), source: Source::Commit { root, revision } }
            }
        })
    }

    fn next_compare(&mut self) -> u64 {
        self.compare_ticket.fetch_add(1, SeqCst) + 1
    }
    fn still(&self, my: u64) -> bool {
        self.compare_ticket.load(SeqCst) == my
    }

    /// Ends a comparison without a word about the model that shows.
    pub fn clear_compare(&mut self) {
        self.next_compare();
        self.compare = None;
        self.playing = None;
        self.readout = None;
        if self.right_tab == RightTab::Changes {
            self.right_tab = if self.against.is_some() { RightTab::Files } else { RightTab::History };
        }
        self.viewer.hold_old = false;
        self.viewer.set_diff(None);
    }

    /// Back to the open file alone.
    pub fn stop_compare(&mut self) {
        self.clear_compare();
        self.against = None;
        if self.shown_ticket == self.ticket {
            self.busy = None;
        }
        let Some(w) = self.wanted(&Side::Work) else { return };
        let (lib, models) = (self.lib.clone(), self.models.clone());
        let my = self.compare_ticket.load(SeqCst);
        self.work(
            "back",
            move || models.get(&w.key, || w.source.read(&lib, None).map(|m| Arc::new(m.0))),
            move |s, m, _| match m {
                Ok(m) if s.still(my) => s.show_version(m),
                Err(e) if s.still(my) => s.complain(e),
                _ => {}
            },
        );
    }

    fn show_version(&mut self, m: Arc<Model>) {
        if !self.model.as_ref().is_some_and(|now| Arc::ptr_eq(now, &m)) {
            self.viewer.set_model(Some(Shape::Model(m.clone())), Entry::Again);
            self.model = Some(m);
        }
    }

    /// Compares two versions. `fresh` reads the old one again even if it is here.
    pub fn compare(&mut self, old: Side, new: Side, aligned: bool, fresh: bool) {
        let my = self.next_compare();
        let (Some(a), Some(b)) = (self.wanted(&old), self.wanted(&new)) else { return };
        if fresh {
            self.models.forget(&a.key);
        }
        // Only one thing on the right is chosen: a model, or a version of the main file.
        self.against = self.against.take().filter(|x| old == Side::File(x.clone()));
        let known = self.found().and_then(|f| f.diff.rigid.as_ref()).map(|r| r.m).filter(|_| aligned);
        // What shows stays until the new comparison is ready.
        let found = self.compare.take().and_then(|c| c.found);
        self.compare = Some(Compare { old, new, aligned, found });
        let waits = self.ticket;
        self.later(PATIENCE, move |s| {
            if s.still(my) && s.compare.is_some() && s.busy.is_none() && s.ticket == waits {
                s.busy = Some(Busy { text: "Comparing".into() });
            }
        });
        let (lib, models, now, noise) = (self.lib.clone(), self.models.clone(), self.compare_ticket.clone(), self.look().mesh_noise);
        let job = move || -> Res<Option<_>> {
            let wanted = || now.load(SeqCst) == my;
            let get = |w: &Wanted| models.get(&w.key, || w.source.read(&lib, None).map(|m| Arc::new(m.0)));
            let (old, new) = std::thread::scope(|s| {
                let old = s.spawn(|| get(&a));
                let new = get(&b);
                (old.join().unwrap_or_else(|_| Err("This version could not be read".into())), new)
            });
            let (mut old, new) = (old?, new?);
            if !wanted() {
                return Ok(None);
            }
            if aligned {
                let m = known.unwrap_or_else(|| align(&old.topo, &mut new.probe()));
                old = Arc::new(old.moved(&m)?);
            }
            let diff = compare(&old, &new, noise, BUDGET);
            let places = regions(&diff, diff.noise_floor());
            Ok(wanted().then(|| {
                let materials = material_changes(&old.materials, &new.materials);
                (new, Found { old, diff: Arc::new(diff), regions: places, picked: None, materials })
            }))
        };
        self.work("compare", job, move |s, r, _| {
            if !s.still(my) {
                return;
            }
            s.busy = None;
            match r {
                Ok(Some((model, found))) => s.show_found(model, found),
                Ok(None) => {}
                Err(e) => {
                    s.stop_compare();
                    s.complain(e);
                }
            }
        });
    }

    fn show_found(&mut self, model: Arc<Model>, found: Found) {
        let (d, tol) = (found.diff.clone(), found.diff.noise_floor());
        self.show_version(model.clone());
        self.viewer.set_diff(Some((found.old.clone(), d.clone())));
        // Same geometry but other materials: show the materials, or the change would be invisible.
        let painted = !found.materials.is_empty() && d.max_dev <= tol && found.old.scene.is_some() && model.scene.is_some();
        self.set(|l| {
            if l.shade == Shade::Original && blended(l.mode) {
                l.shade = Shade::Studio;
            }
            (l.tol, l.range, l.exaggerate) = (tol, d.max_dev.max(tol * 2.), 1.);
            if painted {
                (l.shade, l.mode) = (Shade::Original, Mode::Swipe);
            }
        });
        self.blink_at = self.now;
        self.readout = None;
        if let Some(c) = &mut self.compare {
            c.found = Some(found);
        }
    }

    pub fn set_tolerance(&mut self, tol: f64) {
        const PAUSE: Duration = Duration::from_millis(120);
        let Some(d) = self.found().map(|f| f.diff.clone()) else { return };
        self.set(|l| (l.tol, l.range) = (tol, d.max_dev.max(tol * 1.01)));
        self.region_ticket += 1;
        let my = self.region_ticket;
        self.later(PAUSE, move |s| {
            if s.region_ticket != my {
                return;
            }
            let shown = d.clone();
            s.work(
                "places",
                move || regions(&d, tol),
                move |s, r, _| {
                    if let Some(f) = s.found_mut().filter(|f| Arc::ptr_eq(&f.diff, &shown)) {
                        (f.regions, f.picked) = (r, None);
                    }
                },
            );
        });
    }

    /// Goes to one of the changes.
    pub fn go_region(&mut self, i: usize) {
        let Some(f) = self.found_mut() else { return };
        let Some(r) = f.regions.get(i).cloned() else { return };
        f.picked = Some(i);
        self.viewer.focus(&r);
    }
    pub fn step_region(&mut self, by: isize) {
        let Some(f) = self.found().filter(|f| !f.regions.is_empty()) else { return };
        let n = f.regions.len() as isize;
        let to = match f.picked {
            Some(i) => i as isize + by,
            None if by > 0 => 0,
            None => n - 1,
        };
        self.go_region(to.rem_euclid(n) as usize);
    }
    pub fn picked(&self) -> Option<(usize, &Region)> {
        let f = self.found()?;
        f.picked.map(|i| (i, &f.regions[i]))
    }

    /// The exact distance from a point on one version to the other one, positive outside of it.
    pub fn distance(&self, p: V3, on: &Arc<Model>) -> Option<f64> {
        let (f, new) = (self.found()?, self.model.as_ref()?);
        let other = if Arc::ptr_eq(on, &f.old) { new } else { &f.old };
        Some(other.probe().at(p, f64::INFINITY).d)
    }

    pub fn set_mode(&mut self, m: Mode) {
        let was = self.look().mode;
        // Stacked halves of a tall screen fit as they are.
        if m != was && (m == Mode::Side || was == Mode::Side) && !self.viewer.stacked() {
            let mut to = self.viewer.camera.pose;
            to.dist *= if m == Mode::Side { HALF } else { 1. / HALF };
            self.viewer.camera.go(to, false);
        }
        self.playing = None;
        self.blink_at = self.now;
        self.viewer.blink_old = false;
        self.set(|l| {
            l.mode = m;
            if l.shade == Shade::Original && blended(m) {
                l.shade = Shade::Studio;
            }
            if matches!(m, Mode::Morph | Mode::Overlay) {
                l.blend = 0.5;
            }
        });
    }
    pub fn set_shade(&mut self, shade: Shade) {
        let comparing = self.comparing();
        self.set(|l| {
            l.shade = shade;
            if shade == Shade::Original && comparing && blended(l.mode) {
                l.mode = Mode::Swipe;
            }
        });
    }
    /// The shadings that this model has.
    pub fn shades(&self) -> Vec<Shade> {
        let painted = self.model.as_ref().is_some_and(|m| m.scene.is_some());
        // The model's own materials come first.
        let own = painted.then_some(Shade::Original);
        own.into_iter().chain(Shade::ALL.iter().copied().filter(|s| *s != Shade::Original)).collect()
    }
    pub fn cycle_shade(&mut self, by: isize) {
        let l = self.shades();
        let at = l.iter().position(|s| *s == self.look().shade).unwrap_or(0) as isize;
        self.set_shade(l[(at + by).rem_euclid(l.len() as isize) as usize]);
    }

    /// Selects the next older or newer version.
    pub fn step_version(&mut self, by: isize, tx: &mut Tx) {
        let at = self.revisions.iter().position(|r| matches!(self.old_side(), Some(Side::Commit(h)) if *h == r.hash));
        let to = match at {
            Some(i) => i as isize + by,
            None if by > 0 => 0,
            None => return,
        };
        if to < 0 {
            return self.stop_compare();
        }
        if let Some(hash) = self.revisions.get(to as usize).map(|r| r.hash.clone()) {
            tx.scroll_into_view(format!("rev-{hash}"));
            let (old, new) = self.current_sides(to as usize);
            self.compare(old, new, false, false);
        }
    }
    /// What the commit of a version changed, unless it is the first one.
    pub fn commit_sides(&self, i: usize) -> Option<(Side, Side)> {
        Some((Side::Commit(self.revisions.get(i + 1)?.hash.clone()), Side::Commit(self.revisions[i].hash.clone())))
    }
    /// What selecting a version compares: that version with the open file.
    pub fn current_sides(&self, i: usize) -> (Side, Side) {
        (Side::Commit(self.revisions[i].hash.clone()), Side::Work)
    }
    pub fn compares(&self, (old, new): &(Side, Side)) -> bool {
        self.compare.as_ref().is_some_and(|c| c.old == *old && c.new == *new)
    }
    /// Compares these, or stops when they are compared already.
    pub fn toggle_compare(&mut self, sides: (Side, Side)) {
        if self.compares(&sides) { self.stop_compare() } else { self.compare(sides.0, sides.1, false, false) }
    }

    pub fn hold(&mut self, on: bool) {
        self.viewer.hold_old = on && self.comparing();
    }
    pub fn measure(&mut self) {
        self.measuring = !self.measuring;
        self.points.clear();
        self.readout = None;
    }
    pub fn play(&mut self) {
        self.playing = if self.playing.is_none() { Some(self.now) } else { None };
    }

    /// Everything as it was at first, except what belongs to the open comparison.
    pub fn reset_look(&mut self) {
        self.set(|l| *l = Look { tol: l.tol, range: l.range, dark: l.dark, mode: l.mode, ..Look::default() });
    }
    pub fn take_picture(&mut self, what: Capture) {
        if self.model.is_some() {
            self.captures += 1;
            self.capture = Some((self.captures, what));
        }
    }
}
