//! The panel on the right: the versions of the main file or other models, to compare it with, and the places that changed.

use super::bits::{Kit, More, NOTHING, browse};
use super::stage::{badge, change_name};
use crate::column::Hand;
use crate::icons;
use crate::state::{RightTab, Side, State};
use crate::theme::*;
use crate::thumbs::{Kind, Previews, Thumb, places};
use crate::words::{ago, bytes, int, num};
use facet_engine::diff::{Change, Region};
use facet_library::commit::{in_commit, place_of};
use facet_library::{NoRepo, Revision, archive::in_zip, github::ref_name};
use rune::{Align, Color, El, Icon, SurfaceFit, Tx, col, el, icon, row, text};

pub fn panel(s: &State, k: &Kit) -> El {
    let n = s.revisions.len();
    let cmp = s.comparing();
    let count = (n > 0).then(|| format!("{n}{}", if s.truncated { "+" } else { "" }));
    let tab = if cmp || s.right_tab != RightTab::Changes { s.right_tab } else { RightTab::History };
    let changes = tab == RightTab::Changes;
    let tabs = k
        .head()
        .child(k.tab("History", count, tab == RightTab::History, false).on_press(|s: &mut State| s.right_tab = RightTab::History))
        .child(k.tab("Files", None, tab == RightTab::Files, false).help("Compare with another file").on_press(State::show_files))
        .child(k.tab("Changes", cmp.then(|| s.regions().len().to_string()), changes, !cmp).on_press(|s: &mut State| s.right_tab = RightTab::Changes));
    let whole = col().key("history").fill(k.t.panel).clip().child(tabs).child(k.rule());
    if tab == RightTab::Files {
        return whole.child(super::tree::column(s, k, Hand::Right));
    }
    let inside = if changes { regions(s, k) } else { versions(s, k) };
    let list = col().key(if changes { "changes" } else { "versions" }).w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(10.).children(inside));
    const SHOWN: [(Previews, &str); 3] = [(Previews::Plain, "Plain"), (Previews::Changed, "Changed"), (Previews::Compare, "Compare")];
    let kinds = (!changes && n > 0).then(|| {
        let pick = k.seg(&SHOWN, |p| p == s.prefs.previews, State::set_previews);
        el().w_full().px(10.).pt(8.).child(pick).help("What the pictures show: the model alone, what each commit changed, or how the current file differs")
    });
    whole.children(kinds).child(list)
}

// ---- Changes ----

fn regions(s: &State, k: &Kit) -> Vec<El> {
    let l = s.regions();
    if l.is_empty() {
        return vec![k.note("Nothing differs by more than the limit you set.")];
    }
    let picked = s.found().and_then(|f| f.picked);
    l.iter().enumerate().map(|(i, r)| region(k, r, i, picked == Some(i), (r.max_dev / l[0].max_dev) as f32)).collect()
}
fn region(k: &Kit, r: &Region, i: usize, on: bool, share: f32) -> El {
    /// Even the smallest one has a line to see.
    const LEAST: f32 = 0.03;
    let t = &k.t;
    let color = match r.kind {
        Change::Added => t.add,
        Change::Removed => t.del,
        Change::Reshaped => t.changed,
    };
    let size = [0, 1, 2].map(|a| num(r.max[a] - r.min[a])).join(" × ");
    let line = row()
        .w_full()
        .gap(10.)
        .items_center()
        .child(badge(k, r, i))
        .child(col().grow(1.).min_w(0.).child(text(change_name(r)).font(medium(13.)).color(t.ink)).child(k.soft(size).truncate()))
        .child(k.plain(num(r.max_dev)));
    col()
        .key(format!("place-{i}"))
        .w_full()
        .px(10.)
        .pt(8.)
        .pb(4.)
        .gap(5.)
        .radius(9.)
        .fill(if on { t.raise } else { NOTHING })
        .hover_fill(t.raise)
        .when(on, |e| e.border(1., color))
        .child(line)
        .child(row().w_full().h(2.).child(el().h(2.).w_frac(share.clamp(LEAST, 1.)).radius(1.).fill(color.alpha(0.7))))
        .on_press(move |s: &mut State| s.go_region(i))
}

// ---- Versions ----

fn versions(s: &State, k: &Kit) -> Vec<El> {
    let mut out = vec![];
    match &s.repo {
        None if s.file.is_some() => out.push(k.note("Looking for git history")),
        None => out.push(k.note("The history of a model shows here once one is open.")),
        Some(Err(why)) => out.push(missing(s, k, why)),
        Some(Ok(r)) if s.revisions.is_empty() => {
            let words = if r.tracked { "No commits have changed this file yet." } else { "This file has not been committed yet. Its versions will show here once it is." };
            out.push(sorry(k, &icons::GIT_COMMIT_HORIZONTAL, words));
        }
        _ => {}
    }
    if s.revisions.is_empty() {
        return out;
    }
    out.extend(work(s, k));
    // Beside each other where the panel is below the picture.
    const NARROWEST: f32 = 170.;
    const GAP: f32 = 10.;
    let (w, _) = s.room.get();
    let across = if s.small() && w <= 760. { ((w - 2. * GAP) / NARROWEST).floor().max(1.) as usize } else { 1 };
    let (kit, names, l) = (*k, s.revisions.clone(), s.revisions.clone());
    let wide = if across > 1 { w } else { s.prefs.widths.history } - 2. * GAP;
    let tall = (wide / across as f32) * 0.625 + 110.;
    let cards = move |s: &State, i: usize| {
        let from = i * across;
        let cells = (from..from + across).map(|i| match l.get(i) {
            Some(r) => col().grow(1.).min_w(0.).child(card(s, &kit, r, i)),
            None => el().grow(1.),
        });
        row().w_full().gap(GAP).pb(GAP).items_start().children(cells)
    };
    out.push(col().key("cards").w_full().virtual_rows(
        s.revisions.len().div_ceil(across),
        tall,
        move |_: &State, i| names.get(i * across).map_or(String::new(), |r| format!("rev-{}", r.hash)).into(),
        cards,
    ));
    if s.truncated {
        out.push(k.note(format!("Showing the latest {} versions.", s.revisions.len())));
    }
    out
}

fn sorry(k: &Kit, i: &'static Icon, words: impl Into<String>) -> El {
    col().w_full().items_center().px(10.).py(18.).gap(10.).child(icon(i, 22.).color(k.t.soft)).child(text(words.into()).font(TEXT).color(k.t.soft).wrap().align(Align::Center))
}
fn missing(s: &State, k: &Kit, why: &NoRepo) -> El {
    let say = |words: &str| sorry(k, &icons::HISTORY, words);
    match why {
        NoRepo::NotInOne => say("This file is not in a git repository, so it has no history to show. You can still compare it with another file, under Files."),
        NoRepo::NoGit => say("Git is not installed, or is not on your PATH. Install Git for Windows to see this file's history."),
        NoRepo::NoAccess => {
            say("Android has not let Facet read the folders around this model. Allow it to see the model's git history, its textures and the other models beside it.")
                .child(k.line(Some(&icons::FOLDER_KEY), "Allow file access").on_press(|_: &mut State| crate::platform::ask_file_access()))
        }
        NoRepo::Copy => {
            say("Another app handed over a copy of this model, so its folder and history are not known. Open it with Choose a file, or from the phone's own file manager.")
        }
        NoRepo::Unsafe(root) => say("Git does not trust this folder because another user owns it. Run this command, then reopen the file:")
            .child(text(format!("git config --global --add safe.directory \"{root}\"")).font(mono(12.)).color(k.t.ink).wrap_anywhere().selectable(true)),
        NoRepo::Zip => say("A model in a zip has no history of its own. You can still compare it with another file, under Files."),
        NoRepo::SignedOut => {
            let repo = s.left.slug().unwrap_or_default();
            say("GitHub shows the history of a file only after a sign-in.").child(k.line(None, "Add a token").on_press(move |s: &mut State, tx: &mut Tx| s.ask_token(&repo, tx)))
        }
        NoRepo::Failed(e) => say(e),
    }
}

/// The open file as it is now.
fn work(s: &State, k: &Kit) -> Option<El> {
    let t = &k.t;
    let m = s.model.as_ref()?;
    let on = s.old_side().is_none();
    let old = s.file.as_ref().filter(|f| in_commit(f)).map(|f| format!("The file at {}", ref_name(&place_of(f).commit)));
    let (name, more) = match old {
        Some(name) => (name, ""),
        None if s.dirty => ("Current file".into(), ", with uncommitted changes"),
        None => ("Current file, committed".into(), ""),
    };
    let dot = el().size(9., 9.).radius(4.5).border(2., t.add).fill(if on { t.add } else { NOTHING });
    let e = row()
        .key("work")
        .w_full()
        .px(11.)
        .py(9.)
        .gap(10.)
        .mb(10.)
        .items_center()
        .radius(10.)
        .border(1., if on { t.faint } else { t.line })
        .fill(if on { t.raise } else { NOTHING })
        .hover_fill(t.raise)
        .child(dot)
        .child(col().child(text(name).font(medium(13.)).color(t.ink)).child(k.soft(format!("{}{more}", bytes(m.bytes as u64)))));
    Some(e.on_press(State::stop_compare))
}

fn card(s: &State, k: &Kit, r: &Revision, i: usize) -> El {
    let t = &k.t;
    let is = |side: Option<&Side>| matches!(side, Some(Side::Commit(h)) if *h == r.hash);
    let (old, new) = (is(s.old_side()), is(Some(s.new_side())));
    let sides = s.current_sides(i);
    let edge = match () {
        _ if old => t.del,
        _ if new => t.add,
        _ => t.line,
    };
    let thumb = s.thumbs.get(&r.hash);
    let small = s.small() && s.room.get().0 <= 760.;

    let mut meta = row().flex_wrap().gap(8.).mt(3.).items_center().child(text(r.hash.chars().take(7).collect::<String>()).font(mono(12.)).color(t.soft));
    for x in r.refs.iter().take(2) {
        meta = meta.child(el().px(5.).radius(5.).border(1., t.line).child(k.soft(x.replace("tag: ", "")).truncate().max_w(140.)));
    }
    meta = meta.children(delta(k, thumb));
    if let Some(from) = &r.from {
        meta = meta.child(k.soft("renamed").help(from.clone()));
    }
    let words = if r.subject.is_empty() { "No message" } else { &r.subject };
    let message = col()
        .w_full()
        .px(11.)
        .py(9.)
        .gap(2.)
        .child(text(words.to_string()).font(medium(13.)).color(t.ink).wrap().max_lines(2).w_full())
        .child(k.soft(format!("{}, {}", r.author, ago(&r.date))).truncate().w_full().help(r.date.clone()))
        .child(meta);

    let main = col()
        .w_full()
        .label("Overlay this version on the current file")
        .child(picture(k, thumb, old, new))
        .child(message)
        .on_press(move |s: &mut State| s.toggle_compare(sides.clone()));
    let web = s.repo.as_ref().and_then(|x| x.as_ref().ok()).and_then(|x| x.web.clone());
    let h = k.pick(30., 40.);
    let what = s.commit_sides(i).map(|sides| {
        let own = s.compares(&sides);
        let words = match (own, small) {
            (true, _) => "Showing this commit",
            (false, true) => "What changed",
            (false, false) => "What this commit changed",
        };
        let e = row().grow(1.).h(h).center().fill(if own { t.raise } else { NOTHING }).hover_fill(t.raise).hover_group();
        e.child(text(words).font(SMALL).color(if own { t.ink } else { t.soft }).group_color(t.ink)).on_press(move |s: &mut State| s.toggle_compare(sides.clone()))
    });
    let link = web.map(|w| {
        let url = format!("{w}/commit/{}", r.hash);
        k.ico(&icons::EXTERNAL_LINK, "Show this commit on GitHub", false).on_press(move |s: &mut State, tx: &mut Tx| browse(s, &url, tx))
    });
    let foot = (what.is_some() || link.is_some()).then(|| {
        let what = what.unwrap_or_else(|| el().grow(1.));
        col().w_full().child(k.rule()).child(row().w_full().items_center().child(what).children(link))
    });
    let e = col()
        .key(format!("card-{}-{}", r.hash, s.thumbs.round()))
        .w_full()
        .clip_rounded(11.)
        .radius(11.)
        .fill(t.bg)
        .border(if old || new { 2. } else { 1. }, edge)
        .on_mount(move |s: &mut State, _| s.want_version(i))
        .child(main)
        .children(foot);
    if old || new { e } else { e.hover_border(t.faint) }
}

fn picture(k: &Kit, thumb: Option<&Thumb>, old: bool, new: bool) -> El {
    let t = &k.t;
    let (inner, outer) = if t.dark { (0x33383f, 0x1a1c20) } else { (0xffffff, 0xdfe3e8) };
    let e = el().w_full().aspect_ratio(1.6).center().radial_gradient([0.5, 0.42], 210., [(0., Color::srgb(inner)), (0.78, Color::srgb(outer)), (1., Color::srgb(outer))]);
    let e = match thumb {
        None => k.shine(el().w_full().aspect_ratio(1.6)),
        Some(Thumb { picture: Some(p), .. }) => e.child(el().pin(Some(0.), Some(0.), Some(0.), Some(0.)).pixels_fit(p, SurfaceFit::Fill)),
        Some(Thumb { note: None, .. }) => e,
        Some(Thumb { note: Some(n), .. }) => {
            e.child(col().padding(16.).gap(6.).items_center().child(icon(&icons::IMAGE, 18.).color(t.soft)).child(k.soft(n.clone()).wrap().align(Align::Center)))
        }
    };
    let tag = |words: &str, fill, ink| el().pin(Some(8.), Some(8.), None, None).px(8.).py(2.).radius(5.).fill(fill).child(text(words.to_string()).font(bold(11.5)).color(ink));
    match (old, new) {
        (true, _) => e.child(tag("Old", t.del, Color::WHITE)),
        (_, true) => e.child(tag("New", t.add, Color::srgb(0x08120b))),
        _ => e,
    }
}

/// The difference that the picture shows, in a few numbers.
fn delta(k: &Kit, thumb: Option<&Thumb>) -> Option<El> {
    let f = thumb?.facts?;
    let count = |n: usize, sign: &str, color| (n > 0).then(|| text(format!("{sign}{}", int(n))).font(bold(12.)).color(color));
    Some(match f.kind {
        Kind::Plain | Kind::Failed => return None,
        Kind::First => k.soft("first version"),
        Kind::Same => k.soft("same geometry"),
        Kind::Topo => k.soft("same shape, new triangles"),
        Kind::Changed => {
            let t = &k.t;
            let counts = [count(f.add, "+", t.add), count(f.del, "−", t.del), count(f.moved, "~", t.changed)];
            row().flex_wrap().gap(7.).children(counts.into_iter().flatten()).child(k.soft(places(f.places)))
        }
    })
}

/// The page of the open model on GitHub.
pub fn web_page(s: &State) -> Option<String> {
    use facet_library::github::{on_github, place_of};
    let f = s.file.as_ref()?;
    if on_github(f) {
        let p = place_of(f);
        return Some(blob_page(&format!("https://github.com/{}", p.repo), &p.at, &p.path));
    }
    let r = s.repo.as_ref()?.as_ref().ok().filter(|_| !in_zip(f))?;
    Some(blob_page(r.web.as_ref()?, &s.revisions.first()?.hash, &r.rel))
}
fn blob_page(web: &str, at: &str, path: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-._~/".contains(&b);
    let encode = |x: &str| x.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    format!("{web}/blob/{}/{}", encode(at), encode(path))
}
