//! The branches and commits of a repository to choose from, to see all of it as it was there.

use super::bits::{Kit, NOTHING};
use super::github::results;
use super::tree::leaf;
use crate::column::Hand;
use crate::github::Loaded;
use crate::icons;
use crate::platform::PHONE;
use crate::state::State;
use crate::theme::*;
use crate::words::ago;
use facet_library::tree::holds;
use facet_library::{Branch, Commit, RepoModels, commit, github, is_local};
use rune::{El, TextEdit, col, icon, row, text};
use std::rc::Rc;

enum Line {
    Current,
    Title(&'static str),
    Branch(Branch),
    Commit(Commit),
}

fn key(hand: Hand) -> &'static str {
    match hand {
        Hand::Left => "commits-left",
        Hand::Right => "commits-right",
    }
}

pub fn list(s: &State, k: &Kit, hand: Hand, t: &RepoModels) -> Vec<El> {
    let c = s.column(hand);
    let of: fn(&mut State) -> &mut TextEdit = match hand {
        Hand::Left => |s| &mut s.left.find_commit,
        Hand::Right => |s| &mut s.right.find_commit,
    };
    let (frame, field) = k.find(key(hand), &c.find_commit, "Find a branch or commit", of);
    // On a phone this would bring up the keyboard, over the list.
    let field = if PHONE { field } else { field.on_mount(move |_: &mut State, tx| tx.focus(key(hand), false)) };
    let search = frame.key("search").mx(8.).mt(8.).mb(2.).child(field);
    let find = c.find_commit.text.trim();
    let frame = |inside: Vec<El>| col().key("places").w_full().grow(1.).min_h(0.).scroll(Default::default()).child(col().w_full().padding(6.).children(inside));
    let places = match s.hub.places.get(&commit::home_of(&t.root)) {
        Some(Loaded::Here(p)) => p,
        Some(Loaded::Failed(e)) => return vec![search, frame(results(k, Some(&Loaded::Failed(e.clone())), "", |_: &()| row()))],
        None | Some(Loaded::Coming) => return vec![search, frame(vec![k.loading()])],
    };
    let mut lines = vec![];
    if !github::on_github(&t.root) && find.is_empty() {
        lines.push(Line::Current);
    }
    let branches: Vec<Line> = places.branches.iter().filter(|b| holds(&b.name, find)).cloned().map(Line::Branch).collect();
    let fits = |c: &&Commit| holds(&format!("{} {} {} {}", c.hash, c.subject, c.author, c.refs.join(" ")), find);
    let commits: Vec<Line> = places.commits.iter().filter(fits).cloned().map(Line::Commit).collect();
    for (title, found) in [("Branches", branches), ("Commits", commits)] {
        if !found.is_empty() {
            lines.push(Line::Title(title));
            lines.extend(found);
        }
    }
    if lines.is_empty() {
        return vec![search, frame(vec![k.note("No branch or commit like that.")])];
    }
    let now = if commit::in_commit(&t.root) { commit::place_of(&t.root).commit } else { github::place_of(&t.root).at };
    let current = is_local(&t.root);
    let (kit, lines) = (*k, Rc::new(lines));
    let names = lines.clone();
    let rows = col().key("rows").w_full().virtual_rows(
        lines.len(),
        k.pick(42., 54.),
        move |_: &State, i| match names.get(i) {
            Some(Line::Current) => "current".into(),
            Some(Line::Title(t)) => (*t).into(),
            Some(Line::Branch(b)) => format!("branch {}", b.name).into(),
            Some(Line::Commit(c)) => c.hash.clone().into(),
            None => "none".into(),
        },
        move |_: &State, i| match lines.get(i) {
            Some(l) => line(&kit, hand, l, &now, current),
            None => row(),
        },
    );
    vec![search, frame(vec![rows])]
}

fn line(k: &Kit, hand: Hand, l: &Line, now: &str, current: bool) -> El {
    let t = &k.t;
    let short = |hash: &str| hash.chars().take(7).collect::<String>();
    let pick = |e: El, on: bool, name: &str, at: Option<(String, String)>| {
        let words = text(name.to_string()).font(medium(13.)).color(t.ink).truncate().grow(1.).min_w(0.);
        let e = e.w_full().fill(if on { t.hover } else { NOTHING }).child(words).children(on.then(|| icon(&icons::CHECK, 15.).color(t.ink)));
        e.on_press(move |s: &mut State| s.go_to_commit(hand, at.clone()))
    };
    match l {
        Line::Title(words) => row().w_full().h(k.pick(30., 38.)).px(6.).items_center().child(text(*words).font(bold(12.)).color(t.soft)),
        Line::Current => pick(leaf(k, 0, false).child(icon(&icons::FOLDER_OPEN, 15.).color(t.soft)), current, "Current files", None),
        Line::Branch(b) => {
            pick(leaf(k, 0, false).child(icon(&icons::GIT_BRANCH, 15.).color(t.soft)), b.at == now && !github::is_commit(now), &b.name, Some((b.name.clone(), b.at.clone())))
        }
        Line::Commit(c) => {
            let on = c.hash == now;
            let about = format!("{}, {}", c.author, ago(&c.date));
            let at = (short(&c.hash), c.hash.clone());
            let refs = c.refs.first().map(|r| k.soft(r.replace("tag: ", "")).truncate().max_w(110.).px(5.).radius(5.).border(1., t.line));
            let words = col()
                .grow(1.)
                .min_w(0.)
                .child(text(if c.subject.is_empty() { "No message".into() } else { c.subject.clone() }).font(medium(13.)).color(t.ink).truncate().w_full())
                .child(row().w_full().gap(7.).items_center().child(text(short(&c.hash)).font(mono(12.)).color(t.soft)).child(k.soft(about).truncate().shrink()).children(refs));
            leaf(k, 0, true)
                .w_full()
                .fill(if on { t.hover } else { NOTHING })
                .help(c.subject.clone())
                .child(icon(&icons::GIT_COMMIT_HORIZONTAL, 15.).color(t.soft))
                .child(words)
                .children(on.then(|| icon(&icons::CHECK, 15.).color(t.ink)))
                .on_press(move |s: &mut State| s.go_to_commit(hand, Some(at.clone())))
        }
    }
}
