//! Opening files, repositories and zips.

use crate::place::Panel;
use crate::prefs::Panels;
use crate::state::{Busy, Choosing, Opened, Opening, Side, State, Tab};
use crate::thumbs::Previews;
use crate::work::Source;
use facet_library::archive::{self, Archive};
use facet_library::shelf::{self, Kept};
use facet_library::{History, NoRepo, github, is_local, is_model, is_zip, repo_of, tree, watch};
use facet_view::{Entry, Mode, Shade, Shape, Viewer};
use rune::Tx;
use std::sync::Arc;
use std::time::Instant;

const WEB: &str = "https://github.com/";
const NO_MODELS: &str = "This zip has no 3D models";

impl State {
    /// Opens a model, or a zip of them.
    pub fn open(&mut self, path: &str) {
        if is_zip(path) { self.open_zip(path) } else { self.open_file(path) }
    }

    pub fn open_file(&mut self, address: &str) {
        self.load_file(address, Entry::Fresh, |_, _| {});
    }
    /// Opens another model from the panel or the same folder. The camera stays, so that the two can be told apart.
    pub fn switch_to(&mut self, address: &str) {
        self.load_file(address, Entry::Switched, |_, _| {});
    }

    /// Reads a file and what belongs to it. `then` runs when the model is there.
    pub fn load_file(&mut self, address: &str, entry: Entry, then: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
        let name = tree::name_of(address).to_string();
        if !is_model(address) {
            return self.complain(format!("Facet cannot open {name}"));
        }
        let reload = entry == Entry::Again;
        self.ticket += 1;
        let my = self.ticket;
        self.waiting.clear();
        self.asked = Some(address.into());
        self.busy = Some(Busy { text: format!("Opening {name}") });

        let (lib, line, path) = (self.lib.clone(), self.line.clone(), address.to_string());
        let read = move || {
            let start = Instant::now();
            let up = if facet_engine::load::z_up(&facet_library::ending(&path)) { facet_engine::model::Up::Z } else { facet_engine::model::Up::Y };
            let early = |first| {
                line.tell(move |s, _| {
                    if s.ticket == my && !reload && s.shown_ticket != my {
                        s.leave_compare(entry);
                        s.viewer.set_model(Some(Shape::Early(Arc::new(first), up)), entry);
                    }
                })
            };
            let (model, id) = Source::File(path.clone()).read(&lib, Some(&early))?;
            Ok::<_, String>((Arc::new(model), format!("{path}|{id}"), start.elapsed()))
        };
        let path = address.to_string();
        self.work("open", read, move |s, r, tx| {
            if s.ticket != my {
                return;
            }
            s.busy = None;
            match r {
                Ok((model, key, time)) => {
                    s.show_file(path, model, key, entry, tx);
                    s.load_time = time;
                    then(s, tx);
                }
                Err(e) => s.complain(e),
            }
        });

        self.load_history(address, my);
        self.load_changes(address);
        if reload {
            return;
        }
        let (lib, path) = (self.lib.clone(), address.to_string());
        self.work("folder", move || lib.folder(&path).unwrap_or_default(), move |s, l, tx| s.once_shown(my, tx, move |s, _| s.siblings = l));
        // Models of releases, builds and pull requests leave the panel on the repository they belong to.
        if self.slug().is_some_and(|slug| repo_of(address) == Some(slug)) {
            return;
        }
        self.tree_ticket += 1;
        self.opening = None;
        let (mine, lib, path) = (self.tree_ticket, self.lib.clone(), address.to_string());
        let list = move || lib.models(&path).ok().flatten();
        self.work("models", list, move |s, t, tx| {
            s.once_shown(my, tx, move |s, tx| {
                if s.tree_ticket == mine {
                    s.tree = t.map(Arc::new);
                    s.tree_changed(tx);
                }
            })
        });
    }

    /// Runs something that belongs to a file that was opened: now, or when its model is there.
    fn once_shown(&mut self, ticket: u64, tx: &mut Tx, f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
        if self.shown_ticket == ticket {
            f(self, tx);
        } else if self.ticket == ticket {
            self.waiting.push(Box::new(f));
        }
    }

    /// Ends the comparison before another model shows.
    fn leave_compare(&mut self, entry: Entry) {
        if entry == Entry::Switched {
            // Side by side is seen from further away, and the next model starts without it.
            self.set_mode(Mode::Changes);
        }
        self.clear_compare();
    }

    fn show_file(&mut self, path: String, model: Arc<facet_engine::model::Model>, key: String, entry: Entry, tx: &mut Tx) {
        let reload = entry == Entry::Again;
        // The first look is the same model, so the camera stays; but if nothing was shown yet, it goes to the start.
        let early = matches!(self.viewer.now(), Some(Shape::Early(..)));
        let again = reload.then(|| self.compare.as_ref().map(|c| (c.old.clone(), c.new.clone()))).flatten();
        self.leave_compare(entry);
        if reload {
            self.models.forget(&self.work);
            if self.prefs.previews == Previews::Compare {
                self.thumbs.forget();
            }
        } else {
            self.models.clear();
        }
        let kept = self.models.get(&key, || Ok(model.clone()));
        debug_assert!(kept.is_ok());
        self.work = key;
        self.shown_ticket = self.ticket;
        self.model = Some(model.clone());
        self.viewer.set_model(Some(Shape::Model(model.clone())), if early { Entry::Again } else { entry });
        self.file = Some(path.clone());
        if !reload {
            (self.repo, self.dirty, self.truncated, self.points) = (None, false, false, vec![]);
            self.revisions = Arc::default();
            self.thumbs.forget();
            let look = self.look().for_new_file();
            let textured = model.scene.is_some();
            self.set(|l| {
                let shade = match l.shade {
                    _ if textured => Shade::Original,
                    Shade::Original => Shade::Studio,
                    other => other,
                };
                *l = facet_view::Look { shade, ..look };
            });
            tx.set_title(format!("{} - Facet", tree::name_of(&path)));
            let (line, file) = (self.line.clone(), path.clone());
            self.watch = (is_local(&path) && !rune::is_headless()).then(|| {
                watch::watch(path.clone().into(), move || {
                    let file = file.clone();
                    line.tell(move |s, _| {
                        if s.file.as_ref() == Some(&file) {
                            s.load_file(&file, Entry::Again, |_, _| {});
                        }
                    })
                })
            });
        }
        crate::platform::remember(&path);
        // Pointing at the model needs this, and it takes a moment for a big one.
        self.work("tree", move || drop(model.tree()), |_, _, _| {});
        for f in std::mem::take(&mut self.waiting) {
            f(self, tx);
        }
        match again {
            Some((old, new)) => self.compare(old, new, false, false),
            None if reload => self.say("Reloaded: the file changed on disk"),
            None => {}
        }
        self.keep_place();
    }

    fn load_history(&mut self, address: &str, my: u64) {
        let (lib, path) = (self.lib.clone(), address.to_string());
        self.work("history", move || lib.history(&path), move |s, h, tx| s.once_shown(my, tx, move |s, _| s.show_history(h)));
    }
    fn show_history(&mut self, h: History) {
        if let Ok(r) = &h.repo
            && let Some(name) = r.web.as_ref().and_then(|w| w.strip_prefix(WEB))
            && is_local(&r.root)
        {
            self.clone_of = Some((r.root.clone(), name.into()));
        }
        (self.repo, self.revisions, self.dirty, self.truncated) = (Some(h.repo), Arc::new(h.revisions), h.dirty, h.truncated);
    }

    fn load_changes(&mut self, address: &str) {
        if !is_local(address) {
            return;
        }
        let (lib, path, my) = (self.lib.clone(), address.to_string(), self.ticket);
        self.work(
            "changes",
            move || lib.changes(&path).ok().flatten(),
            move |s, c, _| {
                if s.ticket == my {
                    s.changes = c;
                }
            },
        );
    }

    /// Looks again at what may have changed while another window had the focus.
    pub fn refresh(&mut self) {
        self.prefs.repositories = crate::prefs::Prefs::read(&self.folder).repositories;
        let Some(path) = self.file.clone().filter(|f| is_local(f)) else { return };
        if self.shown_ticket != self.ticket || !self.tree.as_ref().is_some_and(|t| is_local(&t.root)) {
            return;
        }
        self.load_changes(&path);
        let (lib, my, mine) = (self.lib.clone(), self.ticket, self.tree_ticket);
        self.work(
            "refresh",
            move || (lib.models(&path), lib.history(&path)),
            move |s, (t, h), _| {
                if s.ticket != my {
                    return;
                }
                if let (Ok(Some(t)), true) = (t, s.tree_ticket == mine) {
                    s.tree = Some(Arc::new(t));
                }
                let branch = |r: Option<&Result<facet_library::Repo, NoRepo>>| r.and_then(|r| r.as_ref().ok()).map(|r| r.branch.clone());
                let newest = |l: &[facet_library::Revision]| l.first().map(|r| r.hash.clone());
                if h.dirty != s.dirty || branch(Some(&h.repo)) != branch(s.repo.as_ref()) || newest(&h.revisions) != newest(&s.revisions) {
                    s.show_history(h);
                }
            },
        );
    }

    /// Moves to the next or previous model in the same folder.
    pub fn step(&mut self, by: isize) {
        let l = &self.siblings;
        let Some(i) = self.asked.as_ref().and_then(|a| l.iter().position(|x| x == a)) else { return };
        if l.len() > 1 {
            let next = l[(i as isize + by).rem_euclid(l.len() as isize) as usize].clone();
            self.switch_to(&next);
        }
    }

    // ---- Repositories on GitHub and zips ----

    fn tree_changed(&mut self, tx: &mut Tx) {
        self.keep_place();
        self.mark = 0;
        self.hub.branching = false;
        // A model opened from elsewhere must not stay hidden in a closed folder.
        if let (Some(t), Some(at)) = (self.tree.clone(), self.tree_at()) {
            self.fold_count += 1;
            self.folds.retain(|(within, path), open| *open || *within != t.root || !tree::holds_path(path, &at));
            tx.scroll_into_view(crate::ui::model_key(&at));
        }
    }

    /// Remembers the repository in the panel: its branch and the model that was open in it.
    fn keep_place(&mut self) {
        let Some(t) = self.tree.as_ref().filter(|t| github::on_github(&t.root)) else { return };
        let p = github::place_of(&t.root);
        self.change_shelf(Kept { name: p.repo, at: p.at, path: self.tree_at() });
    }
    fn change_shelf(&mut self, k: Kept) {
        self.prefs.repositories = shelf::with_first(&self.prefs.repositories, k.clone());
        self.keeper.change(move |p| p.repositories = shelf::with_first(&p.repositories, k));
    }
    pub fn forget_repo(&mut self, name: &str) {
        self.prefs.repositories = shelf::without(&self.prefs.repositories, name);
        let name = name.to_string();
        self.keeper.change(move |p| p.repositories = shelf::without(&p.repositories, &name));
    }

    /// Shows a repository in the panel, with this model of it or the one that was open there last.
    pub fn open_repo(&mut self, name: &str, at: Option<String>, path: Option<String>) {
        self.tree_ticket += 1;
        let mine = self.tree_ticket;
        let was = shelf::find(&self.prefs.repositories, name).cloned();
        let short = name.rsplit('/').next().unwrap_or(name).to_string();
        self.opening = Some(Opening { name: short, repo: Some(name.into()), error: None, at: at.clone(), path: path.clone() });
        let (lib, name, asked, kept) = (self.lib.clone(), name.to_string(), at, was.clone());
        let list = move || {
            let hub = &lib.github;
            let main = || hub.repository(&name).map(|r| r.branch);
            let at = match asked.clone().or(kept.as_ref().map(|k| k.at.clone())) {
                Some(at) => at,
                None => main()?,
            };
            match hub.models(&github::root_of(&name, &at)) {
                // The branch may have been deleted since.
                Err(e) if e.status == 404 && asked.is_none() && kept.is_some() => {
                    let at = main()?;
                    hub.models(&github::root_of(&name, &at)).map(|t| (t, at))
                }
                other => other.map(|t| (t, at)),
            }
        };
        self.work("repository", list, move |s, r, tx| {
            if s.tree_ticket != mine {
                return;
            }
            match r {
                Ok((t, at)) => {
                    let root = t.root.clone();
                    let last = was.filter(|w| w.at == at).and_then(|w| w.path).filter(|p| t.paths.contains(p));
                    (s.tree, s.opening) = (Some(Arc::new(t)), None);
                    s.tree_changed(tx);
                    match path.or(last) {
                        Some(p) => s.open_file(&tree::address_in(&root, &p)),
                        None => s.show_panel(Panel::Tree),
                    }
                }
                Err(e) => {
                    s.show_panel(Panel::Tree);
                    s.hub.refused(&e);
                    if let Some(o) = &mut s.opening {
                        o.error = Some(e.message);
                    }
                }
            }
        });
    }
    /// Tries once more to open what could not be opened.
    pub fn open_again(&mut self) {
        if let Some(Opening { repo: Some(repo), at, path, .. }) = self.opening.take() {
            self.open_repo(&repo, at, path);
        }
    }

    /// At the start, back to the repository that was open last, unless something else was opened meanwhile.
    pub fn go_home(&mut self, only: Option<&str>) {
        let name = self.prefs.repositories.first().map(|k| k.name.clone()).or(only.map(String::from));
        if let (Some(name), None, None, None) = (name, &self.asked, &self.opening, &self.tree) {
            self.open_repo(&name, None, None);
        }
    }

    /// Shows what is in a zip on this device. The open model stays, to compare it with one of these.
    fn open_zip(&mut self, path: &str) {
        self.tree_ticket += 1;
        let (mine, zip) = (self.tree_ticket, archive::on_disk(path));
        self.opening = Some(Opening { name: zip.file.clone(), repo: None, error: None, at: None, path: None });
        let (lib, root) = (self.lib.clone(), archive::root_of(&zip.source));
        self.work(
            "zip",
            move || lib.archives.open(&zip, &lib.github),
            move |s, r, tx| {
                if s.tree_ticket != mine {
                    return;
                }
                s.opening = None;
                match r.and_then(|l| if l.is_empty() { Err(NO_MODELS.into()) } else { Ok(l) }) {
                    Ok(paths) => {
                        let only = (paths.len() == 1 && s.model.is_none()).then(|| tree::address_in(&root, &paths[0]));
                        s.tree = Some(Arc::new(facet_library::RepoModels { root, paths, cut: false }));
                        s.tab = Tab::Files;
                        s.tree_changed(tx);
                        s.show_panel(Panel::Tree);
                        if let Some(address) = only {
                            s.open_file(&address);
                        }
                    }
                    Err(e) => s.complain(e),
                }
            },
        );
    }

    /// Gets what is in a zip of a release or a build, and then does something with it.
    pub fn open_archive(&mut self, zip: &Archive, then: impl FnOnce(&mut State, Vec<String>) + Send + 'static) {
        if let Some(Opened::Open(paths)) = self.opened.get(&zip.source) {
            let paths = paths.clone();
            return then(self, paths);
        }
        self.opened.insert(zip.source.clone(), Opened::Loading(0));
        let (lib, zip) = (self.lib.clone(), zip.clone());
        let source = zip.source.clone();
        self.work(
            "archive",
            move || lib.archives.open(&zip, &lib.github),
            move |s, r, _| match r {
                Ok(paths) => {
                    s.opened.insert(source, Opened::Open(paths.clone()));
                    then(s, paths);
                }
                Err(e) if e == facet_library::downloads::STOPPED => drop(s.opened.remove(&source)),
                Err(e) => {
                    s.opened.insert(source, Opened::Failed(e));
                }
            },
        );
    }
    pub fn stop_archive(&mut self, source: &str) {
        if let Some(path) = archive::api_path(source) {
            self.lib.archives.downloads.stop(path);
        }
    }
    /// Notes how much of a download is here.
    pub fn downloaded(&mut self, path: &str, got: u64) {
        for (source, o) in &mut self.opened {
            if let (Opened::Loading(n), true) = (o, archive::api_path(source) == Some(path)) {
                *n = got;
            }
        }
    }

    /// Compares the open model with the one in a zip that has its name, or asks which one it is.
    pub fn compare_in(&mut self, zip: Archive) {
        let Some(path) = self.open_path() else { return };
        let z = zip.clone();
        self.open_archive(&zip, move |s, paths| {
            if paths.is_empty() {
                return s.complain(NO_MODELS);
            }
            let m = tree::match_in(&paths, &path);
            match m.sure {
                Some(p) => s.compare(Side::File(tree::address_in(&archive::root_of(&z.source), &p)), Side::Work, false, false),
                None => s.choosing = Some(Choosing { zip: z, paths, close: m.close, all: false }),
            }
        });
    }
    /// Compares the open model with a file on this device, or with the same model in a zip.
    pub fn compare_with(&mut self, path: &str) {
        if is_zip(path) { self.compare_in(archive::on_disk(path)) } else { self.compare(Side::File(path.into()), Side::Work, false, true) }
    }

    /// Clears the window for a start without a file.
    pub fn start(&mut self) {
        self.viewer = Viewer::default();
        self.viewer.set_look(self.prefs.look.clone());
        self.go_home(None);
        if self.small() && self.prefs.repositories.is_empty() {
            self.prefs.panels = Some(Panels { tree: true, view: false, ..Panels::default() });
        }
        self.hub.home = true;
        self.ask_mine();
    }
}
