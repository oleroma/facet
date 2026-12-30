//! The other tabs of the repository panel: what pull requests change, and the files of releases and builds.

use super::bits::Kit;
use super::github::results;
use super::tree::{Entry, entry, is_from, versus, zip_models};
use crate::github::{Loaded, bundles_key, pull_key};
use crate::icons;
use crate::state::{Opened, State, Tab};
use crate::words::{ago, bytes};
use facet_library::Status;
use facet_library::archive::{Archive, root_of};
use facet_library::github::{Bundle, BundleState, Place, Pull, PullModel, PullState, address_of};
use facet_library::tree::{address_in, find_models, holds, match_in, name_of};
use rune::{Color, El, Tx, col, row};

const MERGED: u32 = 0xa371f7;

pub fn list(s: &State, k: &Kit, repo: &str, tab: Tab) -> El {
    let find = s.find.text.trim();
    let rows = if tab == Tab::Pulls { pulls(s, k, repo, find) } else { bundles(s, k, repo, tab, find) };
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

fn bundles(s: &State, k: &Kit, repo: &str, kind: Tab, find: &str) -> Vec<El> {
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
    results(k, l.as_ref(), none, |b| col().key(format!("bundle {}", b.id)).w_full().children(bundle(s, k, b, if named(b, find) { "" } else { find })))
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
fn is_open(s: &State, key: &str) -> bool {
    s.folded("", key).unwrap_or(false)
}

fn bundle(s: &State, k: &Kit, b: &Bundle, find: &str) -> Vec<El> {
    let t = &k.t;
    let key = format!("{:?} {}", b.state, b.id);
    let gone = b.files.iter().all(|f| f.gone);
    let open = !gone && (!find.is_empty() || is_open(s, &key));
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
    let mut out = vec![entry(k, e, move |s| s.fold("", &key, !is_open(s, &key)), [])];
    if open {
        for f in b.files.iter().filter(|f| !f.gone) {
            let zip = Archive { source: f.source.clone(), file: f.name.clone(), label: b.label.clone() };
            out.extend(file(s, k, zip, f.size, if holds(&f.name, find) { "" } else { find }));
        }
    }
    out
}

/// One file of a release or a build: a zip that opens like a folder, or a model.
fn file(s: &State, k: &Kit, zip: Archive, size: u64, find: &str) -> Vec<El> {
    let (o, root, path) = (s.opened.get(&zip.source), root_of(&zip.source), s.open_path());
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
        let on = s.file.as_ref() == Some(&address);
        let e = match o {
            Some(Opened::Failed(why)) => Entry { about: why.clone(), bad: true, ..e },
            _ => Entry { on, ..e },
        };
        let offer = !on && path.is_some_and(|p| match_in(std::slice::from_ref(&zip.file), &p).sure.is_some());
        let (z, a) = (zip.clone(), address.clone());
        let tag = versus(s, k, &address, offer, move |s| {
            let a = a.clone();
            s.open_archive(&z, move |s, _| s.compare_old(&a));
        });
        let open = move |s: &mut State| {
            let address = address.clone();
            s.open_archive(&zip, move |s, _| s.open_model(&address));
        };
        return vec![entry(k, e, open, tag.into_iter().chain(stop))];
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
    let open = here.is_some() && (!find.is_empty() || is_open(s, &zip.source));
    let e = match o {
        Some(Opened::Failed(why)) => Entry { about: why.clone(), bad: true, ..e },
        Some(Opened::Open(p)) if p.is_empty() => Entry { about: "No 3D models in it".into(), ..e },
        _ => e,
    };
    let e = Entry { open: Some(open), icon: &icons::FILE_ARCHIVE, ..e };
    // Without a model of the same name in it, the zip itself offers the comparison, and asks which model is meant.
    let unsure = open && find.is_empty() && !is_from(s, &zip.source) && !paths.is_empty() && path.is_some_and(|p| match_in(&paths, &p).sure.is_none());
    let z = zip.clone();
    let tag = versus(s, k, "", unsure, move |s| {
        s.close_tree();
        s.compare_in(z.clone());
    });
    let press = move |s: &mut State| {
        if matches!(s.opened.get(&zip.source), Some(Opened::Open(_))) {
            return s.fold("", &zip.source, !is_open(s, &zip.source));
        }
        s.fold("", &zip.source, true);
        s.open_archive(&zip, |_, _| {});
    };
    let mut out = vec![entry(k, e, press, tag.into_iter().chain(stop))];
    if open {
        out.extend(zip_models(s, k, &root, &paths, 2, !find.is_empty()));
    }
    out
}

// ---- Pull requests ----

fn pulls(s: &State, k: &Kit, repo: &str, find: &str) -> Vec<El> {
    let l = some(s.hub.pulls.get(repo), |p: &Pull| holds(&format!("#{} {} {}", p.number, p.title, p.author), find));
    let none = if find.is_empty() { "No pull requests yet." } else { "No pull request like that." };
    results(k, l.as_ref(), none, |p| pull(s, k, repo, p))
}

fn pull(s: &State, k: &Kit, repo: &str, p: &Pull) -> El {
    let t = &k.t;
    let key = pull_key(p);
    let open = is_open(s, &key);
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
    let head = entry(k, e, move |s| s.fold("", &key, !is_open(s, &key)), []);
    let inside = open.then(|| {
        let (name, pull) = (repo.to_string(), p.clone());
        // Rows show what is asked for when they appear.
        col().key(format!("in {}", p.head)).w_full().on_mount(move |s: &mut State, _| s.load_changed(&name, &pull)).children(changed(s, k, repo, p))
    });
    col().key(format!("pull {}", p.number)).w_full().child(head).children(inside)
}

fn changed(s: &State, k: &Kit, repo: &str, p: &Pull) -> Vec<El> {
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
            on: s.file.as_ref() == Some(&address),
            busy: None,
        };
        let (repo, p, base, m) = (repo.to_string(), p.clone(), l.base.clone(), m.clone());
        entry(k, e, move |s| s.review(&repo, &p, &base, &m), [])
    };
    l.models.iter().map(one).collect()
}
