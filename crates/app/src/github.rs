//! GitHub: signing in, the repositories to choose from, and the lists of what is in one.

use crate::place::Panel;
use crate::state::{Side, State, Tab};
use facet_library::Status;
use facet_library::github::{self, Bundle, GitHub, Link, Place, Problem, Pull, PullModel, PullModels, Reach, RepoItem, address_of, read_link};
use facet_view::Entry;
use rune::{TextEdit, Tx};
use std::collections::HashMap;

/// Something that is asked for.
#[derive(Clone)]
pub enum Loaded<T> {
    Coming,
    Here(T),
    Failed(String),
}
type Lists<T> = HashMap<String, Loaded<Vec<T>>>;

/// What a form is doing, and what went wrong.
#[derive(Clone, Default)]
pub struct Task {
    pub busy: bool,
    pub error: String,
}

#[derive(Default)]
pub struct Hub {
    /// Whether the panel on the left shows the repositories to choose from.
    pub browsing: bool,
    /// Whether the branches to choose from show instead of the models.
    pub branching: bool,
    /// What the sign-in reaches, or nothing without one. Unknown at first.
    pub signed_in: Option<Option<Reach>>,
    /// The repositories that the sign-in is for.
    pub mine: Option<Loaded<Vec<RepoItem>>>,
    asking: u64,
    pub find: TextEdit,

    /// The window that opens a link.
    pub linking: bool,
    pub link: TextEdit,
    pub link_task: Task,
    /// The repository that a token is asked for, or none for any.
    pub token_for: String,
    pub token: TextEdit,
    pub token_task: Task,

    pub branches: Lists<String>,
    pub pulls: Lists<Pull>,
    pub bundles: Lists<Bundle>,
    pub changed: HashMap<String, Loaded<PullModels>>,
    /// Whether the only repository of the sign-in should open once it is known.
    pub home: bool,
}

/// The page on GitHub that makes a token which only reads, with everything but the repositories filled in.
pub fn token_page(repo: &str) -> String {
    const PAGE: &str =
        "https://github.com/settings/personal-access-tokens/new?name=Facet&description=Lets+Facet+read+models+and+their+history&contents=read&pull_requests=read&actions=read";
    match repo.split_once('/') {
        Some((owner, _)) => format!("{PAGE}&target_name={owner}"),
        None => PAGE.into(),
    }
}

/// What a link leads to.
struct Goal {
    name: String,
    link: Link,
    pull: Option<Pull>,
}

fn follow(hub: &GitHub, link: Link) -> Result<Goal, Problem> {
    let link = hub.settle(link)?;
    let name = hub.repository(&link.repo)?.name;
    let pull = link.pull.map(|n| hub.pull(&name, n)).transpose()?;
    Ok(Goal { name, link, pull })
}

pub fn pull_key(p: &Pull) -> String {
    format!("pull {}", p.head)
}
pub fn bundles_key(repo: &str, kind: Tab) -> String {
    format!("{repo} {kind:?}")
}

impl Hub {
    /// Notes that GitHub no longer knows the sign-in.
    pub fn refused(&mut self, p: &Problem) {
        if p.status == 401 {
            self.signed_in = Some(None);
        }
    }
    fn forget(&mut self) {
        self.asking += 1;
        self.mine = None;
        self.branches.clear();
        self.pulls.clear();
        self.bundles.clear();
        self.changed.clear();
    }
}

/// What a sign-in brings: the repositories, how far it reaches, and the place it was needed for.
type SignedIn = (Vec<RepoItem>, Option<Reach>, Option<Goal>);

impl State {
    /// Asks which repositories there are, unless that is known.
    pub fn ask_mine(&mut self) {
        if matches!(self.hub.mine, Some(Loaded::Coming | Loaded::Here(_))) {
            return;
        }
        self.hub.asking += 1;
        let (my, lib) = (self.hub.asking, self.lib.clone());
        self.hub.mine = Some(Loaded::Coming);
        let ask = move || {
            let reach = lib.github.signed_in();
            (reach, reach.map(|r| lib.github.repositories(r)))
        };
        self.work("repositories", ask, move |s, (reach, list), _| {
            if s.hub.asking != my {
                return;
            }
            s.hub.signed_in = Some(reach);
            s.hub.mine = match list {
                None => None,
                Some(Ok(l)) => Some(Loaded::Here(l)),
                Some(Err(e)) => {
                    s.hub.refused(&e);
                    Some(Loaded::Failed(e.message))
                }
            };
            if let (true, Some(Loaded::Here(l))) = (std::mem::take(&mut s.hub.home), &s.hub.mine)
                && let [only] = &l[..]
            {
                let name = only.name.clone();
                s.go_home(Some(&name));
            }
        });
    }

    /// Opens the settings where a token goes, to read this repository with it.
    pub fn ask_token(&mut self, repo: &str, tx: &mut Tx) {
        self.hub.token_for = repo.into();
        self.hub.linking = false;
        self.hub.token_task = Task::default();
        self.show_panel(Panel::View);
        tx.focus("token", true);
    }
    pub fn open_link(&mut self, tx: &mut Tx) {
        self.hub.linking = true;
        self.hub.link_task = Task::default();
        tx.focus("link", true);
    }

    pub fn follow_link(&mut self) {
        let Some(link) = read_link(&self.hub.link.text).filter(|_| !self.hub.link_task.busy) else { return };
        self.hub.link_task = Task { busy: true, error: String::new() };
        let (lib, repo) = (self.lib.clone(), link.repo.clone());
        self.work(
            "link",
            move || follow(&lib.github, link),
            move |s, r, _| {
                s.hub.link_task.busy = false;
                match r {
                    Ok(goal) => s.go_to(goal),
                    Err(e) => {
                        s.hub.refused(&e);
                        s.hub.link_task.error = if e.status == 404 { format!("GitHub cannot find {repo}. If it is private, sign in with a token made for it.") } else { e.message };
                    }
                }
            },
        );
    }
    fn go_to(&mut self, goal: Goal) {
        self.hub.linking = false;
        self.hub.link = TextEdit::default();
        self.hub.browsing = false;
        self.set_tab(if goal.pull.is_some() { Tab::Pulls } else { Tab::Files });
        if let Some(p) = &goal.pull {
            self.fold("", &pull_key(p), true);
        }
        self.open_repo(&goal.name, goal.link.at, goal.link.path);
    }

    /// Signs in with the token that was typed, or with the one that git has.
    pub fn sign_in(&mut self, own: bool) {
        let typed = self.hub.token.text.trim().to_string();
        if self.hub.token_task.busy || (own && typed.is_empty()) {
            return;
        }
        self.hub.token_task = Task { busy: true, error: String::new() };
        let (lib, repo) = (self.lib.clone(), self.hub.token_for.clone());
        let job = move || -> Result<SignedIn, Problem> {
            const NO_SIGN_IN: &str = "Git on this computer is not signed in to GitHub. Paste a token instead.";
            let hub = &lib.github;
            let token = if own { typed } else { crate::platform::git_token().ok_or_else(|| Problem { status: 0, message: NO_SIGN_IN.into() })? };
            hub.sign_in(&token)?;
            let reach = hub.signed_in();
            let list = reach.map(|r| hub.repositories(r)).transpose()?.unwrap_or_default();
            let to = if repo.is_empty() { list.first().filter(|_| list.len() == 1).map(|r| r.name.clone()) } else { Some(repo) };
            let goal = to.map(|repo| follow(hub, Link { repo, ..Link::default() })).transpose()?;
            Ok((list, reach, goal))
        };
        self.work("sign in", job, |s, r, _| {
            s.hub.token_task.busy = false;
            match r {
                Ok((list, reach, goal)) => {
                    s.hub.forget();
                    (s.hub.token, s.hub.token_for) = (TextEdit::default(), String::new());
                    (s.hub.signed_in, s.hub.mine) = (Some(reach), Some(Loaded::Here(list)));
                    s.close_view();
                    match goal {
                        Some(g) => s.go_to(g),
                        None => {
                            s.hub.browsing = true;
                            s.show_panel(Panel::Tree);
                        }
                    }
                }
                Err(e) => {
                    s.hub.refused(&e);
                    s.hub.token_task.error = e.message;
                }
            }
        });
    }
    pub fn sign_out(&mut self) {
        if let Err(e) = self.lib.github.sign_out() {
            return self.complain(e);
        }
        self.hub.forget();
        self.hub.signed_in = Some(None);
    }

    // ---- What is in a repository ----

    fn load<T: Send + 'static>(&mut self, key: String, list: fn(&mut Hub) -> &mut HashMap<String, Loaded<T>>, get: impl FnOnce(&GitHub) -> Result<T, Problem> + Send + 'static) {
        // A list that is here stays while a newer one is on its way.
        if !matches!(list(&mut self.hub).get(&key), Some(Loaded::Here(_))) {
            list(&mut self.hub).insert(key.clone(), Loaded::Coming);
        }
        let lib = self.lib.clone();
        self.work(
            "list",
            move || get(&lib.github),
            move |s, r, _| {
                let r = match r {
                    Ok(l) => Loaded::Here(l),
                    Err(e) => {
                        s.hub.refused(&e);
                        Loaded::Failed(e.message)
                    }
                };
                list(&mut s.hub).insert(key, r);
            },
        );
    }
    pub fn load_branches(&mut self, repo: &str) {
        let name = repo.to_string();
        self.load(repo.into(), |h| &mut h.branches, move |g| g.branches(&name));
    }
    pub fn load_pulls(&mut self, repo: &str) {
        let name = repo.to_string();
        self.load(repo.into(), |h| &mut h.pulls, move |g| g.pulls(&name));
    }
    pub fn load_bundles(&mut self, repo: &str, kind: Tab) {
        let name = repo.to_string();
        self.load(bundles_key(repo, kind), |h| &mut h.bundles, move |g| if kind == Tab::Releases { g.releases(&name) } else { g.builds(&name) });
    }
    pub fn load_changed(&mut self, repo: &str, p: &Pull) {
        let (name, p) = (repo.to_string(), p.clone());
        self.load(p.head.clone(), |h| &mut h.changed, move |g| g.changes_in(&name, &p));
    }

    pub fn set_tab(&mut self, t: Tab) {
        if self.tab != t {
            (self.tab, self.find, self.mark) = (t, TextEdit::default(), 0);
        }
    }

    /// Shows one model of a pull request: new against old, or the only side there is.
    pub fn review(&mut self, repo: &str, p: &Pull, base: &str, m: &PullModel) {
        github::name_ref(&p.head, &format!("#{}", p.number));
        github::name_ref(base, &format!("Before #{}", p.number));
        let at = |at: &str, path: &str| address_of(&Place { repo: repo.into(), at: at.into(), path: path.into() });
        let (new, old) = (at(&p.head, &m.path), at(base, &m.from));
        self.close_tree();
        match m.status {
            Status::Removed => self.switch_to(&old),
            Status::Added => self.switch_to(&new),
            _ => self.load_file(&new, Entry::Switched, move |s, _| s.compare(Side::File(old), Side::Work, false, false)),
        }
    }
}
