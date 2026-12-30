//! The small pictures of versions: found in the cache, or made by a few threads. The versions on screen come first;
//! after them, all the versions of a repository that someone asked to have ready in advance.

use crate::state::{Line, State};
use crate::work::Source;
use facet_engine::diff::{Diff, MOST_REGIONS, compare, regions};
use facet_engine::model::Model;
use facet_library::{Library, Res, Revision, github, tree::address_in};
use facet_view::gpu::Kit;
use facet_view::painter::{Changed, HEIGHT, Painter, WIDTH};
use rune::Pixels;
use rune::compose::GpuHandle;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const MB: u64 = 1024 * 1024;
/// Bigger versions wait until someone selects them. Those on GitHub have to be downloaded first.
const LIMIT: u64 = 80 * MB;
const REMOTE_LIMIT: u64 = 20 * MB;
const TOO_LARGE: &str = "Large file. Select it to load.";
/// Files being worked on together stay below this, because a worker needs many times the size of its files.
const IN_FLIGHT: u64 = 160 * MB;
/// Workers give their memory back after this long without work.
const IDLE: Duration = Duration::from_secs(15);
/// How many of the next versions to search for one that a worker has half ready.
const LOOK_AHEAD: usize = 12;
/// Triangles to spend on a comparison; more would not show at this size.
const BUDGET: usize = 8_000;
/// Pictures that stay ready to draw.
const KEPT: usize = 60;
/// Raise the number whenever pictures should look different, or hold other facts.
const LOOK: &str = "t7";

fn workers() -> usize {
    if cfg!(target_os = "android") {
        return 1;
    }
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4)
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    First,
    Same,
    Topo,
    Changed,
    Failed,
}

/// What a version changed.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Facts {
    pub add: usize,
    pub del: usize,
    pub moved: usize,
    pub places: usize,
    pub kind: Kind,
}

#[derive(Clone)]
pub struct Made {
    pub facts: Facts,
    pub picture: Pixels,
}
type Done = Box<dyn FnOnce(&Res<Made>) + Send>;

fn key_of(now: &Revision, old: Option<&Revision>, smooth: bool) -> String {
    let before = old.map_or("first", |o| &o.blob[..o.blob.len().min(16)]);
    format!("{LOOK}{}-{}-{before}", if smooth { "s" } else { "" }, now.blob)
}
fn limit_of(root: &str) -> u64 {
    if github::on_github(root) { REMOTE_LIMIT } else { LIMIT }
}

/// A cached picture is the length of its facts, the facts as JSON, and the image.
fn pack(facts: &Facts, rgba: &[u8]) -> Res<Vec<u8>> {
    let facts = serde_json::to_vec(facts).map_err(|e| e.to_string())?;
    let mut out = (facts.len() as u32).to_be_bytes().to_vec();
    out.extend(facts);
    image::codecs::webp::WebPEncoder::new_lossless(&mut out).encode(rgba, WIDTH, HEIGHT, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    Ok(out)
}
fn unpack(d: &[u8]) -> Option<Made> {
    let (length, rest) = d.split_first_chunk::<4>()?;
    let (facts, picture) = rest.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    let image = image::load_from_memory_with_format(picture, image::ImageFormat::WebP).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    Some(Made { facts: serde_json::from_slice(facts).ok()?, picture: Pixels::from_rgba(w, h, image.into_raw()) })
}

#[derive(Clone)]
struct Job {
    key: String,
    root: String,
    now: Revision,
    old: Option<Revision>,
    smooth: bool,
    /// For a picture in advance: never download anything.
    local: bool,
}

impl Job {
    fn id(&self) -> (String, bool) {
        (self.key.clone(), self.local)
    }
    fn weight(&self) -> u64 {
        self.now.size + self.old.as_ref().map_or(0, |o| o.size)
    }
    fn needs(&self, blob: &str) -> bool {
        self.now.blob == blob || self.old.as_ref().is_some_and(|o| o.blob == blob)
    }
}

/// The card and what may be drawn on it.
struct Studio {
    gpu: GpuHandle,
    painter: Painter,
}

#[derive(Default)]
struct Queue {
    urgent: VecDeque<Job>,
    later: VecDeque<Job>,
    /// Who waits for a picture, whether it is drawn right now or still in line.
    dones: HashMap<(String, bool), Vec<Done>>,
    in_flight: u64,
    hands: usize,
    busy: usize,
    ready: bool,
}

/// Where the pictures are made.
pub struct Shop {
    lib: Arc<Library>,
    queue: Mutex<Queue>,
    wake: Condvar,
    studio: Mutex<Option<Studio>>,
    /// Whether the person is doing something that needs the whole computer.
    occupied: AtomicBool,
}

type Held = Vec<(String, Arc<Model>)>;

impl Shop {
    /// Takes the graphics card to draw with, or nothing once it is gone.
    pub fn open(&self, gpu: Option<(GpuHandle, Arc<Kit>)>) {
        let studio = gpu.and_then(|(gpu, kit)| gpu.with(|device, _| Painter::new(device, kit)).map(|painter| Studio { gpu, painter }));
        let ready = studio.is_some();
        *self.studio.lock().unwrap() = studio;
        self.queue.lock().unwrap().ready = ready;
        self.wake.notify_all();
    }
    pub fn occupy(&self, yes: bool) {
        if self.occupied.swap(yes, Relaxed) && !yes {
            self.wake.notify_all();
        }
    }

    /// Asks for a picture. One that is in line already is not drawn twice.
    fn make(self: &Arc<Self>, job: Job, done: Done) {
        let mut q = self.queue.lock().unwrap();
        let id = job.id();
        if let Some(d) = q.dones.get_mut(&id) {
            return d.push(done);
        }
        let mut dones = vec![done];
        if job.local {
            q.later.push_back(job);
        } else {
            // The same one in advance goes first now.
            if let Some(i) = q.later.iter().position(|j| j.key == job.key) {
                q.later.remove(i);
                dones.extend(q.dones.remove(&(id.0.clone(), true)).unwrap_or_default());
            }
            q.urgent.push_back(job);
        }
        q.dones.insert(id, dones);
        if q.busy == q.hands && q.hands < workers() {
            q.hands += 1;
            let shop = self.clone();
            std::thread::Builder::new().name("previews".into()).spawn(move || shop.hand()).expect("a thread can start");
        }
        drop(q);
        self.wake.notify_all();
    }

    fn drop_jobs(&self, local: bool) {
        let gone: Vec<Done> = {
            let q = &mut *self.queue.lock().unwrap();
            let jobs: Vec<Job> = if local { q.later.drain(..).collect() } else { q.urgent.drain(..).collect() };
            jobs.iter().filter_map(|j| q.dones.remove(&j.id())).flatten().collect()
        };
        for d in gone {
            d(&Err(String::new()));
        }
    }

    /// The next job for a worker, best one that needs a version it already holds.
    fn choose(&self, q: &mut Queue, held: &Held) -> Option<Job> {
        let list = if q.urgent.is_empty() { &mut q.later } else { &mut q.urgent };
        let fits = |j: &&Job| q.in_flight == 0 || q.in_flight + j.weight() <= IN_FLIGHT;
        let near = || list.iter().take(LOOK_AHEAD).enumerate().filter(|(_, j)| fits(j));
        let at = near().find(|(_, j)| held.iter().any(|(blob, _)| j.needs(blob))).or_else(|| near().next())?.0;
        list.remove(at)
    }

    fn hand(self: Arc<Self>) {
        let mut held: Held = vec![];
        loop {
            let job = {
                let mut q = self.queue.lock().unwrap();
                loop {
                    let next = if q.ready && !self.occupied.load(Relaxed) { self.choose(&mut q, &held) } else { None };
                    if let Some(j) = next {
                        q.in_flight += j.weight();
                        q.busy += 1;
                        break j;
                    }
                    let (again, time) = self.wake.wait_timeout(q, IDLE).unwrap();
                    q = again;
                    if time.timed_out() {
                        held.clear();
                    }
                }
            };
            // A file that breaks a loader must not take the whole line of pictures with it.
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.draw(&job, &mut held)));
            let made = made.unwrap_or_else(|_| Err("The picture could not be drawn".into()));
            let dones = {
                let mut q = self.queue.lock().unwrap();
                q.in_flight -= job.weight();
                q.busy -= 1;
                q.dones.remove(&job.id()).unwrap_or_default()
            };
            self.wake.notify_all();
            for d in dones {
                d(&made);
            }
        }
    }

    fn version(&self, j: &Job, r: &Revision, held: &mut Held) -> Res<Arc<Model>> {
        if let Some((_, m)) = held.iter().find(|h| h.0 == r.blob) {
            return Ok(m.clone());
        }
        let limit = limit_of(&j.root);
        if r.size > limit {
            return Err(TOO_LARGE.into());
        }
        let m = Arc::new(Source::Commit { root: j.root.clone(), revision: r.clone() }.preview(&self.lib, j.local, limit, TOO_LARGE)?);
        held.push((r.blob.clone(), m.clone()));
        Ok(m)
    }

    fn draw(&self, j: &Job, held: &mut Held) -> Res<Made> {
        held.retain(|h| j.needs(&h.0));
        let now = self.version(j, &j.now, held)?;
        // The older version may not load; then the picture shows this one alone.
        let old = j.old.as_ref().and_then(|o| self.version(j, o, held).ok());
        let diff: Option<Arc<Diff>> = old.as_ref().map(|o| Arc::new(compare(o, &now, false, BUDGET)));
        let tol = diff.as_ref().map_or(0., |d| d.noise_floor());
        let places = diff.as_ref().map(|d| regions(d, tol)).unwrap_or_default();
        let shown = |f: fn(&Diff) -> usize| diff.as_ref().map_or(0, |d| f(d));
        let kind = match &diff {
            None if j.old.is_none() => Kind::First,
            None => Kind::Failed,
            Some(d) if d.identical => Kind::Same,
            Some(_) if places.is_empty() => Kind::Topo,
            Some(_) => Kind::Changed,
        };
        let facts = Facts { add: shown(|d| d.shown.added), del: shown(|d| d.shown.removed), moved: shown(|d| d.shown.moved), places: places.len(), kind };
        let change = old.zip(diff).filter(|(_, d)| !d.identical).map(|(old, diff)| Changed { old, diff, place: places.first(), tol });
        let rgba = {
            let mut studio = self.studio.lock().unwrap();
            let s = studio.as_mut().ok_or("The graphics card is not ready")?;
            let (gpu, painter) = (s.gpu.clone(), &mut s.painter);
            gpu.with(|device, queue| painter.paint(device, queue, &now, change, j.smooth)).flatten().ok_or("The picture could not be drawn")?
        };
        if let Err(e) = pack(&facts, &rgba).and_then(|d| self.lib.cache.put(&j.key, &d)) {
            eprintln!("A preview could not be kept: {e}");
        }
        Ok(Made { facts, picture: Pixels::from_rgba(WIDTH, HEIGHT, rgba) })
    }

    /// A picture from the cache, or a new one before all those in advance.
    fn soon(self: &Arc<Self>, job: Job, done: Done) {
        if let Some(made) = self.lib.cache.get(&job.key).and_then(|d| unpack(&d)) {
            return done(&Ok(made));
        }
        if job.now.size > limit_of(&job.root) {
            return done(&Err(TOO_LARGE.into()));
        }
        // It may be on its way in advance, which only fails for what is not on this computer.
        let mut q = self.queue.lock().unwrap();
        let id = (job.key.clone(), true);
        let running = q.dones.contains_key(&id) && !q.later.iter().any(|j| j.key == job.key);
        if let (true, Some(l)) = (running, q.dones.get_mut(&id)) {
            let shop = self.clone();
            l.push(Box::new(move |r| if r.is_ok() { done(r) } else { shop.make(job, done) }));
            return;
        }
        drop(q);
        self.make(job, done);
    }
}

#[derive(Clone)]
pub struct Thumb {
    pub facts: Option<Facts>,
    pub picture: Option<Pixels>,
    /// Why there is no picture.
    pub note: Option<String>,
    used: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Going {
    Running,
    Done,
    Stopped,
}

/// How far the pictures of a whole repository are.
#[derive(Clone, PartialEq, Debug)]
pub struct Advance {
    pub root: String,
    pub state: Going,
    /// Models whose versions are known.
    pub models: usize,
    pub of: usize,
    /// Versions.
    pub done: usize,
    pub total: usize,
    /// Versions without a picture: too large, unreadable or not downloaded.
    pub left: usize,
}

/// The pictures that the window has or waits for, by the commit or the address they show.
pub struct Thumbs {
    pub shop: Arc<Shop>,
    line: Line,
    have: HashMap<String, Thumb>,
    asked: std::collections::HashSet<String>,
    round: u64,
    uses: u64,
    pub advance: Option<Advance>,
    running: Arc<AtomicBool>,
}

impl Thumbs {
    pub fn new(line: Line, lib: Arc<Library>) -> Self {
        let shop = Shop { lib, queue: Mutex::default(), wake: Condvar::new(), studio: Mutex::default(), occupied: AtomicBool::new(false) };
        Thumbs { shop: Arc::new(shop), line, have: HashMap::new(), asked: Default::default(), round: 0, uses: 0, advance: None, running: Arc::default() }
    }
    pub fn get(&self, what: &str) -> Option<&Thumb> {
        self.have.get(what)
    }

    /// Another model was opened: forgets the pictures of the last one. Those being drawn are finished for the cache.
    pub fn forget(&mut self) {
        self.round += 1;
        self.have.clear();
        self.asked.clear();
        self.shop.drop_jobs(false);
    }

    /// Notes that a picture is on screen. Says whether it has to be asked for.
    fn wanted(&mut self, what: &str) -> bool {
        self.uses += 1;
        if let Some(t) = self.have.get_mut(what) {
            t.used = self.uses;
            if t.picture.is_some() || t.note.is_some() {
                return false;
            }
        }
        self.asked.insert(what.into())
    }
    fn show(&mut self, what: String, r: Res<Made>) {
        self.asked.remove(&what);
        self.uses += 1;
        let (facts, picture, note) = match r {
            Ok(m) => (Some(m.facts), Some(m.picture), None),
            Err(e) => (None, None, Some(if e.is_empty() { "No preview".into() } else { e })),
        };
        self.have.insert(what, Thumb { facts, picture, note, used: self.uses });
        // The facts stay, since they are small; a picture that left the screen long ago comes from the cache again.
        let mut drawn: Vec<u64> = self.have.values().filter(|t| t.picture.is_some()).map(|t| t.used).collect();
        if drawn.len() > KEPT {
            drawn.sort_unstable();
            let oldest = drawn[drawn.len() - KEPT];
            self.have.values_mut().filter(|t| t.used < oldest).for_each(|t| t.picture = None);
        }
    }

    fn ask(&mut self, what: String, find: impl FnOnce(&Library) -> Res<Job> + Send + 'static) {
        if rune::is_headless() || !self.wanted(&what) {
            return;
        }
        let (shop, line, round) = (self.shop.clone(), self.line.clone(), self.round);
        let run = move || {
            let done = move |r: &Res<Made>| {
                let r = r.clone();
                line.tell(move |s, _| {
                    if s.thumbs.round == round {
                        s.thumbs.show(what, r);
                    }
                });
            };
            match find(&shop.lib) {
                Ok(job) => shop.soon(job, Box::new(done)),
                Err(e) => done(&Err(e)),
            }
        };
        if let Err(e) = rune::task::spawn("preview", run) {
            eprintln!("A preview could not be asked for: {e}");
        }
    }

    pub fn stop(&mut self) {
        self.running.store(false, Relaxed);
        if let Some(a) = self.advance.as_mut().filter(|a| a.state == Going::Running) {
            a.state = Going::Stopped;
        }
        self.shop.drop_jobs(true);
    }

    /// Draws every version of every model that has no picture yet. Can be stopped, and goes on where it was.
    fn prepare(&mut self, root: String, paths: Vec<String>, smooth: bool) {
        self.stop();
        self.running = Arc::new(AtomicBool::new(true));
        let tally = Advance { root: root.clone(), state: Going::Running, models: 0, of: paths.len(), done: 0, total: 0, left: 0 };
        self.advance = Some(tally.clone());
        let going = Arc::new(Ahead {
            shop: self.shop.clone(),
            line: self.line.clone(),
            on: self.running.clone(),
            root,
            smooth,
            rest: Mutex::new(paths.into()),
            tally: Mutex::new((tally, Instant::now())),
            waiting: Mutex::new(0),
            changed: Condvar::new(),
        });
        let run = move || {
            std::thread::scope(|s| {
                for _ in 0..Ahead::READING {
                    s.spawn(|| going.read());
                }
            });
            going.finish();
        };
        std::thread::Builder::new().name("all previews".into()).spawn(run).expect("a thread can start");
    }
}

/// The work on the pictures of a whole repository.
struct Ahead {
    shop: Arc<Shop>,
    line: Line,
    on: Arc<AtomicBool>,
    root: String,
    smooth: bool,
    rest: Mutex<VecDeque<String>>,
    tally: Mutex<(Advance, Instant)>,
    waiting: Mutex<usize>,
    changed: Condvar,
}

impl Ahead {
    /// Models whose histories are read at the same time.
    const READING: usize = 2;
    /// Pictures waiting to be drawn. More would only take memory.
    const WAITING: usize = 24;
    /// Counting is cheap, drawing the count is not.
    const PAUSE: Duration = Duration::from_millis(200);

    fn count(&self, last: bool, f: impl FnOnce(&mut Advance)) {
        let mut t = self.tally.lock().unwrap();
        f(&mut t.0);
        if !self.on.load(Relaxed) || (!last && t.1.elapsed() < Self::PAUSE) {
            return;
        }
        t.1 = Instant::now();
        let (now, on) = (t.0.clone(), self.on.clone());
        self.line.tell(move |s, _| {
            if Arc::ptr_eq(&s.thumbs.running, &on) && on.load(Relaxed) {
                s.thumbs.advance = Some(now);
            }
        });
    }
    /// Waits until fewer than `n` pictures are in line, or it was stopped.
    fn wait_below(&self, n: usize) -> bool {
        let mut waiting = self.waiting.lock().unwrap();
        while *waiting >= n && self.on.load(Relaxed) {
            waiting = self.changed.wait(waiting).unwrap();
        }
        self.on.load(Relaxed)
    }

    fn read(self: &Arc<Self>) {
        while self.on.load(Relaxed) {
            let Some(path) = self.rest.lock().unwrap().pop_front() else { return };
            let h = self.shop.lib.history(&address_in(&self.root, &path));
            let versions = h.revisions;
            self.count(false, |t| (t.models, t.total) = (t.models + 1, t.total + versions.len()));
            for (i, now) in versions.iter().enumerate() {
                let old = versions.get(i + 1);
                let key = key_of(now, old, self.smooth);
                if self.shop.lib.cache.has(&key) {
                    self.count(false, |t| t.done += 1);
                } else if now.size > LIMIT {
                    self.count(false, |t| (t.done, t.left) = (t.done + 1, t.left + 1));
                } else {
                    if !self.wait_below(Self::WAITING) {
                        return;
                    }
                    *self.waiting.lock().unwrap() += 1;
                    let job = Job { key, root: self.root.clone(), now: now.clone(), old: old.cloned(), smooth: self.smooth, local: true };
                    let me = self.clone();
                    let done = move |r: &Res<Made>| {
                        me.count(false, |t| (t.done, t.left) = (t.done + 1, t.left + r.is_err() as usize));
                        *me.waiting.lock().unwrap() -= 1;
                        me.changed.notify_all();
                    };
                    self.shop.make(job, Box::new(done));
                }
            }
        }
    }
    fn finish(&self) {
        if self.wait_below(1) {
            self.count(true, |t| t.state = Going::Done);
        }
    }
}

impl State {
    /// Asks for the picture of a version, when its card comes near the screen.
    pub fn want_version(&mut self, i: usize) {
        let (Some(Ok(repo)), Some(now)) = (&self.repo, self.revisions.get(i)) else { return };
        let (old, smooth) = (self.revisions.get(i + 1).cloned(), self.look().smooth);
        let job = Job { key: key_of(now, old.as_ref(), smooth), root: repo.root.clone(), now: now.clone(), old, smooth, local: false };
        self.thumbs.ask(now.hash.clone(), move |_| Ok(job));
    }
    /// Asks for the picture of a model in a zip.
    pub fn want_model(&mut self, address: &str) {
        let (a, smooth) = (address.to_string(), self.look().smooth);
        self.thumbs.ask(address.into(), move |lib| {
            let now = lib.archives.version(&a)?;
            let root = facet_library::archive::root_of(&facet_library::archive::zip_place(&a).0);
            Ok(Job { key: key_of(&now, None, smooth), root, now, old: None, smooth, local: false })
        });
    }
    /// Has the pictures of every version of every model in this repository ready before they are needed.
    pub fn prepare_repo(&mut self) {
        let Some(t) = self.tree.clone().filter(|t| facet_library::is_local(&t.root)) else { return };
        // The open model first: its versions are the most likely to be looked at next.
        let at = self.tree_at();
        let (first, rest): (Vec<String>, Vec<String>) = t.paths.iter().cloned().partition(|p| Some(p) == at.as_ref());
        self.thumbs.prepare(t.root.clone(), first.into_iter().chain(rest).collect(), self.look().smooth);
    }
}

/// How many places a version changed, or that there are more than are counted.
pub fn places(n: usize) -> String {
    if n >= MOST_REGIONS { format!("{MOST_REGIONS}+ places") } else { crate::words::plural(n, "place") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_picture_comes_back_the_same() {
        let facts = Facts { add: 3, del: 0, moved: 12, places: 1, kind: Kind::Changed };
        let rgba: Vec<u8> = (0..WIDTH * HEIGHT * 4).map(|i| (i % 251) as u8).collect();
        let made = unpack(&pack(&facts, &rgba).unwrap()).unwrap();
        assert_eq!(made.facts, facts);
        assert!(unpack(&[0, 0, 1, 0, 7]).is_none());
    }
}
