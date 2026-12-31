//! The other tabs of a column: what pull requests change, and the files of releases and builds.

use super::bits::Kit;
use super::github::results;
use super::tree::{Entry, entry, zip_models};
use crate::column::{Column, Hand};
use crate::github::{Loaded, bundles_key, pull_key};
use crate::icons;
use crate::state::{Opened, State, Tab};
use crate::words::{ago, bytes};
use facet_library::Status;
use facet_library::archive::{Archive, root_of};
use facet_library::github::{Bundle, BundleState, Place, Pull, PullModel, PullState, address_of};
use facet_library::tree::{address_in, find_models, holds, name_of};
use rune::{Color, El, Tx, col, row};

const MERGED: u32 = 0xa371f7;

pub fn list(s: &State, k: &Kit, hand: Hand, repo: &str, tab: Tab) -> El {
    let find = s.column(hand).find.text.trim();
    let rows = if tab == Tab::Pulls { pulls(s, k, hand, repo, find) } else { bundles(s, k, hand, repo, tab, find) };
    let name = repo.to_string();
    col()
        .key(format!("{repo} {tab:?}"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(Default::default())
        .on_mount(move |s: &mut State, _| if tab == Tab::Pulls { s.load_pulls(&name) } else { s.load_bundles(&name, tab) })
        .child(col().w_full().padding(6.).children(rows))
}

/// The items that a search finds, without copying the others.
fn some<T: Clone>(l: Option<&Loaded<Vec<T>>>, fits: impl Fn(&T) -> bool) -> Option<Loaded<Vec<T>>> {
    l.map(|l| match l {
        Loaded::Here(l) => Loaded::Here(l.iter().filter(|x| fits(x)).cloned().collect()),
        Loaded::Coming => Loaded::Coming,
        Loaded::Failed(e) => Loaded::Failed(e.clone()),
    })
}

// ---- Releases and builds ----

fn bundles(s: &State, k: &Kit, hand: Hand, repo: &str, kind: Tab, find: &str) -> Vec<El> {
    let l = some(s.hub.bundles.get(&bundles_key(repo, kind)), |b: &Bundle| found_in(s, b, find));
    if let (Some(Loaded::Failed(e)), Tab::Builds) = (&l, kind) {
        let repo = repo.to_string();
        let token = k.line(None, "Use another token").on_press(move |s: &mut State, tx: &mut Tx| s.ask_token(&repo, tx));
        return vec![k.problem(e.clone()), k.note("GitHub shows builds only to a token that may read Actions."), row().w_full().justify_center().child(token)];
    }
    let none = match kind {
        _ if !find.is_empty() => "Nothing with that name.",
        Tab::Releases => "No release has a zip or a model.",
        _ => "No build has left files.",
    };
    results(k, l.as_ref(), none, |b| col().key(format!("bundle {}", b.id)).w_full().children(bundle(s, k, hand, b, if named(b, find) { "" } else { find })))
}
fn named(b: &Bundle, find: &str) -> bool {
    holds(&format!("{} {}", b.title, b.about), find)
}
fn paths_of<'a>(s: &'a State, source: &str) -> &'a [String] {
    if let Some(Opened::Open(paths)) = s.opened.get(source) { paths } else { &[] }
}
fn found_in(s: &State, b: &Bundle, find: &str) -> bool {
    find.is_empty() || named(b, find) || b.files.iter().any(|f| holds(&f.name, find) || !find_models(paths_of(s, &f.source), find).is_empty())
}
fn is_open(c: &Column, key: &str) -> bool {
    c.folded("", key).unwrap_or(false)
}
fn turn(s: &mut State, hand: Hand, key: &str) {
    let c = s.column_mut(hand);
    c.fold("", key, !is_open(c, key));
}

fn bundle(s: &State, k: &Kit, hand: Hand, b: &Bundle, find: &str) -> Vec<El> {
    let t = &k.t;
    let key = format!("{:?} {}", b.state, b.id);
    let gone = b.files.iter().all(|f| f.gone);
    let open = !gone && (!find.is_empty() || is_open(s.column(hand), &key));
    let (icon, color) = match b.state {
        BundleState::Release => (&icons::TAG, t.soft),
        BundleState::Passed => (&icons::CIRCLE_CHECK, t.add),
        BundleState::Failed => (&icons::CIRCLE_X, t.del),
    };
    let about = if gone {
        "Deleted by GitHub, which keeps builds for a time".into()
    } else {
        [b.about.clone(), ago(&b.date)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")
    };
    let e = Entry { key: key.clone(), depth: 0, open: (!gone).then_some(open), icon, color, title: b.title.clone(), about, bad: false, off: gone, on: false, busy: None };
    let mut out = vec![entry(k, e, move |s| turn(s, hand, &key), [])];
    if open {
        for f in b.files.iter().filter(|f| !f.gone) {
            let zip = Archive { source: f.source.clone(), file: f.name.clone(), label: b.label.clone() };
            out.extend(file(s, k, hand, zip, f.size, if holds(&f.name, find) { "" } else { find }));
        }
    }
    out
}

/// One file of a release or a build: a zip that opens like a folder, or a model.
fn file(s: &State, k: &Kit, hand: Hand, zip: Archive, size: u64, find: &str) -> Vec<El> {
    let (o, root) = (s.opened.get(&zip.source), root_of(&zip.source));
    let whole = bytes(size);
    let busy = if let Some(Opened::Loading(got)) = o { Some(*got) } else { None };
    let coming = busy.map(|got| format!("Downloading, {} of {whole}", bytes(got)));
    let e = Entry {
        key: zip.source.clone(),
        depth: 1,
        open: None,
        icon: &icons::BOX,
        color: k.t.soft,
        title: zip.file.clone(),
        about: coming.unwrap_or(whole),
        bad: false,
        off: false,
        on: false,
        busy: busy.map(|got| got as f32 / size.max(1) as f32),
    };
    let stop = zip.source.clone();
    let stop = busy.map(|_| k.ico(&icons::CLOSE, "Stop the download", false).on_press(move |s: &mut State| s.stop_archive(&stop)));
    if !facet_library::is_zip(&zip.file) {
        if !find.is_empty() {
            return vec![];
        }
        let address = address_in(&root, &zip.file);
        let on = s.chosen(hand) == Some(&address);
        let e = match o {
            Some(Opened::Failed(why)) => Entry { about: why.clone(), bad: true, ..e },
            _ => Entry { on, ..e },
        };
        let open = move |s: &mut State| {
            let address = address.clone();
            s.open_archive(&zip, move |s, _| s.choose(hand, &address));
        };
        return vec![entry(k, e, open, stop)];
    }
    let here = if let Some(Opened::Open(p)) = o { Some(p) } else { None };
    let paths = match here {
        Some(p) if find.is_empty() => p.clone(),
        Some(p) => find_models(p, find),
        None => vec![],
    };
    if !find.is_empty() && paths.is_empty() {
        return vec![];
    }
    let open = here.is_some() && (!find.is_empty() || is_open(s.column(hand), &zip.source));
    let e = match o {
        Some(Opened::Failed(why)) => Entry { about: why.clone(), bad: true, ..e },
        Some(Opened::Open(p)) if p.is_empty() => Entry { about: "No 3D models in it".into(), ..e },
        _ => e,
    };
    let e = Entry { open: Some(open), icon: &icons::FILE_ARCHIVE, ..e };
    let press = move |s: &mut State| {
        if matches!(s.opened.get(&zip.source), Some(Opened::Open(_))) {
            return turn(s, hand, &zip.source);
        }
        s.column_mut(hand).fold("", &zip.source, true);
        s.open_archive(&zip, |_, _| {});
    };
    let mut out = vec![entry(k, e, press, stop)];
    if open {
        out.extend(zip_models(s, k, hand, &root, &paths, 2, !find.is_empty()));
    }
    out
}

// ---- Pull requests ----

fn pulls(s: &State, k: &Kit, hand: Hand, repo: &str, find: &str) -> Vec<El> {
    let l = some(s.hub.pulls.get(repo), |p: &Pull| holds(&format!("#{} {} {}", p.number, p.title, p.author), find));
    let none = if find.is_empty() { "No pull requests yet." } else { "No pull request like that." };
    results(k, l.as_ref(), none, |p| pull(s, k, hand, repo, p))
}

fn pull(s: &State, k: &Kit, hand: Hand, repo: &str, p: &Pull) -> El {
    let t = &k.t;
    let key = pull_key(p);
    let open = is_open(s.column(hand), &key);
    let (color, state) = match p.state {
        PullState::Open => (t.add, "open"),
        PullState::Merged => (Color::srgb(MERGED), "merged"),
        PullState::Closed => (t.del, "closed"),
        PullState::Draft => (t.soft, "draft"),
    };
    let e = Entry {
        key: key.clone(),
        depth: 0,
        open: Some(open),
        icon: &icons::GIT_PULL_REQUEST,
        color,
        title: p.title.clone(),
        about: format!("#{} by {}, {state}, {}", p.number, p.author, ago(&p.updated)),
        bad: false,
        off: false,
        on: false,
        busy: None,
    };
    let head = entry(k, e, move |s| turn(s, hand, &key), []);
    let inside = open.then(|| {
        let (name, pull) = (repo.to_string(), p.clone());
        // Rows show what is asked for when they appear.
        col().key(format!("in {}", p.head)).w_full().on_mount(move |s: &mut State, _| s.load_changed(&name, &pull)).children(changed(s, k, hand, repo, p))
    });
    col().key(format!("pull {}", p.number)).w_full().child(head).children(inside)
}

fn changed(s: &State, k: &Kit, hand: Hand, repo: &str, p: &Pull) -> Vec<El> {
    let l = match s.hub.changed.get(&p.head) {
        None | Some(Loaded::Coming) => return vec![k.loading()],
        Some(Loaded::Failed(e)) => return vec![k.problem(e.clone())],
        Some(Loaded::Here(l)) => l,
    };
    if l.models.is_empty() {
        return vec![k.note("It changes no 3D models.")];
    }
    let one = |m: &PullModel| {
        let folder = m.path.rsplit_once('/').map(|(f, _)| format!(" in {f}")).unwrap_or_default();
        let about = match m.status {
            Status::Added => format!("New model{folder}"),
            Status::Removed => format!("Removed{folder}"),
            Status::Changed => format!("Changed{folder}"),
            Status::Renamed => format!("Renamed from {}", m.from),
        };
        let address = address_of(&Place { repo: repo.into(), at: p.head.clone(), path: m.path.clone() });
        let e = Entry {
            key: m.path.clone(),
            depth: 1,
            open: None,
            icon: &icons::BOX,
            color: k.t.soft,
            title: name_of(&m.path).into(),
            about,
            bad: false,
            off: false,
            on: s.chosen(hand) == Some(&address),
            busy: None,
        };
        let (repo, p, base, m) = (repo.to_string(), p.clone(), l.base.clone(), m.clone());
        entry(k, e, move |s| s.review(hand, &repo, &p, &base, &m), [])
    };
    l.models.iter().map(one).collect()
}
