//! The two columns of models. The one on the left holds the main file; what is chosen on the right is compared with it.

use crate::github::pull_key;
use crate::place::Panel;
use crate::state::{Opening, RightTab, Side, State, Tab};
use crate::ui::{Rows, find_key, model_key};
use facet_library::github::{self, Pull};
use facet_library::{RepoChanges, RepoModels, archive, commit, is_local, is_model, is_zip, tree};
use facet_view::Entry;
use rune::{TextEdit, Tx};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Hand {
    Left,
    Right,
}

/// What a column shows instead of its models.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Choosing {
    #[default]
    Nothing,
    /// Another repository, folder or file.
    Repository,
    /// A branch or a commit.
    Commit,
}

/// A repository, a folder or a zip, and how it is shown.
pub struct Column {
    pub tree: Option<Arc<RepoModels>>,
    pub changes: Option<RepoChanges>,
    pub opening: Option<Opening>,
    pub choosing: Choosing,
    /// What was chosen among the current files before a commit was, which may have another name there.
    home: Option<String>,
    pub tab: Tab,
    /// Folders and rows that were opened or closed by hand, by what they are in and their path.
    folds: HashMap<(String, String), bool>,
    /// Counts the changes of `folds`.
    pub fold_count: u64,
    pub rows: RefCell<Option<Rc<Rows>>>,
    pub find: TextEdit,
    /// The found model that Enter opens.
    pub mark: usize,
    pub find_repo: TextEdit,
    pub find_commit: TextEdit,
    /// Names what was asked for last. It stays with the column when the two change places.
    pub ticket: u64,
}

impl Default for Column {
    fn default() -> Self {
        Column {
            tree: None,
            changes: None,
            opening: None,
            choosing: Choosing::Nothing,
            home: None,
            tab: Tab::Files,
            folds: HashMap::new(),
            fold_count: 0,
            rows: RefCell::default(),
            find: TextEdit::default(),
            mark: 0,
            find_repo: TextEdit::default(),
            find_commit: TextEdit::default(),
            ticket: 0,
        }
    }
}

impl Column {
    /// The name on GitHub of the repository in it.
    pub fn slug(&self) -> Option<String> {
        let t = self.tree.as_ref()?;
        if github::on_github(&t.root) {
            return Some(github::repo_at(&t.root));
        }
        t.head.as_ref()?.web.as_ref()?.strip_prefix("https://github.com/").map(String::from)
    }
    /// The path of a model in the list.
    pub fn path_of(&self, address: &str) -> Option<String> {
        let t = self.tree.as_ref()?;
        t.paths.iter().find(|p| tree::address_in(&t.root, p) == address).cloned()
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
    /// A model opened from elsewhere must not stay hidden in a closed folder.
    fn unfold_to(&mut self, path: &str) {
        let Some(root) = self.tree.as_ref().map(|t| t.root.clone()) else { return };
        self.fold_count += 1;
        self.folds.retain(|(within, folder), open| *open || *within != root || !tree::holds_path(folder, path));
    }
    pub fn folded(&self, within: &str, path: &str) -> Option<bool> {
        self.folds.get(&(within.to_string(), path.to_string())).copied()
    }
    pub fn set_tab(&mut self, t: Tab) {
        if self.tab != t {
            (self.tab, self.find, self.mark) = (t, TextEdit::default(), 0);
        }
    }
    pub fn show_pull(&mut self, p: &Pull) {
        self.fold("", &pull_key(p), true);
    }
}

impl State {
    pub fn column(&self, hand: Hand) -> &Column {
        match hand {
            Hand::Left => &self.left,
            Hand::Right => &self.right,
        }
    }
    pub fn column_mut(&mut self, hand: Hand) -> &mut Column {
        match hand {
            Hand::Left => &mut self.left,
            Hand::Right => &mut self.right,
        }
    }
    /// The model that is chosen in a column.
    pub fn chosen(&self, hand: Hand) -> Option<&String> {
        match hand {
            Hand::Left => self.file.as_ref(),
            Hand::Right => self.against.as_ref(),
        }
    }
    /// The path of the chosen model in its column.
    pub fn chosen_path(&self, hand: Hand) -> Option<String> {
        let c = self.column(hand);
        // Git may write the way to the main file differently than the one who opened it.
        let told = || self.repo.as_ref()?.as_ref().ok().filter(|r| hand == Hand::Left && c.tree.as_ref().is_some_and(|t| t.root == r.root)).map(|r| r.rel.clone());
        c.path_of(self.chosen(hand)?).or_else(told)
    }

    /// Chooses a model: on the left it becomes the main file, on the right it is compared with that.
    pub fn choose(&mut self, hand: Hand, address: &str) {
        match hand {
            Hand::Left => {
                self.close_tree();
                if self.file.as_deref() != Some(address) {
                    self.switch_to(address);
                }
            }
            Hand::Right if self.file.is_none() => self.open_file(address),
            Hand::Right if self.against.as_deref() == Some(address) && self.compare.is_some() => self.stop_compare(),
            Hand::Right => {
                self.against = Some(address.into());
                self.compare_against();
            }
        }
    }

    /// Moves the keyboard to the search.
    pub fn go_find(&mut self, hand: Hand, tx: &mut Tx) {
        let c = self.column_mut(hand);
        c.choosing = Choosing::Nothing;
        (c.find.anchor, c.find.focus) = (0, c.find.text.len());
        tx.focus(find_key(hand), false);
    }
    /// Compares the main file with the model that is chosen on the right.
    pub fn compare_against(&mut self) {
        if let Some(a) = self.against.clone() {
            let fresh = is_local(&a);
            self.compare(Side::File(a), Side::Work, false, fresh);
        }
    }

    /// Shows a column, with its models on the right one.
    pub fn show_column(&mut self, hand: Hand) {
        match hand {
            Hand::Left => self.show_panel(Panel::Tree),
            Hand::Right => {
                self.right_tab = RightTab::Files;
                self.show_panel(Panel::History);
            }
        }
    }
    /// Turns the right column to its models, which at first are those on the left.
    pub fn show_files(&mut self) {
        self.right_tab = RightTab::Files;
        if self.right.tree.is_none() && self.right.opening.is_none() {
            (self.right.tree, self.right.changes) = (self.left.tree.clone(), self.left.changes.clone());
        }
    }

    // ---- What a column holds ----

    /// Begins something that will fill a column, and gives the ticket for it.
    pub fn next_ticket(&mut self, hand: Hand) -> u64 {
        self.tickets += 1;
        let mine = self.tickets;
        self.column_mut(hand).ticket = mine;
        mine
    }
    /// The column that still waits for this ticket.
    pub fn waits_for(&self, ticket: u64) -> Option<Hand> {
        [Hand::Left, Hand::Right].into_iter().find(|h| self.column(*h).ticket == ticket)
    }

    /// Opens what is at a path on this device in a column.
    pub fn open_in(&mut self, hand: Hand, path: &str) {
        if is_zip(path) {
            return self.open_zip(hand, path);
        }
        if std::path::Path::new(path).is_dir() {
            return self.open_folder(hand, path);
        }
        if hand == Hand::Left || self.file.is_none() || !is_model(path) {
            return self.open_file(path);
        }
        self.show_column(Hand::Right);
        self.list_around(Hand::Right, path);
        self.against = Some(path.into());
        self.compare_against();
    }
    fn open_folder(&mut self, hand: Hand, path: &str) {
        self.show_column(hand);
        let mine = self.next_ticket(hand);
        self.column_mut(hand).opening = Some(Opening { name: tree::repo_name(path), repo: None, error: None, at: None, path: None });
        let (lib, root) = (self.lib.clone(), path.to_string());
        self.work(
            "list",
            move || lib.models_in(&root),
            move |s, t, tx| {
                let Some(hand) = s.waits_for(mine) else { return };
                s.column_mut(hand).opening = None;
                match t {
                    Ok(t) => s.fill(hand, t, None, Entry::Fresh, tx),
                    Err(e) => s.complain(e),
                }
            },
        );
    }

    /// Lists the models around one, unless the column shows them already.
    pub fn list_around(&mut self, hand: Hand, address: &str) {
        self.column_mut(hand).choosing = Choosing::Nothing;
        if self.column(hand).path_of(address).is_some() {
            // Something else may have been on its way into it.
            self.next_ticket(hand);
            self.column_mut(hand).opening = None;
            return self.load_changes(hand);
        }
        let mine = self.next_ticket(hand);
        self.column_mut(hand).opening = None;
        let (lib, path, my) = (self.lib.clone(), address.to_string(), self.ticket);
        self.work(
            "models",
            move || lib.models(&path).ok(),
            move |s, t, tx| {
                let show = move |s: &mut State, tx: &mut Tx| {
                    let Some(hand) = s.waits_for(mine) else { return };
                    let c = s.column_mut(hand);
                    (c.tree, c.changes) = (t.map(Arc::new), None);
                    s.tree_changed(hand, tx);
                };
                // What is on the left belongs to the main file, so both change together.
                if hand == Hand::Left { s.once_shown(my, tx, show) } else { show(s, tx) }
            },
        );
    }

    /// Puts what was opened in a column, and chooses the model at `path` or the one that the other column's stands for.
    pub fn fill(&mut self, hand: Hand, t: RepoModels, path: Option<String>, entry: Entry, tx: &mut Tx) {
        let root = t.root.clone();
        let same = hand == Hand::Right && self.left.tree.as_ref().is_some_and(|l| l.root == root);
        let twin = || if hand == Hand::Right && !same { self.name_in(&t) } else { None };
        let only = || (t.paths.len() == 1 && self.model.is_none()).then(|| t.paths[0].clone());
        let next = path.or_else(twin).or_else(only).map(|p| tree::address_in(&root, &p));
        let c = self.column_mut(hand);
        (c.tree, c.changes, c.opening, c.choosing) = (Some(Arc::new(t)), None, None, Choosing::Nothing);
        c.set_tab(Tab::Files);
        self.tree_changed(hand, tx);
        match (hand, next) {
            (_, None) => self.show_column(hand),
            (Hand::Left, Some(a)) => self.load_file(&a, entry, |_, _| {}),
            (Hand::Right, Some(a)) if self.file.is_some() => {
                self.against = Some(a);
                self.compare_against();
            }
            (Hand::Right, Some(a)) => self.open_file(&a),
        }
    }

    /// The path of the main file in another list: the same one, one that it had before, or else one with the same name.
    fn name_in(&self, t: &RepoModels) -> Option<String> {
        let now = self.open_path()?;
        let before = self.revisions.iter().flat_map(|r| [Some(&r.path), r.from.as_ref()]).flatten();
        let known = std::iter::once(&now).chain(before).find(|p| t.paths.contains(p)).cloned();
        known.or_else(|| tree::match_in(&t.paths, &now))
    }

    pub fn tree_changed(&mut self, hand: Hand, tx: &mut Tx) {
        if hand == Hand::Left {
            self.keep_place();
        }
        self.load_changes(hand);
        self.column_mut(hand).mark = 0;
        self.reveal(hand, tx);
    }
    /// Makes sure that the chosen model can be seen in the list.
    pub fn reveal(&mut self, hand: Hand, tx: &mut Tx) {
        let at = self.chosen_path(hand);
        let c = self.column_mut(hand);
        if let Some(at) = at {
            c.unfold_to(&at);
            tx.scroll_into_view(model_key(hand, &at));
        }
    }

    pub fn load_changes(&mut self, hand: Hand) {
        let Some(root) = self.column(hand).tree.as_ref().filter(|t| t.head.is_some()).map(|t| t.root.clone()) else { return };
        let lib = self.lib.clone();
        let of = root.clone();
        self.work(
            "changes",
            move || lib.changes(&of).ok().flatten(),
            move |s, found, _| {
                // Both columns may show the same repository.
                for hand in [Hand::Left, Hand::Right] {
                    let c = s.column_mut(hand);
                    if c.tree.as_ref().is_some_and(|t| t.root == root) {
                        c.changes = found.clone();
                    }
                }
            },
        );
    }

    /// Looks again at the folders on this device, which may have changed.
    pub fn refresh_columns(&mut self) {
        for hand in [Hand::Left, Hand::Right] {
            let c = self.column(hand);
            let Some(t) = c.tree.clone().filter(|t| is_local(&t.root) && c.opening.is_none()) else { continue };
            let (lib, mine, root) = (self.lib.clone(), c.ticket, t.root.clone());
            // Git may ignore the open file, which is listed all the same.
            let file = self.chosen_path(hand).filter(|_| t.head.is_some()).map(|p| tree::address_in(&root, &p));
            let list = move || match file {
                Some(f) => lib.models(&f),
                None => lib.models_in(&root),
            };
            self.work("refresh", list, move |s, now, _| {
                if let (Some(hand), Ok(now)) = (s.waits_for(mine), now)
                    && now.root == t.root
                {
                    if now != *t {
                        s.column_mut(hand).tree = Some(Arc::new(now));
                    }
                    s.load_changes(hand);
                }
            });
        }
    }

    // ---- Branches and commits ----

    /// Shows the whole repository at a commit, only here: the files on disk stay as they are. Without one, back to those.
    pub fn go_to_commit(&mut self, hand: Hand, at: Option<(String, String)>) {
        self.column_mut(hand).choosing = Choosing::Nothing;
        let Some(t) = self.column(hand).tree.clone() else { return };
        if github::on_github(&t.root) {
            if let (Some((name, at)), path) = (at, self.chosen_path(hand)) {
                github::name_ref(&at, &name);
                self.open_repo(hand, &github::repo_at(&t.root), Some(at), path);
            }
            return;
        }
        let home = commit::home_of(&t.root);
        let root = match &at {
            Some((name, hash)) => {
                github::name_ref(hash, name);
                commit::root_of(&home, hash)
            }
            None => home,
        };
        let path = self.chosen_path(hand);
        let back = at.is_none();
        if !back && is_local(&t.root) {
            self.column_mut(hand).home = path.clone();
        }
        let mine = self.next_ticket(hand);
        let (lib, label) = (self.lib.clone(), at.map_or("the current files".into(), |a| a.0));
        self.work(
            "commit",
            move || lib.models_in(&root),
            move |s, r, tx| {
                let Some(hand) = s.waits_for(mine) else { return };
                match r {
                    Ok(t) => {
                        let is_there = |p: &String| t.paths.contains(p);
                        let home = s.column(hand).home.clone().filter(|p| back && is_there(p));
                        let there = home.or_else(|| path.clone().filter(is_there)).or_else(|| s.name_in(&t));
                        if let (Some(p), None) = (&path, &there) {
                            s.say(format!("{} is not in {label}", tree::name_of(p)));
                        }
                        s.fill(hand, t, there, Entry::Switched, tx);
                    }
                    Err(e) => s.complain(e),
                }
            },
        );
    }
    pub fn choose_commit(&mut self, hand: Hand) {
        let c = self.column_mut(hand);
        c.find_commit = TextEdit::default();
        c.choosing = if c.choosing == Choosing::Commit { Choosing::Nothing } else { Choosing::Commit };
        let root = c.tree.as_ref().map(|t| t.root.clone()).filter(|_| c.choosing == Choosing::Commit);
        if let Some(root) = root {
            self.load_places(&commit::home_of(&root));
        }
    }

    // ---- Trading places ----

    pub fn can_swap(&self) -> bool {
        self.right_tab == RightTab::Files && self.right.tree.is_some() && self.left.tree.is_some()
    }
    /// The columns trade places, so what was compared with becomes the main file, and its history loads.
    pub fn swap(&mut self) {
        if !self.can_swap() {
            return;
        }
        std::mem::swap(&mut self.left, &mut self.right);
        self.keep_place();
        if let Some(next) = self.against.take() {
            self.against = self.file.clone();
            self.switch_to(&next);
        }
    }

    /// The open model's path, for finding it elsewhere.
    pub fn open_path(&self) -> Option<String> {
        let f = self.file.as_ref()?;
        Some(self.chosen_path(Hand::Left).unwrap_or_else(|| {
            if github::on_github(f) {
                github::place_of(f).path
            } else if archive::in_zip(f) {
                archive::zip_place(f).1
            } else if commit::in_commit(f) {
                commit::place_of(f).path
            } else {
                tree::name_of(f).into()
            }
        }))
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    use crate::state::Line;
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// A window's state without the window, and a folder for it to look at.
    struct Desk {
        s: State,
        dir: PathBuf,
    }

    impl Desk {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("facet-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            // Windows gives a name that programs do not use themselves.
            let dir = PathBuf::from(dir.canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\"));
            let line = Line::default();
            let settings = dir.join("settings");
            Desk { s: State::new(line.clone(), crate::desktop::library(&settings, &line), settings), dir }
        }
        fn at(&self, path: &str) -> String {
            path.split('/').fold(self.dir.clone(), |at, name| at.join(name)).to_string_lossy().into_owned()
        }
        /// Writes a pyramid of this height.
        fn put(&self, path: &str, height: u32) {
            let points = [[0, 0, 0], [9, 0, 0], [0, 9, 0], [0, 0, height]];
            let faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
            let corner = |i: &usize| format!("vertex {} {} {}\n", points[*i][0], points[*i][1], points[*i][2]);
            let face = |f: &[usize; 3]| format!("facet normal 0 0 0\nouter loop\n{}endloop\nendfacet\n", f.iter().map(corner).collect::<String>());
            let path = self.dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("solid x\n{}endsolid x\n", faces.iter().map(face).collect::<String>())).unwrap();
        }
        fn git(&self, folder: &str, args: &[&str]) {
            let who = ["-c", "user.name=Ann", "-c", "user.email=a@example.com"];
            assert!(Command::new("git").args(who).args(args).current_dir(self.dir.join(folder)).status().unwrap().success());
        }
        /// Takes in what other threads report until this holds.
        fn until(&mut self, what: &str, done: impl Fn(&State) -> bool) {
            const LONGEST: Duration = Duration::from_secs(20);
            let start = Instant::now();
            while !done(&self.s) {
                assert!(start.elapsed() < LONGEST, "still waiting until {what}");
                match self.s.line.next() {
                    Some(report) => report(&mut self.s, &mut Tx::default()),
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        }
    }
    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    fn compared(s: &State, file: &str, with: &str) -> bool {
        s.comparing() && s.file.as_deref() == Some(file) && s.old_side() == Some(&Side::File(with.into()))
    }

    #[test]
    fn what_is_chosen_on_the_right_stays_and_can_trade_places_with_the_main_file() {
        let mut d = Desk::new("swap");
        ["one/a.stl", "one/b.stl", "two/c.stl"].iter().zip([5, 6, 7]).for_each(|(p, h)| d.put(p, h));
        let [a, b, c] = ["one/a.stl", "one/b.stl", "two/c.stl"].map(|p| d.at(p));
        d.s.open(&a);
        d.until("the folder of the main file is listed", |s| s.left.tree.as_ref().is_some_and(|t| t.paths == ["a.stl", "b.stl"]));
        d.s.open_in(Hand::Right, &c);
        d.until("the dropped file is compared", |s| compared(s, &a, &c) && s.right.tree.is_some());
        d.s.choose(Hand::Left, &b);
        d.until("the next main file is compared with it", |s| compared(s, &b, &c));
        d.s.swap();
        d.until("they have traded places", |s| compared(s, &c, &b));
        assert_eq!(d.s.left.tree.as_ref().unwrap().paths, ["c.stl"]);
        d.s.choose(Hand::Right, &b);
        assert!(d.s.against.is_none() && d.s.compare.is_none());
    }

    #[test]
    fn a_dropped_folder_opens_as_it_is_and_a_dropped_file_opens_its_repository() {
        let mut d = Desk::new("drop");
        d.put("repo/top.stl", 4);
        d.put("repo/parts/a.stl", 5);
        d.git("repo", &["init", "-q", "-b", "main"]);
        d.s.open(&d.at("repo/parts/a.stl"));
        d.until("the repository is listed", |s| s.left.tree.as_ref().is_some_and(|t| t.paths == ["parts/a.stl", "top.stl"]));
        d.s.open_in(Hand::Right, &d.at("repo/parts"));
        d.until("only the folder is listed", |s| s.right.tree.as_ref().is_some_and(|t| t.paths == ["a.stl"] && t.head.is_none()));
    }

    #[test]
    fn a_commit_shows_the_file_under_its_old_name_and_leaving_it_brings_the_new_one_back() {
        let mut d = Desk::new("commit");
        d.put("old.stl", 5);
        d.git("", &["init", "-q", "-b", "main"]);
        d.git("", &["add", "old.stl"]);
        d.git("", &["commit", "-qm", "one"]);
        d.git("", &["mv", "old.stl", "new.stl"]);
        d.git("", &["commit", "-qm", "two"]);
        d.s.open(&d.at("new.stl"));
        d.until("the history is there", |s| s.revisions.len() == 2 && s.left.tree.is_some());
        let first = d.s.revisions[1].hash.clone();
        d.s.go_to_commit(Hand::Left, Some(("one".into(), first.clone())));
        let shows = |s: &State, name: &str, old: bool| s.open_path().as_deref() == Some(name) && s.file.as_ref().is_some_and(|f| commit::in_commit(f) == old);
        d.until("the commit shows", |s| shows(s, "old.stl", true) && s.revisions.len() == 1);
        d.s.go_to_commit(Hand::Left, None);
        d.until("the current files are back", |s| shows(s, "new.stl", false) && s.revisions.len() == 2);
    }
}
