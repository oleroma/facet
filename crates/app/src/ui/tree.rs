//! The panel on the left: a repository's models in their folders, its pull requests, releases and builds, or what is in a
//! zip.

use super::bits::{Kit, More, NOTHING};
use super::{bundles, github as hub};
use crate::icons;
use crate::state::{Side, State, Tab};
use crate::theme::*;
use crate::thumbs::{Advance, Going};
use crate::words::{int, plural};
use facet_library::archive::{self, in_zip};
use facet_library::tree::{Folder, address_in, find_models, folder_tree, holds_path, match_in, name_of, repo_name};
use facet_library::{Fresh, github, is_local};
use rune::{Align, El, Icon, Key, Tx, col, el, icon, row, text};
use std::f32::consts::FRAC_PI_2;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// A search shows this many models at most, so that typing stays quick in a repository of any size.
const MOST_FOUND: usize = 200;
/// A list with up to this many models starts with every folder open; a bigger one shows only the way to the open file.
const OPEN_ALL: usize = 200;
pub const FIND: &str = "find";

/// One line of a list of models.
#[derive(Clone)]
pub enum Leaf {
    Folder { depth: usize, name: String, path: String, open: bool },
    Model { depth: usize, path: String },
    Note(String),
}

/// The lines of the models in the panel, kept because most changes of the window leave them alone.
pub struct Rows {
    key: u64,
    pub leaves: Vec<Leaf>,
    /// The open model's path.
    at: Option<String>,
    /// The version of the open model in a zip.
    same: Option<String>,
    /// How many models a search found.
    found: Option<usize>,
}

impl Rows {
    pub fn models(&self) -> impl Iterator<Item = &String> {
        self.leaves.iter().filter_map(|l| if let Leaf::Model { path, .. } = l { Some(path) } else { None })
    }
}

/// What lists of models hang on to.
struct Shape<'a> {
    s: &'a State,
    /// Names the list among those whose folders were opened or closed.
    within: String,
    /// Every folder starts open.
    all: bool,
    at: Option<&'a str>,
}

impl Shape<'_> {
    fn walk(&self, f: Folder, depth: usize, out: &mut Vec<Leaf>) {
        for x in f.folders {
            let open = self.s.folded(&self.within, &x.path).unwrap_or_else(|| self.all || self.at.is_some_and(|at| holds_path(&x.path, at)));
            out.push(Leaf::Folder { depth, name: x.name.clone(), path: x.path.clone(), open });
            if open {
                self.walk(x, depth + 1, out);
            }
        }
        out.extend(f.models.into_iter().map(|path| Leaf::Model { depth, path }));
    }
}

fn within(root: &str, searching: bool) -> String {
    if searching { format!("found {root}") } else { root.into() }
}

impl State {
    pub fn rows(&self) -> Option<Rc<Rows>> {
        let t = self.tree.as_ref()?;
        let find = self.find.text.trim();
        let mut h = DefaultHasher::new();
        (std::sync::Arc::as_ptr(t) as usize, find, &self.file, self.repo.is_some(), self.fold_count).hash(&mut h);
        let key = h.finish();
        if let Some(r) = self.rows.borrow().as_ref().filter(|r| r.key == key) {
            return Some(r.clone());
        }
        let searching = !find.is_empty();
        let mut found = if searching { find_models(&t.paths, find) } else { t.paths.clone() };
        let n = found.len();
        if searching {
            found.truncate(MOST_FOUND);
        }
        let at = self.tree_at();
        let same = in_zip(&t.root).then(|| self.open_path()).flatten().filter(|_| at.is_none()).and_then(|p| match_in(&t.paths, &p).sure);
        let shape = Shape { s: self, within: within(&t.root, searching), all: searching || t.paths.len() <= OPEN_ALL, at: at.as_deref() };
        let mut leaves = vec![];
        shape.walk(folder_tree(&found), 0, &mut leaves);
        let mut note = |yes: bool, words: String| {
            if yes {
                leaves.push(Leaf::Note(words));
            }
        };
        note(searching && n == 0, "No model with that name.".into());
        note(!searching && n == 0, "This branch has no 3D models.".into());
        note(searching && n > MOST_FOUND, format!("Showing the first {MOST_FOUND}. Type more to narrow it down."));
        note(t.cut, "This repository is too big for GitHub to list completely.".into());
        let rows = Rc::new(Rows { key, leaves, at, same, found: searching.then_some(n) });
        *self.rows.borrow_mut() = Some(rows.clone());
        Some(rows)
    }

    /// Opens a model from the panel, which on a small screen makes room for it.
    pub fn open_model(&mut self, address: &str) {
        self.close_tree();
        if self.file.as_deref() != Some(address) {
            self.open_file(address);
        }
    }
    pub fn compare_old(&mut self, address: &str) {
        self.close_tree();
        self.compare(Side::File(address.into()), Side::Work, false, false);
    }

    /// Moves the keyboard to the search.
    pub fn go_find(&mut self, tx: &mut Tx) {
        self.hub.browsing = false;
        let n = self.find.text.len();
        (self.find.anchor, self.find.focus) = (0, n);
        tx.focus(FIND, false);
    }
    fn searched(&mut self) {
        self.mark = 0;
        self.unfold_found();
    }
    fn move_mark(&mut self, by: isize, tx: &mut Tx) {
        let Some(rows) = self.rows().filter(|r| r.found.is_some()) else { return };
        let last = rows.models().count().saturating_sub(1);
        self.mark = self.mark.min(last).saturating_add_signed(by).min(last);
        if let Some(p) = rows.models().nth(self.mark) {
            tx.scroll_into_view(model_key(p));
        }
    }
    fn open_marked(&mut self, tx: &mut Tx) {
        let Some((rows, t)) = self.rows().filter(|r| r.found.is_some()).zip(self.tree.clone()) else { return };
        if let Some(p) = rows.models().nth(self.mark).or(rows.models().last()) {
            self.open_model(&address_in(&t.root, p));
            // This gives the keyboard back to the picture, whose keys are single letters.
            tx.blur();
        }
    }
}

pub fn model_key(path: &str) -> String {
    format!("model {path}")
}

pub fn panel(s: &State, k: &Kit) -> El {
    // Without anything to show in it, the panel is the place to choose something.
    let choose = s.hub.browsing || (s.tree.is_none() && s.opening.is_none());
    let list = |inside: Vec<El>| col().key("list").w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).children(inside));
    let body: Vec<El> = match (&s.opening, &s.tree) {
        _ if choose => vec![list(hub::repositories(s, k)).key("choose")],
        (Some(o), _) => vec![list(match &o.error {
            None => vec![k.loading()],
            Some(e) => {
                let repo = o.repo.clone().unwrap_or_default();
                let again = k.line(None, "Try again").on_press(State::open_again);
                let token = k.line(None, "Use another token").on_press(move |s: &mut State, tx: &mut Tx| s.ask_token(&repo, tx));
                vec![k.problem(e.clone()), row().w_full().justify_center().flex_wrap().gap(8.).py(8.).child(again).child(token)]
            }
        })],
        _ => shown(s, k),
    };
    col().key("tree").fill(k.t.panel).clip().child(who(s, k, choose)).children(body)
}

fn who(s: &State, k: &Kit, choose: bool) -> El {
    let t = &k.t;
    let tree = s.tree.as_ref().filter(|_| s.opening.is_none());
    let name = match (&s.opening, tree) {
        (Some(o), _) => o.name.clone(),
        (None, Some(x)) => repo_name(&x.root),
        (None, None) => "Repositories".into(),
    };
    let sign = if tree.is_some_and(|x| in_zip(&x.root)) { &icons::FILE_ARCHIVE } else { &icons::REPO };
    let button = row()
        .key("who")
        .h(k.pick(32., 42.))
        .px(8.)
        .gap(7.)
        .min_w(0.)
        .shrink()
        .items_center()
        .radius(7.)
        .expanded(choose)
        .fill(if choose { t.hover } else { NOTHING })
        .hover_fill(t.hover)
        .child(icon(sign, 16.).color(t.soft))
        .child(text(name).font(bold(13.)).color(t.ink).truncate().shrink())
        .child(icon(&icons::CHEVRON_DOWN, 14.).color(t.soft))
        .on_press(move |s: &mut State| s.hub.browsing = !choose);
    let button = match tree {
        Some(x) => button.help(x.root.clone()),
        None => button,
    };
    let line = row().w_full().min_h(k.pick(45., 54.)).px(8.).gap(6.).items_center().justify_between().child(button);
    match tree.filter(|_| !choose) {
        Some(x) => line.children(beside(s, k, &x.root, x.paths.len())),
        None => line,
    }
}

/// Beside the name: the branch on GitHub, or how many models there are and the button that draws their previews.
fn beside(s: &State, k: &Kit, root: &str, count: usize) -> Option<El> {
    if github::on_github(root) {
        return (s.tab == Tab::Files).then(|| branch(s, k, root));
    }
    if !is_local(root) {
        return None;
    }
    let running = s.thumbs.advance.as_ref().is_some_and(|a| a.root == root && a.state == Going::Running);
    const WHY: &str = "Render the previews of every version in this repository now, so that they show at once later";
    let prepare = (!running).then(|| k.ico(&icons::IMAGE_DOWN, "Render all previews", false).help(WHY).on_press(State::prepare_repo));
    Some(row().grow(1.).items_center().justify_between().child(k.soft(int(count))).children(prepare))
}
fn branch(s: &State, k: &Kit, root: &str) -> El {
    let t = &k.t;
    let repo = github::repo_at(root);
    row()
        .key(format!("branch {repo}"))
        .h(k.pick(28., 36.))
        .px(8.)
        .gap(4.)
        .min_w(0.)
        .shrink()
        .items_center()
        .radius(7.)
        .border(1., t.line)
        .fill(if s.hub.branching { t.hover } else { NOTHING })
        .hover_fill(t.hover)
        .label("Branch")
        .child(icon(&icons::GIT_BRANCH, 13.).color(t.soft))
        .child(k.soft(github::ref_name(&github::place_of(root).at)).truncate().shrink())
        .child(icon(&icons::CHEVRON_DOWN, 13.).color(t.soft))
        .on_press(move |s: &mut State| {
            s.hub.branching = !s.hub.branching;
            if s.hub.branching {
                s.load_branches(&repo);
            }
        })
}
fn branches(s: &State, k: &Kit, root: &str) -> El {
    let (repo, now) = (github::repo_at(root), github::place_of(root).at);
    let one = |b: &String| {
        let (repo, at, on) = (repo.clone(), b.clone(), *b == now);
        let words = text(github::ref_name(b)).font(TEXT).color(k.t.ink).truncate().grow(1.).min_w(0.);
        let e = leaf(k, 0, false).w_full().key(b.clone()).child(icon(&icons::GIT_BRANCH, 14.).color(k.t.soft)).child(words);
        e.children(on.then(|| icon(&icons::CHECK, 15.).color(k.t.ink))).on_press(move |s: &mut State| {
            s.hub.branching = false;
            if !on {
                s.open_repo(&repo, Some(at.clone()), None);
            }
        })
    };
    let list = hub::results(k, s.hub.branches.get(&repo), "This repository has no branches.", one);
    col().key("branches").w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).children(list))
}

/// The lists of what is in the panel.
fn shown(s: &State, k: &Kit) -> Vec<El> {
    let Some(t) = &s.tree else { return vec![] };
    let repo = s.slug();
    let tab = if repo.is_some() { s.tab } else { Tab::Files };
    let mut out = vec![];
    if repo.is_some() {
        const TABS: [(Tab, &str); 4] = [(Tab::Files, "Files"), (Tab::Pulls, "Pulls"), (Tab::Releases, "Releases"), (Tab::Builds, "Builds")];
        out.push(el().w_full().px(8.).child(k.seg(&TABS, |x| x == tab, State::set_tab)));
    }
    if tab == Tab::Files && s.hub.branching && github::on_github(&t.root) {
        out.push(k.rule().mt(8.));
        out.push(branches(s, k, &t.root));
        return out;
    }
    let hint = match tab {
        Tab::Files => "Find a model",
        Tab::Pulls => "Find a pull request",
        Tab::Releases => "Find in releases",
        Tab::Builds => "Find in builds",
    };
    let job = s.thumbs.advance.as_ref().filter(|a| a.root == t.root && tab == Tab::Files);
    out.extend(job.map(|a| ahead(k, a)));
    let (frame, field) = k.find(FIND, &s.find, hint, |s| &mut s.find);
    let field = field.on_input_change(|s: &mut State, _| s.searched()).on_submit(|s: &mut State, tx| s.open_marked(tx)).on_input_key(|s: &mut State, e, tx| {
        match e.key {
            Key::Down => s.move_mark(1, tx),
            Key::Up => s.move_mark(-1, tx),
            Key::Escape if s.find.text.is_empty() => tx.blur(),
            Key::Escape => {
                s.find = Default::default();
                s.searched();
            }
            _ => return false,
        }
        true
    });
    out.push(frame.mx(8.).mt(8.).mb(2.).child(field));
    out.push(match (tab, repo) {
        (Tab::Files, _) | (_, None) => files(s, k),
        (tab, Some(repo)) => bundles::list(s, k, &repo, tab),
    });
    out
}

fn files(s: &State, k: &Kit) -> El {
    let (Some(t), Some(rows)) = (&s.tree, s.rows()) else { return el() };
    let (names, lines, kit, root) = (rows.clone(), rows.clone(), *k, t.root.clone());
    let list = col().key("files").w_full().virtual_rows(
        rows.leaves.len(),
        k.pick(26., 44.),
        move |_: &State, i| match names.leaves.get(i) {
            Some(Leaf::Folder { path, .. }) => format!("folder {path}").into(),
            Some(Leaf::Model { path, .. }) => model_key(path).into(),
            _ => format!("note {i}").into(),
        },
        move |s: &State, i| match lines.leaves.get(i) {
            Some(l) => leaf_row(s, &kit, &root, l, &lines, 0),
            None => el(),
        },
    );
    let list = list.virtual_rows_version(rows.key);
    let tally = rows.found.filter(|n| *n > 0).map(|n| k.soft(format!("{} of {}", int(n), int(t.paths.len()))).px(10.).py(8.));
    col().key(format!("list {}", t.root)).w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).child(list).children(tally))
}

fn leaf_row(s: &State, k: &Kit, root: &str, l: &Leaf, rows: &Rows, deeper: usize) -> El {
    let t = &k.t;
    match l {
        Leaf::Note(words) => k.note(words.clone()),
        Leaf::Folder { depth, name, path, open } => {
            let (within, path, open) = (within(root, rows.found.is_some()), path.clone(), *open);
            leaf(k, depth + deeper, false)
                .w_full()
                .expanded(open)
                .child(turn(k, open))
                .child(icon(&icons::FOLDER, 15.).color(t.soft).group_color(t.ink))
                .child(text(name.clone()).font(TEXT).color(t.soft).group_color(t.ink).truncate().shrink())
                .on_press(move |s: &mut State| s.fold(&within, &path, !open))
        }
        Leaf::Model { depth, path } => {
            let address = address_in(root, path);
            let on = rows.at.as_ref() == Some(path) || s.file.as_ref() == Some(&address);
            let marked = rows.found.is_some() && rows.models().nth(s.mark).or(rows.models().last()) == Some(path);
            let fresh = s.changes.as_ref().filter(|c| c.root == root).and_then(|c| c.files.get(path));
            let ink = match fresh {
                Some(Fresh::New) => t.add,
                Some(Fresh::Changed) => t.changed,
                None if on => t.ink,
                None => t.soft,
            };
            let about = match fresh {
                Some(Fresh::New) => format!("{path}\nNot committed yet"),
                Some(Fresh::Changed) => format!("{path}\nChanged since the last commit"),
                None => path.clone(),
            };
            let name = text(name_of(path).to_string()).font(if on { medium(13.) } else { TEXT }).color(ink).truncate().shrink();
            let name = if fresh.is_none() { name.group_color(t.ink) } else { name };
            let (open, old) = (address.clone(), address.clone());
            let e = leaf(k, depth + deeper, false)
                .fill(if on { t.hover } else { NOTHING })
                .when(marked, |e| e.border(1., t.faint))
                .help(about)
                .child(el().w(14.))
                .child(icon(&icons::BOX, 15.).color(if on { t.ink } else { t.soft }))
                .child(name)
                .on_press(move |s: &mut State| s.open_model(&open));
            tagged(k, e, versus(s, k, &address, rows.same.as_ref() == Some(path), move |s| s.compare_old(&old)))
        }
    }
}

/// The models of a zip among the releases or builds.
pub fn zip_models(s: &State, k: &Kit, root: &str, paths: &[String], depth: usize, all: bool) -> Vec<El> {
    let at = paths.iter().find(|p| s.file.as_ref() == Some(&address_in(root, p)));
    let same = s.open_path().filter(|_| at.is_none()).and_then(|p| match_in(paths, &p).sure);
    let shape = Shape { s, within: within(root, all), all: all || paths.len() <= OPEN_ALL, at: at.map(String::as_str) };
    let mut leaves = vec![];
    shape.walk(folder_tree(paths), 0, &mut leaves);
    // Only the folders of a search are kept apart, so nothing is marked here.
    let rows = Rows { key: 0, leaves: vec![], at: at.cloned(), same, found: all.then_some(0) };
    let key = |l: &Leaf| match l {
        Leaf::Folder { path, .. } => format!("folder {root}{path}"),
        Leaf::Model { path, .. } => format!("model {root}{path}"),
        Leaf::Note(words) => words.clone(),
    };
    leaves.iter().map(|l| leaf_row(s, k, root, l, &rows, depth).key(key(l))).collect()
}

/// The frame of a line in the panel.
pub fn leaf(k: &Kit, depth: usize, two: bool) -> El {
    const STEP: f32 = 14.;
    let e = row().min_w(0.).gap(6.).pl(4. + depth as f32 * STEP).pr(8.).items_center().radius(6.).hover_fill(k.t.raise).hover_group();
    if two { e.min_h(k.pick(42., 54.)).py(4.) } else { e.h(k.pick(26., 44.)) }
}
/// The arrow of something that opens and closes.
pub fn turn(k: &Kit, open: bool) -> El {
    icon(&icons::CHEVRON_RIGHT, 14.).color(k.t.soft).rotate(if open { FRAC_PI_2 } else { 0. })
}
fn tagged(k: &Kit, line: El, tag: Option<El>) -> El {
    match tag {
        Some(tag) => row().w_full().h(k.pick(26., 44.)).items_center().child(line.grow(1.)).child(tag),
        None => line.w_full(),
    }
}
/// The mark of the old side of a comparison, or the button that starts one.
pub fn versus(s: &State, k: &Kit, address: &str, offer: bool, compare: impl Fn(&mut State) + 'static) -> Option<El> {
    let t = &k.t;
    let tag = |words: &str, ink, fill| {
        row().key(words.to_string()).h(k.pick(24., 34.)).px(k.pick(9., 12.)).mx(4.).center().radius(6.).fill(fill).child(text(words.to_string()).font(bold(12.)).color(ink))
    };
    if s.is_old(address) {
        return Some(tag("Old", t.del, t.del.alpha(0.18)));
    }
    offer.then(|| tag("Compare", t.on_accent, t.accent).help("Compare it with the open model").on_press(compare))
}

/// A line with a second one below its name: a release, a build, a zip or a pull request.
pub struct Entry {
    pub key: String,
    pub depth: usize,
    /// Whether what is in it shows, if there can be anything.
    pub open: Option<bool>,
    pub icon: &'static Icon,
    pub color: rune::Color,
    pub title: String,
    pub about: String,
    pub bad: bool,
    pub off: bool,
    pub on: bool,
    /// How much of a download is here, from 0 to 1.
    pub busy: Option<f32>,
}

pub fn entry(k: &Kit, p: Entry, act: impl Fn(&mut State) + 'static, after: impl IntoIterator<Item = El>) -> El {
    let t = &k.t;
    let about = text(p.about).font(SMALL).color(if p.bad { t.del } else { t.soft });
    let bar = p.busy.map(|f| {
        let f = f.clamp(0., 1.);
        row().w_full().h(3.).mt(4.).radius(2.).fill(t.line).child(el().h(3.).w_frac(f).radius(2.).fill(t.ink))
    });
    let words = col()
        .grow(1.)
        .min_w(0.)
        .child(text(p.title.clone()).font(medium(13.)).color(t.ink).truncate().w_full())
        .child(if p.bad { about.wrap() } else { about.truncate().w_full() })
        .children(bar);
    let line = leaf(k, p.depth, true)
        .grow(1.)
        .disabled(p.off)
        .opacity(if p.off { 0.5 } else { 1. })
        .fill(if p.on { t.hover } else { NOTHING })
        .label(p.title)
        .child(p.open.map_or_else(|| el().w(14.), |o| turn(k, o)))
        .child(icon(p.icon, 16.).color(p.color))
        .child(words)
        .on_press(act);
    row().key(p.key).w_full().items_center().child(line).children(after)
}

/// How far the previews of the whole repository are.
fn ahead(k: &Kit, a: &Advance) -> El {
    let t = &k.t;
    // Until every history is read, the number of versions is a guess that only grows.
    let versions = if a.total > 0 { a.done as f32 / a.total as f32 } else { (a.models == a.of) as u8 as f32 };
    let share = if a.of > 0 { a.models as f32 / a.of as f32 * versions } else { 1. };
    let ready = a.done - a.left;
    let words = match a.state {
        Going::Done if a.total == 0 => "No versions to render".into(),
        Going::Done => format!("{} {} ready", plural(ready, "preview"), if ready == 1 { "is" } else { "are" }),
        Going::Stopped => format!("Stopped at {} of {}", int(a.done), int(a.total)),
        Going::Running => format!("Rendering previews, {} of {}{}", int(a.done), int(a.total), if a.models < a.of { "+" } else { "" }),
    };
    let left = if a.left > 0 { format!(", {} left out", int(a.left)) } else { String::new() };
    let words = text(words + &left).font(SMALL).color(t.soft).wrap().align(Align::Start).grow(1.).min_w(0.);
    let words = if a.left > 0 { words.help("These versions are too large, cannot be read, or are not on this computer") } else { words };
    let (name, state) = match a.state {
        Going::Running => ("Stop", a.state),
        Going::Stopped => ("Continue", a.state),
        Going::Done => ("Hide", a.state),
    };
    let button = el().px(7.).py(2.).radius(5.).hover_fill(t.hover).child(text(name).font(SMALL).color(t.ink)).on_press(move |s: &mut State| match state {
        Going::Running => s.thumbs.stop(),
        Going::Stopped => s.prepare_repo(),
        Going::Done => s.thumbs.advance = None,
    });
    let bar = row().w_full().h(2.).fill(t.line).children((a.state != Going::Done).then(|| el().h(2.).w_frac(share.clamp(0., 1.)).fill(t.add)));
    col().key("ahead").w_full().mt(4.).child(row().w_full().pl(12.).pr(8.).py(7.).gap(8.).items_center().child(words).child(button)).child(bar)
}

pub fn is_from(s: &State, source: &str) -> bool {
    s.file.as_ref().is_some_and(|f| in_zip(f) && archive::zip_place(f).0 == source)
}
