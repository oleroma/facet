//! A column of models: those of a repository in their folders, its pull requests, releases and builds, or what is in a
//! folder or a zip. The one on the left and the one on the right are the same.

use super::bits::{Kit, More, NOTHING};
use super::{bundles, commits, github as hub};
use crate::column::{Choosing, Column, Hand};
use crate::icons;
use crate::state::{State, Tab};
use crate::theme::*;
use crate::words::int;
use facet_library::archive::in_zip;
use facet_library::commit::{self, in_commit};
use facet_library::tree::{Folder, address_in, find_models, folder_tree, holds_path, name_of, repo_name};
use facet_library::{Fresh, RepoModels, github};
use rune::{DragPayload, El, Icon, Key, TextEdit, Tx, col, el, icon, row, text};
use std::f32::consts::FRAC_PI_2;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// A search shows this many models at most, so that typing stays quick in a repository of any size.
const MOST_FOUND: usize = 200;
/// A list with up to this many models starts with every folder open; a bigger one shows only the way to the open file.
const OPEN_ALL: usize = 200;

pub fn find_key(hand: Hand) -> &'static str {
    match hand {
        Hand::Left => "find-left",
        Hand::Right => "find-right",
    }
}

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
    /// The chosen model's path.
    at: Option<String>,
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
    column: &'a Column,
    /// Names the list among those whose folders were opened or closed.
    within: String,
    /// Every folder starts open.
    all: bool,
    at: Option<&'a str>,
}

impl Shape<'_> {
    fn walk(&self, f: Folder, depth: usize, out: &mut Vec<Leaf>) {
        for x in f.folders {
            let open = self.column.folded(&self.within, &x.path).unwrap_or_else(|| self.all || self.at.is_some_and(|at| holds_path(&x.path, at)));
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
    pub fn rows(&self, hand: Hand) -> Option<Rc<Rows>> {
        let c = self.column(hand);
        let t = c.tree.as_ref()?;
        let find = c.find.text.trim();
        let mut h = DefaultHasher::new();
        (std::sync::Arc::as_ptr(t) as usize, find, self.chosen(hand), c.fold_count).hash(&mut h);
        let key = h.finish();
        if let Some(r) = c.rows.borrow().as_ref().filter(|r| r.key == key) {
            return Some(r.clone());
        }
        let searching = !find.is_empty();
        let mut found = if searching { find_models(&t.paths, find) } else { t.paths.clone() };
        let n = found.len();
        if searching {
            found.truncate(MOST_FOUND);
        }
        let at = self.chosen_path(hand);
        let shape = Shape { column: c, within: within(&t.root, searching), all: searching || t.paths.len() <= OPEN_ALL, at: at.as_deref() };
        let mut leaves = vec![];
        shape.walk(folder_tree(&found), 0, &mut leaves);
        let mut note = |yes: bool, words: String| {
            if yes {
                leaves.push(Leaf::Note(words));
            }
        };
        note(searching && n == 0, "No model with that name.".into());
        note(!searching && n == 0, "There are no 3D models here.".into());
        note(searching && n > MOST_FOUND, format!("Showing the first {MOST_FOUND}. Type more to narrow it down."));
        note(t.cut, "There is too much here to list completely.".into());
        let rows = Rc::new(Rows { key, leaves, at, found: searching.then_some(n) });
        *c.rows.borrow_mut() = Some(rows.clone());
        Some(rows)
    }

    fn searched(&mut self, hand: Hand) {
        let c = self.column_mut(hand);
        c.mark = 0;
        c.unfold_found();
    }
    fn move_mark(&mut self, hand: Hand, by: isize, tx: &mut Tx) {
        let Some(rows) = self.rows(hand).filter(|r| r.found.is_some()) else { return };
        let last = rows.models().count().saturating_sub(1);
        let c = self.column_mut(hand);
        c.mark = c.mark.min(last).saturating_add_signed(by).min(last);
        if let Some(p) = rows.models().nth(c.mark) {
            tx.scroll_into_view(model_key(hand, p));
        }
    }
    fn open_marked(&mut self, hand: Hand, tx: &mut Tx) {
        let c = self.column(hand);
        let Some((rows, t)) = self.rows(hand).filter(|r| r.found.is_some()).zip(c.tree.clone()) else { return };
        if let Some(p) = rows.models().nth(c.mark).or(rows.models().last()) {
            self.choose(hand, &address_in(&t.root, p));
            // This gives the keyboard back to the picture, whose keys are single letters.
            tx.blur();
        }
    }
}

pub fn model_key(hand: Hand, path: &str) -> String {
    format!("{hand:?} {path}")
}

/// What is in a column, from its name down.
pub fn column(s: &State, k: &Kit, hand: Hand) -> El {
    let c = s.column(hand);
    // Without anything to show in it, the column is the place to choose something.
    let choose = c.choosing == Choosing::Repository || (c.tree.is_none() && c.opening.is_none());
    let list = |inside: Vec<El>| col().key("list").w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).children(inside));
    let body: Vec<El> = match &c.opening {
        _ if choose => vec![list(hub::repositories(s, k, hand)).key("choose")],
        Some(o) => vec![list(match &o.error {
            None => vec![k.loading()],
            Some(e) => {
                let repo = o.repo.clone().unwrap_or_default();
                let again = k.line(None, "Try again").on_press(move |s: &mut State| s.open_again(hand));
                let token = k.line(None, "Use another token").on_press(move |s: &mut State, tx: &mut Tx| s.ask_token(&repo, tx));
                vec![k.problem(e.clone()), row().w_full().justify_center().flex_wrap().gap(8.).py(8.).child(again).child(token)]
            }
        })],
        None => shown(s, k, hand),
    };
    let whole = col().key(format!("{hand:?} column")).clip().child(who(s, k, hand, choose)).children(body);
    match hand {
        Hand::Left => whole.fill(k.t.panel),
        Hand::Right => whole.w_full().grow(1.).min_h(0.),
    }
}

fn who(s: &State, k: &Kit, hand: Hand, choose: bool) -> El {
    let (t, c) = (&k.t, s.column(hand));
    let tree = c.tree.as_ref().filter(|_| c.opening.is_none());
    let name = match (&c.opening, tree) {
        (Some(o), _) => o.name.clone(),
        (None, Some(x)) => repo_name(&x.root),
        (None, None) => "Repositories".into(),
    };
    let sign = match tree {
        Some(x) if in_zip(&x.root) => &icons::FILE_ARCHIVE,
        Some(x) if x.head.is_none() && !github::on_github(&x.root) => &icons::FOLDER,
        _ => &icons::REPO,
    };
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
        .child(text(name.clone()).font(bold(13.)).color(t.ink).truncate().shrink())
        .child(icon(&icons::CHEVRON_DOWN, 14.).color(t.soft))
        .on_press(move |s: &mut State| s.column_mut(hand).choosing = if choose { Choosing::Nothing } else { Choosing::Repository });
    let button = match tree {
        Some(x) if in_commit(&x.root) => button.help(commit::place_of(&x.root).root),
        Some(x) => button.help(x.root.clone()),
        None => button,
    };
    // Dragging the name onto the other column makes the two trade places.
    let grab = |e: El| e.on_drag_payload(move |s: &State| s.can_swap().then(|| DragPayload::new(hand))).drag_preview_label(name.clone());
    let line = grab(row().w_full().min_h(k.pick(45., 54.)).px(8.).gap(6.).items_center()).child(grab(button));
    let Some(x) = tree.filter(|_| !choose) else { return line };
    let line = line.child(k.soft(int(x.paths.len())).grow(1.));
    if !s.can_swap() {
        return line;
    }
    line.child(k.ico(&icons::SWAP, "Swap the columns", false).on_press(State::swap))
}

/// The branch and the commit that show. It opens the list of others.
fn place(s: &State, k: &Kit, hand: Hand, x: &RepoModels) -> Option<El> {
    let (t, open) = (&k.t, s.column(hand).choosing == Choosing::Commit);
    let short = |hash: &str| hash.chars().take(7).collect::<String>();
    let (name, hash) = match &x.head {
        Some(h) => (h.branch.clone(), short(&h.commit)),
        None if github::on_github(&x.root) => (github::ref_name(&github::place_of(&x.root).at), String::new()),
        None => return None,
    };
    // Anything but the files as they are now has to stand out.
    let old = in_commit(&x.root);
    let (ink, soft) = if old { (t.changed, t.changed) } else { (t.ink, t.soft) };
    let e = row()
        .key("place")
        .h(k.pick(28., 38.))
        .mx(8.)
        .mb(8.)
        .px(9.)
        .gap(7.)
        .items_center()
        .radius(7.)
        .border(1., if old { t.changed } else { t.line })
        .fill(if old {
            t.changed.alpha(0.12)
        } else if open {
            t.hover
        } else {
            NOTHING
        })
        .hover_fill(if old { t.changed.alpha(0.2) } else { t.hover })
        .expanded(open)
        .label("Branch and commit")
        .help(if old { "The repository as it was at this commit. Your files are not touched." } else { "Show another branch or commit" })
        .child(icon(&icons::GIT_BRANCH, 14.).color(soft))
        .child(text(name.clone()).font(medium(13.)).color(ink).truncate().shrink())
        .children((!hash.is_empty() && hash != name).then(|| text(hash).font(mono(12.)).color(soft)))
        .child(el().grow(1.))
        .child(icon(&icons::CHEVRON_DOWN, 13.).color(soft))
        .on_press(move |s: &mut State| s.choose_commit(hand));
    Some(e)
}

/// The lists of what is in the column.
fn shown(s: &State, k: &Kit, hand: Hand) -> Vec<El> {
    let c = s.column(hand);
    let Some(t) = &c.tree else { return vec![] };
    let repo = c.slug();
    let tab = if repo.is_some() { c.tab } else { Tab::Files };
    let mut out: Vec<El> = place(s, k, hand, t).into_iter().collect();
    if c.choosing == Choosing::Commit {
        out.push(k.rule().key("rule"));
        out.extend(commits::list(s, k, hand, t));
        return out;
    }
    if repo.is_some() {
        const TABS: [(Tab, &str); 4] = [(Tab::Files, "Files"), (Tab::Pulls, "Pulls"), (Tab::Releases, "Releases"), (Tab::Builds, "Builds")];
        out.push(el().key("tabs").w_full().px(8.).child(k.seg(&TABS, |x| x == tab, move |s: &mut State, t| s.column_mut(hand).set_tab(t))));
    }
    let hint = match tab {
        Tab::Files => "Find a model",
        Tab::Pulls => "Find a pull request",
        Tab::Releases => "Find in releases",
        Tab::Builds => "Find in builds",
    };
    let of: fn(&mut State) -> &mut TextEdit = match hand {
        Hand::Left => |s| &mut s.left.find,
        Hand::Right => |s| &mut s.right.find,
    };
    let (frame, field) = k.find(find_key(hand), &c.find, hint, of);
    let field = field.on_input_change(move |s: &mut State, _| s.searched(hand)).on_submit(move |s: &mut State, tx| s.open_marked(hand, tx));
    let field = field.on_input_key(move |s: &mut State, e, tx| {
        match e.key {
            Key::Down => s.move_mark(hand, 1, tx),
            Key::Up => s.move_mark(hand, -1, tx),
            Key::Escape if s.column(hand).find.text.is_empty() => tx.blur(),
            Key::Escape => {
                s.column_mut(hand).find = Default::default();
                s.searched(hand);
            }
            _ => return false,
        }
        true
    });
    out.push(frame.key("search").mx(8.).mt(8.).mb(2.).child(field));
    out.push(match (tab, repo) {
        (Tab::Files, _) | (_, None) => files(s, k, hand),
        (tab, Some(repo)) => bundles::list(s, k, hand, &repo, tab),
    });
    out
}

fn files(s: &State, k: &Kit, hand: Hand) -> El {
    let (Some(t), Some(rows)) = (&s.column(hand).tree, s.rows(hand)) else { return el() };
    let (names, lines, kit, root) = (rows.clone(), rows.clone(), *k, t.root.clone());
    let list = col().key("files").w_full().virtual_rows(
        rows.leaves.len(),
        k.pick(26., 44.),
        move |_: &State, i| match names.leaves.get(i) {
            Some(Leaf::Folder { path, .. }) => format!("folder {path}").into(),
            Some(Leaf::Model { path, .. }) => model_key(hand, path).into(),
            _ => format!("note {i}").into(),
        },
        move |s: &State, i| match lines.leaves.get(i) {
            Some(l) => leaf_row(s, &kit, hand, &root, l, &lines, 0),
            None => el(),
        },
    );
    let list = list.virtual_rows_version(rows.key);
    let tally = rows.found.filter(|n| *n > 0).map(|n| k.soft(format!("{} of {}", int(n), int(t.paths.len()))).px(10.).py(8.));
    col().key(format!("list {}", t.root)).w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).child(list).children(tally))
}

fn leaf_row(s: &State, k: &Kit, hand: Hand, root: &str, l: &Leaf, rows: &Rows, deeper: usize) -> El {
    let (t, c) = (&k.t, s.column(hand));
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
                .on_press(move |s: &mut State| s.column_mut(hand).fold(&within, &path, !open))
        }
        Leaf::Model { depth, path } => {
            let address = address_in(root, path);
            let on = rows.at.as_ref() == Some(path) || s.chosen(hand) == Some(&address);
            let marked = rows.found.is_some() && rows.models().nth(c.mark).or(rows.models().last()) == Some(path);
            let fresh = c.changes.as_ref().filter(|c| c.root == root).and_then(|c| c.files.get(path));
            let ink = match fresh {
                Some(Fresh::New) => t.add,
                Some(Fresh::Changed) => t.changed,
                Some(Fresh::Gone) => t.del,
                None if on => t.ink,
                None => t.soft,
            };
            let about = match fresh {
                Some(Fresh::New) => format!("{path}\nNot committed yet"),
                Some(Fresh::Changed) if in_commit(root) => format!("{path}\nNot the same as the current file"),
                Some(Fresh::Changed) => format!("{path}\nChanged since the last commit"),
                Some(Fresh::Gone) => format!("{path}\nNot among the current files"),
                None => path.clone(),
            };
            let name = text(name_of(path).to_string()).font(if on { medium(13.) } else { TEXT }).color(ink).truncate().shrink();
            let name = if fresh.is_none() { name.group_color(t.ink) } else { name };
            // Only what is on the right is told by color, since the main file is the one that everything else belongs to.
            let mark = if on && hand == Hand::Right { t.del } else { t.soft };
            leaf(k, depth + deeper, false)
                .w_full()
                .fill(if on { t.hover } else { NOTHING })
                .when(marked, |e| e.border(1., t.faint))
                .help(about)
                .child(el().w(14.))
                .child(icon(&icons::BOX, 15.).color(if on && hand == Hand::Left { t.ink } else { mark }))
                .child(name)
                .on_press(move |s: &mut State| s.choose(hand, &address))
        }
    }
}

/// The models of a zip among the releases or builds.
pub fn zip_models(s: &State, k: &Kit, hand: Hand, root: &str, paths: &[String], depth: usize, all: bool) -> Vec<El> {
    let at = paths.iter().find(|p| s.chosen(hand) == Some(&address_in(root, p)));
    let shape = Shape { column: s.column(hand), within: within(root, all), all: all || paths.len() <= OPEN_ALL, at: at.map(String::as_str) };
    let mut leaves = vec![];
    shape.walk(folder_tree(paths), 0, &mut leaves);
    // Only the folders of a search are kept apart, so nothing is marked here.
    let rows = Rows { key: 0, leaves: vec![], at: at.cloned(), found: all.then_some(0) };
    let key = |l: &Leaf| match l {
        Leaf::Folder { path, .. } => format!("folder {root}{path}"),
        Leaf::Model { path, .. } => format!("model {root}{path}"),
        Leaf::Note(words) => words.clone(),
    };
    leaves.iter().map(|l| leaf_row(s, k, hand, root, l, &rows, depth).key(key(l))).collect()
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
