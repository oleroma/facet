//! The small pictures of versions: found in the cache, or made by a few threads when their cards are on screen.

use crate::state::{Line, Side, State};
use crate::work::Source;
use facet_engine::diff::{Diff, MOST_REGIONS, compare, regions};
use facet_engine::model::Model;
use facet_library::{Library, Res, Revision, github};
use facet_view::gpu::Kit;
use facet_view::painter::{Changed, HEIGHT, Painter, WIDTH};
use rune::Pixels;
use rune::compose::GpuHandle;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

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
const LOOK: &str = "t8";

fn workers() -> usize {
    if cfg!(target_os = "android") {
        return 1;
    }
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4)
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Compared with nothing.
    Plain,
    First,
    Same,
    Topo,
    Changed,
    Failed,
}

/// What the pictures of versions show.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Previews {
    /// The version alone.
    #[default]
    Plain,
    /// What its commit changed.
    Changed,
    /// How the open file differs from it. These are not kept, because that file changes.
    Compare,
}

/// What a picture says about the difference between two versions.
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
    shown: Revision,
    against: Against,
    smooth: bool,
}

/// What a version is compared with.
#[derive(Clone)]
enum Against {
    Nothing,
    /// The version before it, unless it is the first.
    Before(Option<Revision>),
    /// The open file, and a name for how it is now.
    Current(Arc<Model>, String),
}

impl Job {
    fn new(root: String, shown: Revision, against: Against, smooth: bool) -> Self {
        let other = match &against {
            Against::Nothing => "plain",
            Against::Before(None) => "first",
            Against::Before(Some(o)) => &o.blob[..o.blob.len().min(16)],
            Against::Current(_, name) => name,
        };
        let key = format!("{LOOK}{}-{}-{other}", if smooth { "s" } else { "" }, shown.blob);
        Job { key, root, shown, against, smooth }
    }
    fn before(&self) -> Option<&Revision> {
        match &self.against {
            Against::Before(o) => o.as_ref(),
            Against::Nothing | Against::Current(..) => None,
        }
    }
    /// Whether its picture stays right, so that it is worth keeping.
    fn lasts(&self) -> bool {
        !matches!(self.against, Against::Current(..))
    }
    fn weight(&self) -> u64 {
        self.shown.size + self.before().map_or(0, |o| o.size)
    }
    fn needs(&self, blob: &str) -> bool {
        self.shown.blob == blob || self.before().is_some_and(|o| o.blob == blob)
    }
}

/// The card and what may be drawn on it.
struct Studio {
    gpu: GpuHandle,
    painter: Painter,
}

#[derive(Default)]
struct Queue {
    line: VecDeque<Job>,
    /// Who waits for a picture, whether it is drawn right now or still in line.
    dones: HashMap<String, Vec<Done>>,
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
        if let Some(d) = q.dones.get_mut(&job.key) {
            return d.push(done);
        }
        q.dones.insert(job.key.clone(), vec![done]);
        q.line.push_back(job);
        if q.busy == q.hands && q.hands < workers() {
            q.hands += 1;
            let shop = self.clone();
            std::thread::Builder::new().name("previews".into()).spawn(move || shop.hand()).expect("a thread can start");
        }
        drop(q);
        self.wake.notify_all();
    }

    fn drop_jobs(&self) {
        let gone: Vec<Done> = {
            let q = &mut *self.queue.lock().unwrap();
            q.line.drain(..).filter_map(|j| q.dones.remove(&j.key)).flatten().collect()
        };
        for d in gone {
            d(&Err(String::new()));
        }
    }

    /// The next job for a worker, best one that needs a version it already holds.
    fn choose(&self, q: &mut Queue, held: &Held) -> Option<Job> {
        let list = &mut q.line;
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
                q.dones.remove(&job.key).unwrap_or_default()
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
        let m = Arc::new(Source::Commit { root: j.root.clone(), revision: r.clone() }.preview(&self.lib, limit, TOO_LARGE)?);
        held.push((r.blob.clone(), m.clone()));
        Ok(m)
    }

    fn draw(&self, j: &Job, held: &mut Held) -> Res<Made> {
        held.retain(|h| j.needs(&h.0));
        let shown = self.version(j, &j.shown, held)?;
        let (now, old) = match &j.against {
            Against::Current(now, _) => (now.clone(), Some(shown)),
            // The older version may not load; then the picture shows this one alone.
            Against::Before(o) => (shown, o.as_ref().and_then(|o| self.version(j, o, held).ok())),
            Against::Nothing => (shown, None),
        };
        let diff: Option<Arc<Diff>> = old.as_ref().map(|o| Arc::new(compare(o, &now, false, BUDGET)));
        let tol = diff.as_ref().map_or(0., |d| d.noise_floor());
        let places = diff.as_ref().map(|d| regions(d, tol)).unwrap_or_default();
        let shown = |f: fn(&Diff) -> usize| diff.as_ref().map_or(0, |d| f(d));
        let kind = match &diff {
            None => match j.against {
                Against::Nothing => Kind::Plain,
                Against::Before(None) => Kind::First,
                Against::Before(Some(_)) | Against::Current(..) => Kind::Failed,
            },
            Some(d) if d.identical => Kind::Same,
            Some(_) if places.is_empty() => Kind::Topo,
            Some(_) => Kind::Changed,
        };
        let facts = Facts { add: shown(|d| d.shown.added), del: shown(|d| d.shown.removed), moved: shown(|d| d.shown.moved), places: places.len(), kind };
        let change = old.zip(diff).filter(|(_, d)| !d.identical).map(|(old, diff)| Changed { old, diff, tol });
        let rgba = {
            let mut studio = self.studio.lock().unwrap();
            let s = studio.as_mut().ok_or("The graphics card is not ready")?;
            let (gpu, painter) = (s.gpu.clone(), &mut s.painter);
            gpu.with(|device, queue| painter.paint(device, queue, &now, change, j.smooth)).flatten().ok_or("The picture could not be drawn")?
        };
        if j.lasts()
            && let Err(e) = pack(&facts, &rgba).and_then(|d| self.lib.cache.put(&j.key, &d))
        {
            eprintln!("A preview could not be kept: {e}");
        }
        Ok(Made { facts, picture: Pixels::from_rgba(WIDTH, HEIGHT, rgba) })
    }

    /// A picture from the cache, or a new one.
    fn soon(self: &Arc<Self>, job: Job, done: Done) {
        if let Some(made) = job.lasts().then(|| self.lib.cache.get(&job.key)).flatten().and_then(|d| unpack(&d)) {
            return done(&Ok(made));
        }
        if job.shown.size > limit_of(&job.root) {
            return done(&Err(TOO_LARGE.into()));
        }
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

/// The pictures that the window has or waits for, by the commit or the address they show.
pub struct Thumbs {
    pub shop: Arc<Shop>,
    line: Line,
    have: HashMap<String, Thumb>,
    asked: std::collections::HashSet<String>,
    round: u64,
    uses: u64,
}

impl Thumbs {
    pub fn new(line: Line, lib: Arc<Library>) -> Self {
        let shop = Shop { lib, queue: Mutex::default(), wake: Condvar::new(), studio: Mutex::default(), occupied: AtomicBool::new(false) };
        Thumbs { shop: Arc::new(shop), line, have: HashMap::new(), asked: Default::default(), round: 0, uses: 0 }
    }
    pub fn get(&self, what: &str) -> Option<&Thumb> {
        self.have.get(what)
    }

    /// Changes whenever all pictures have to be asked for again.
    pub fn round(&self) -> u64 {
        self.round
    }

    /// Something else is to be shown: forgets the pictures of the last one. Those being drawn are finished for the cache.
    pub fn forget(&mut self) {
        self.round += 1;
        self.have.clear();
        self.asked.clear();
        self.shop.drop_jobs();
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
}

impl State {
    /// Asks for the picture of a version, when its card comes near the screen.
    pub fn want_version(&mut self, i: usize) {
        let (Some(Ok(repo)), Some(shown)) = (&self.repo, self.revisions.get(i).cloned()) else { return };
        let (root, smooth) = (repo.root.clone(), self.look().smooth);
        let before = self.revisions.get(i + 1).cloned();
        let current = self.wanted(&Side::Work);
        let (previews, models) = (self.prefs.previews, self.models.clone());
        self.thumbs.ask(shown.hash.clone(), move |lib| {
            let against = match previews {
                Previews::Plain => Against::Nothing,
                Previews::Changed => Against::Before(before),
                Previews::Compare => {
                    let w = current.ok_or("The open file is gone")?;
                    let model = models.get(&w.key, || w.source.read(lib, None).map(|m| Arc::new(m.0)))?;
                    Against::Current(model, w.key)
                }
            };
            Ok(Job::new(root, shown, against, smooth))
        });
    }
    pub fn set_previews(&mut self, p: Previews) {
        if self.prefs.previews != p {
            self.prefs.previews = p;
            self.keeper.change(move |prefs| prefs.previews = p);
            self.thumbs.forget();
        }
    }
    /// Asks for the picture of a model in a zip.
    pub fn want_model(&mut self, address: &str) {
        let (a, smooth) = (address.to_string(), self.look().smooth);
        self.thumbs.ask(address.into(), move |lib| {
            let now = lib.archives.version(&a)?;
            let root = facet_library::archive::root_of(&facet_library::archive::zip_place(&a).0);
            Ok(Job::new(root, now, Against::Nothing, smooth))
        });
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
