//! Everything the window knows, and how work in the background reports to it.

use crate::github::Hub;
use crate::launch::Launch;
use crate::place::Panel;
use crate::prefs::{Keeper, Panels, Prefs};
use crate::thumbs::Thumbs;
use crate::ui::Rows;
use crate::work::Models;
use facet_engine::diff::{Diff, Region};
use facet_engine::model::Model;
use facet_engine::scene::MaterialChange;
use facet_engine::vec::V3;
use facet_library::archive::{self, Archive};
use facet_library::{Library, NoRepo, Repo, RepoChanges, RepoModels, Revision, github, tree, watch::Watch};
use facet_view::{Look, Viewer};
use rune::{AppHandle, ImageCache, TextEdit, Tx};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

type Report = Box<dyn FnOnce(&mut State, &mut Tx) + Send>;

/// How other threads reach the window.
#[derive(Clone, Default)]
pub struct Line(Arc<Wire>);

#[derive(Default)]
struct Wire {
    window: OnceLock<AppHandle<State>>,
    /// Reports of the time before there was a window, or of a run without one.
    waiting: Mutex<VecDeque<Report>>,
}

impl Line {
    pub fn connect(&self, window: AppHandle<State>) {
        // Without a window nothing wakes up for a report, so `poll` collects them.
        if !rune::is_headless() {
            self.0.window.set(window).ok().expect("there is one window");
        }
    }
    pub fn window(&self) -> Option<&AppHandle<State>> {
        self.0.window.get()
    }
    pub fn tell(&self, f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
        match self.window() {
            Some(w) => w.update(f),
            None => self.0.waiting.lock().unwrap().push_back(Box::new(f)),
        }
    }
    pub fn next(&self) -> Option<Report> {
        self.0.waiting.lock().unwrap().pop_front()
    }
}

/// One side of a comparison.
#[derive(Clone, PartialEq, Debug)]
pub enum Side {
    /// The open file as it is now.
    Work,
    /// A commit, by its hash.
    Commit(String),
    /// A file of its own, by its address.
    File(String),
}

/// Two versions that are compared, or about to be.
pub struct Compare {
    pub old: Side,
    pub new: Side,
    pub aligned: bool,
    pub found: Option<Found>,
}

/// What a comparison found.
pub struct Found {
    pub old: Arc<Model>,
    pub diff: Arc<Diff>,
    pub regions: Vec<Region>,
    pub picked: Option<usize>,
    pub materials: Vec<MaterialChange>,
}

pub struct Busy {
    pub text: String,
}

pub struct Toast {
    pub text: String,
    pub bad: bool,
    id: u64,
}

/// A repository or a zip that is on its way into the panel, or could not get there.
pub struct Opening {
    pub name: String,
    /// Its name on GitHub.
    pub repo: Option<String>,
    pub error: Option<String>,
    pub at: Option<String>,
    pub path: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tab {
    Files,
    Pulls,
    Releases,
    Builds,
}

/// A zip in which the open model has to be pointed out, and the models that may be it.
pub struct Choosing {
    pub zip: Archive,
    pub paths: Vec<String>,
    pub close: Vec<String>,
    /// Shows every model in the zip.
    pub all: bool,
}

/// A zip or a model that was downloaded, or is being.
pub enum Opened {
    Loading(u64),
    Open(Vec<String>),
    Failed(String),
}

/// How far the surface under the pointer is from the other version.
#[derive(Clone, PartialEq)]
pub struct Readout {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub grows: Option<bool>,
}

/// A picture of the view to keep.
#[derive(Clone, Copy, PartialEq)]
pub enum Capture {
    Copy,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HistoryTab {
    Versions,
    Changes,
}

pub struct State {
    pub line: Line,
    pub lib: Arc<Library>,
    pub models: Arc<Models>,
    pub keeper: Keeper,
    pub prefs: Prefs,
    pub folder: PathBuf,
    /// The size of the window, in points.
    pub room: Cell<(f32, f32)>,

    pub launch: Launch,
    pub viewer: Viewer,
    began: Instant,
    /// When the picture was last tapped.
    pub tapped: f64,
    /// Whether the window's own parts are dark.
    pub scheme: Option<bool>,
    pub images: Option<ImageCache>,
    /// Seconds since the start, and what waits for a moment of it.
    pub now: f64,
    pub last_tick: f64,
    pub blink_at: f64,
    /// When the morph began to play.
    pub playing: Option<f64>,
    pub samples: (u32, u32),
    /// The last picture that was asked for, by its number.
    pub capture: Option<(u64, Capture)>,
    pub captures: u64,
    /// Why nothing can be drawn.
    pub no_gpu: Option<String>,

    pub file: Option<String>,
    /// Names the content of the open file among the models that are kept.
    pub work: String,
    pub model: Option<Arc<Model>>,
    pub load_time: Duration,
    pub watch: Option<Watch>,
    pub siblings: Vec<String>,
    /// The last file that was asked for, also while it loads.
    pub asked: Option<String>,

    pub repo: Option<Result<Repo, NoRepo>>,
    pub revisions: Arc<Vec<Revision>>,
    pub dirty: bool,
    pub truncated: bool,
    pub compare: Option<Compare>,
    pub history_tab: HistoryTab,
    pub thumbs: Thumbs,

    pub tree: Option<Arc<RepoModels>>,
    pub changes: Option<RepoChanges>,
    pub opening: Option<Opening>,
    /// The clone that the panel shows, and its name on GitHub.
    pub clone_of: Option<(String, String)>,
    pub tab: Tab,
    pub opened: HashMap<String, Opened>,
    pub choosing: Option<Choosing>,
    /// Folders and rows that were opened or closed by hand, by what they are in and their path.
    pub folds: HashMap<(String, String), bool>,
    /// Counts the changes of `folds`.
    pub fold_count: u64,
    pub rows: RefCell<Option<Rc<Rows>>>,
    pub find: TextEdit,
    /// The found model that Enter opens.
    pub mark: usize,
    pub hub: Hub,

    pub busy: Option<Busy>,
    pub toast: Option<Toast>,
    pub measuring: bool,
    pub points: Vec<V3>,
    pub readout: Option<Readout>,
    pub dropping: bool,
    /// The hue, saturation and value of a color being mixed.
    pub mixing: Option<[f64; 3]>,
    /// On a small screen the corner shows its first lines until it is tapped.
    pub brief: bool,
    /// The panel being dragged and its width before.
    pub grip: Option<(Panel, f32)>,

    pub ticket: u64,
    pub shown_ticket: u64,
    pub compare_ticket: Arc<std::sync::atomic::AtomicU64>,
    pub tree_ticket: u64,
    pub region_ticket: u64,
    /// Reports that wait until the model they belong to is there.
    pub waiting: Vec<Report>,
    toasts: u64,
}

impl State {
    pub fn new(line: Line, lib: Library, folder: PathBuf) -> Self {
        let prefs = Prefs::read(&folder);
        let mut viewer = Viewer::default();
        viewer.set_look(prefs.look.clone());
        let lib = Arc::new(lib);
        State {
            thumbs: Thumbs::new(line.clone(), lib.clone()),
            line,
            lib,
            models: Arc::default(),
            keeper: Keeper::new(folder.clone()),
            prefs,
            folder,
            room: Cell::new(if crate::platform::PHONE { (400., 800.) } else { crate::SIZE }),
            launch: Launch::default(),
            viewer,
            began: Instant::now(),
            tapped: 0.,
            scheme: None,
            images: None,
            now: 0.,
            last_tick: 0.,
            blink_at: 0.,
            playing: None,
            samples: (0, 0),
            capture: None,
            captures: 0,
            no_gpu: None,
            file: None,
            work: String::new(),
            model: None,
            load_time: Duration::ZERO,
            watch: None,
            siblings: vec![],
            asked: None,
            repo: None,
            revisions: Arc::default(),
            dirty: false,
            truncated: false,
            compare: None,
            history_tab: HistoryTab::Versions,
            tree: None,
            changes: None,
            opening: None,
            clone_of: None,
            tab: Tab::Files,
            opened: HashMap::new(),
            choosing: None,
            folds: HashMap::new(),
            fold_count: 0,
            rows: RefCell::default(),
            find: TextEdit::default(),
            mark: 0,
            hub: Hub::default(),
            busy: None,
            toast: None,
            measuring: false,
            points: vec![],
            readout: None,
            dropping: false,
            mixing: None,
            brief: true,
            grip: None,
            ticket: 0,
            shown_ticket: 0,
            compare_ticket: Arc::default(),
            tree_ticket: 0,
            region_ticket: 0,
            waiting: vec![],
            toasts: 0,
        }
    }

    /// Seconds since Facet began, for gestures.
    pub fn time(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    /// Runs `job` on another thread and `done` with its result here.
    pub fn work<T: Send + 'static>(&self, name: &'static str, job: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut State, T, &mut Tx) + Send + 'static) {
        let line = self.line.clone();
        let run = move || {
            let result = job();
            line.tell(move |s, tx| done(s, result, tx));
        };
        // A picture for a check has to be the same every time, so there is no racing for it.
        if rune::is_headless() {
            run();
        } else {
            std::thread::Builder::new().name(name.into()).spawn(run).expect("a thread can start");
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast(text.into(), false);
    }
    pub fn complain(&mut self, text: impl Into<String>) {
        self.toast(text.into(), true);
    }
    fn toast(&mut self, text: String, bad: bool) {
        const SHORT: Duration = Duration::from_millis(3500);
        const LONG: Duration = Duration::from_secs(9);
        self.toasts += 1;
        let id = self.toasts;
        self.toast = Some(Toast { text, bad, id });
        self.later(if bad { LONG } else { SHORT }, move |s| {
            if s.toast.as_ref().is_some_and(|t| t.id == id) {
                s.toast = None;
            }
        });
    }
    /// Does something after a while, or never in a run without a window.
    pub fn later(&self, wait: Duration, f: impl FnOnce(&mut State) + Send + 'static) {
        if rune::is_headless() {
            return;
        }
        let line = self.line.clone();
        rune::task::spawn_after("later", wait, move || line.tell(move |s, _| f(s))).expect("a timer can start");
    }

    // ---- What there is ----

    pub fn look(&self) -> &Look {
        self.viewer.look()
    }
    /// Changes the look, and remembers it.
    pub fn set(&mut self, f: impl FnOnce(&mut Look)) {
        let mut l = self.look().clone();
        f(&mut l);
        self.viewer.set_look(l.clone());
        self.prefs.look = l.clone();
        self.keeper.change(move |p| p.look = l);
    }

    pub fn found(&self) -> Option<&Found> {
        self.compare.as_ref()?.found.as_ref()
    }
    pub fn found_mut(&mut self) -> Option<&mut Found> {
        self.compare.as_mut()?.found.as_mut()
    }
    pub fn comparing(&self) -> bool {
        self.found().is_some()
    }
    pub fn regions(&self) -> &[Region] {
        self.found().map_or(&[], |f| &f.regions)
    }
    pub fn old_side(&self) -> Option<&Side> {
        self.compare.as_ref().map(|c| &c.old)
    }
    pub fn new_side(&self) -> &Side {
        self.compare.as_ref().map_or(&Side::Work, |c| &c.new)
    }
    pub fn is_old(&self, address: &str) -> bool {
        matches!(self.old_side(), Some(Side::File(a)) if a == address)
    }

    /// The name on GitHub of the repository in the panel.
    pub fn slug(&self) -> Option<String> {
        let t = self.tree.as_ref()?;
        if github::on_github(&t.root) {
            return Some(github::repo_at(&t.root));
        }
        self.clone_of.as_ref().filter(|c| c.0 == t.root).map(|c| c.1.clone())
    }
    /// The open file's path in the tree.
    pub fn tree_at(&self) -> Option<String> {
        let (t, file) = (self.tree.as_ref()?, self.file.as_ref()?);
        let listed = t.paths.iter().find(|p| tree::address_in(&t.root, p) == *file).cloned();
        listed.or_else(|| self.repo.as_ref()?.as_ref().ok().filter(|r| r.root == t.root).map(|r| r.rel.clone()))
    }
    /// The open model's path, for finding it in a zip.
    pub fn open_path(&self) -> Option<String> {
        let f = self.file.as_ref()?;
        Some(self.tree_at().unwrap_or_else(|| {
            if github::on_github(f) {
                github::place_of(f).path
            } else if archive::in_zip(f) {
                archive::zip_place(f).1
            } else {
                tree::name_of(f).into()
            }
        }))
    }

    /// A short name for one side of a comparison.
    pub fn side_name(&self, side: &Side) -> String {
        // What to call a version by where it is, unless it is a file of its own.
        let place = |a: &str| {
            if github::on_github(a) { Some(github::ref_name(&github::place_of(a).at)) } else { archive::in_zip(a).then(|| archive::label_of(a)) }
        };
        match side {
            Side::Work => self.file.as_deref().and_then(place).unwrap_or("Current file".into()),
            Side::Commit(hash) => hash.chars().take(7).collect(),
            Side::File(a) => place(a).unwrap_or_else(|| tree::name_of(a).into()),
        }
    }

    // ---- Panels ----

    /// Is this a screen without room for the picture and a panel on each side?
    pub fn small(&self) -> bool {
        let (w, h) = self.room.get();
        w <= 760. || h <= 500.
    }
    /// Is there no room for the picture and three panels?
    pub fn narrow(&self) -> bool {
        self.room.get().0 <= 1100.
    }
    fn panels(&self) -> Panels {
        self.prefs.panels.unwrap_or(Panels { tree: !self.small(), ..Panels::default() })
    }
    /// The panels to show. On a small screen the repository lies over the picture, and below it there is room for one.
    pub fn shown(&self) -> Panels {
        let (p, small) = (self.panels(), self.small());
        let tree = p.tree && self.has_tree();
        let view = p.view && (small || !(self.narrow() && tree));
        Panels { tree, view, history: p.history && !(small && (view || self.model.is_none())) }
    }
    /// Beside a file that is in no repository, the panel shows only when it is asked for.
    fn has_tree(&self) -> bool {
        self.tree.is_some() || self.opening.is_some() || self.file.is_none() || self.hub.browsing || self.small()
    }
    fn set_panels(&mut self, p: Panels) {
        self.prefs.panels = Some(p);
        self.keeper.change(move |x| x.panels = Some(p));
    }
    /// Opens a side panel. Without room for both, the repository and the settings take turns.
    pub fn show_panel(&mut self, which: Panel) {
        let (p, room) = (self.panels(), !self.narrow() && !self.small());
        self.set_panels(match which {
            Panel::Tree => Panels { tree: true, view: p.view && room, ..p },
            Panel::View => Panels { view: true, tree: p.tree && room, ..p },
            Panel::History => Panels { history: true, ..p },
        });
    }
    pub fn toggle(&mut self, which: Panel) {
        let (p, shown) = (self.panels(), self.shown());
        let on = !match which {
            Panel::Tree => shown.tree,
            Panel::View => shown.view,
            Panel::History => shown.history,
        };
        self.hub.browsing = which == Panel::Tree && on && !self.has_tree();
        let is = |k| which == k && on;
        self.set_panels(match which {
            _ if self.small() => Panels { history: if which == Panel::History { on } else { p.history }, view: is(Panel::View), tree: is(Panel::Tree) },
            Panel::History => Panels { history: on, ..p },
            _ if self.narrow() && on => Panels { view: is(Panel::View), tree: is(Panel::Tree), ..p },
            Panel::View => Panels { view: on, ..p },
            Panel::Tree => Panels { tree: on, ..p },
        });
    }
    /// On a small screen, makes room for what was chosen in the panel on the left.
    pub fn close_tree(&mut self) {
        if self.small() {
            self.set_panels(Panels { tree: false, ..self.panels() });
        }
    }
    pub fn close_view(&mut self) {
        if self.small() {
            self.set_panels(Panels { view: false, ..self.panels() });
        }
    }

    pub fn fold(&mut self, within: &str, path: &str, open: bool) {
        self.fold_count += 1;
        self.folds.insert((within.into(), path.into()), open);
    }
    /// A new search opens the folders that were closed in the last one.
    pub fn unfold_found(&mut self) {
        self.fold_count += 1;
        self.folds.retain(|(within, _), _| !within.starts_with("found "));
    }
    pub fn folded(&self, within: &str, path: &str) -> Option<bool> {
        self.folds.get(&(within.to_string(), path.to_string())).copied()
    }
}
