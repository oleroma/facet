//! The repositories to choose from, the window that opens a link, and signing in.

use super::bits::{Kit, NOTHING, browse};
use crate::column::{Choosing, Hand};
use crate::github::{Loaded, token_page};
use crate::icons;
use crate::platform::PHONE;
use crate::state::State;
use crate::theme::*;
use facet_library::github::{Reach, read_link};
use facet_library::tree::holds;
use rune::{Color, El, Icon, TextEdit, Tx, col, icon, row, text};

/// A list longer than this can be searched.
const FEW: usize = 8;
pub const DEVICE: &str = if PHONE { "phone" } else { "computer" };

/// A list that is loading, failed, empty or there.
pub fn results<T>(k: &Kit, l: Option<&Loaded<Vec<T>>>, none: &str, one: impl Fn(&T) -> El) -> Vec<El> {
    match l {
        None | Some(Loaded::Coming) => vec![k.loading()],
        Some(Loaded::Failed(e)) => vec![k.problem(e.clone())],
        Some(Loaded::Here(l)) if l.is_empty() => vec![k.note(none)],
        Some(Loaded::Here(l)) => l.iter().map(one).collect(),
    }
}

fn item(k: &Kit, i: &'static Icon, title: &str, about: String) -> El {
    let t = &k.t;
    row()
        .key(title.to_string())
        .w_full()
        .min_h(k.pick(48., 56.))
        .px(10.)
        .py(6.)
        .gap(11.)
        .items_center()
        .radius(9.)
        .hover_fill(t.raise)
        .child(icon(i, 18.).color(t.soft))
        .child(col().grow(1.).min_w(0.).child(text(title.to_string()).font(medium(13.)).color(t.ink).wrap_anywhere()).child(k.soft(about).truncate().w_full()))
}

/// The repositories of the sign-in and those that were opened before, with what else can be opened.
pub fn repositories(s: &State, k: &Kit, hand: Hand) -> Vec<El> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mine = if let Some(Loaded::Here(l)) = &s.hub.mine { Some(l) } else { None };
    let own = |name: &str| mine.is_some_and(|l| l.iter().any(|x| same(&x.name, name)));
    let shelf = s.prefs.repositories.iter().map(|x| x.name.as_str());
    let others = mine.into_iter().flatten().map(|x| x.name.as_str()).filter(|n| !s.prefs.repositories.iter().any(|x| same(&x.name, n)));
    let names: Vec<&str> = shelf.chain(others).collect();
    let (here, find) = (s.column(hand).slug(), s.column(hand).find_repo.text.trim());
    let signed = s.hub.signed_in.flatten();
    let mut out = vec![];
    if names.len() > FEW {
        let (key, of): (_, fn(&mut State) -> &mut TextEdit) = match hand {
            Hand::Left => ("repos-left", |s| &mut s.left.find_repo),
            Hand::Right => ("repos-right", |s| &mut s.right.find_repo),
        };
        let (frame, field) = k.find(key, &s.column(hand).find_repo, "Find a repository", of);
        out.push(frame.mx(2.).mb(6.).child(field));
    }
    for name in names.iter().filter(|n| holds(n, find)) {
        let on = here.as_deref().is_some_and(|h| same(h, name));
        let about = if on { format!("{name}, open now") } else { name.to_string() };
        let e = item(k, &icons::REPO, name.rsplit('/').next().unwrap_or(name), about).key(name.to_string()).fill(if on { k.t.raise } else { NOTHING });
        let e = if on {
            e.child(icon(&icons::CHECK, 18.).color(k.t.ink))
        } else if mine.is_some() && !own(name) {
            let gone = name.to_string();
            e.child(k.ico(&icons::CLOSE, "Remove from this list", false).on_press(move |s: &mut State| s.forget_repo(&gone)))
        } else {
            e
        };
        let name = name.to_string();
        out.push(e.on_press(move |s: &mut State| {
            s.column_mut(hand).choosing = Choosing::Nothing;
            if !on {
                s.open_repo(hand, &name, None, None);
            }
        }));
    }
    match &s.hub.mine {
        Some(Loaded::Failed(e)) => {
            out.push(k.problem(e.clone()));
            out.push(row().w_full().justify_center().py(8.).child(k.line(None, "Try again").on_press(State::ask_mine)));
        }
        Some(Loaded::Coming) if signed.is_some() => out.push(k.loading()),
        Some(Loaded::Here(l)) if l.is_empty() && signed == Some(Reach::Chosen) => {
            out.push(k.note("Your token is not for any repository. Make one on GitHub that is."));
        }
        _ => {}
    }
    if !names.is_empty() || signed.is_some() {
        out.push(k.rule().my(8.));
    }
    if s.hub.signed_in == Some(None) {
        out.push(item(k, &icons::KEY_ROUND, "Sign in to GitHub", "To see your own repositories".into()).on_press(|s: &mut State, tx: &mut Tx| s.ask_token("", tx)));
    }
    out.push(item(k, &icons::LINK, "Open a repository by link", "Any public one".into()).on_press(move |s: &mut State, tx: &mut Tx| s.open_link(hand, tx)));
    #[cfg(not(target_os = "android"))]
    out.push(
        item(k, &icons::FOLDER, "Open a folder", format!("From this {DEVICE}"))
            .on_press(move |_: &mut State, tx: &mut Tx| crate::desktop::pick_folder(tx, move |s, path| s.open_in(hand, &path))),
    );
    out.push(
        item(k, &icons::FOLDER_OPEN, "Open a file or zip", format!("From this {DEVICE}"))
            .on_press(move |s: &mut State, tx: &mut Tx| crate::platform::pick(s, tx, move |s, path, _| s.open_in(hand, &path))),
    );
    out
}

/// What darkens the window behind a dialog.
pub fn veil(dismiss: impl Fn(&mut State) + 'static) -> El {
    col().pin(Some(0.), Some(0.), Some(0.), Some(0.)).fill(Color::BLACK.alpha(0.53)).on_press(dismiss)
}

pub fn link_window(s: &State, k: &Kit) -> Option<El> {
    const WIDTH: f32 = 460.;
    s.hub.linking?;
    let (t, h) = (&k.t, &s.hub);
    let link = read_link(&h.link.text);
    let off = h.link_task.busy || link.is_none();
    let field = k.typing("link", &h.link, "owner/name", mono(14.), |s| &mut s.hub.link).grow(1.).min_w(0.).on_submit(|s: &mut State, _| s.follow_link());
    let failed = !h.link_task.error.is_empty();
    let token = link.filter(|_| failed).map(|l| k.line(None, "Use a token for it").h(36.).on_press(move |s: &mut State, tx: &mut Tx| s.ask_token(&l.repo, tx)));
    let form = col()
        .w_full()
        .px(24.)
        .py(22.)
        .gap(14.)
        .items_start()
        .child(text("Name or link").font(bold(14.)).color(t.ink))
        .child(row().w_full().h(40.).px(12.).items_center().radius(9.).border(1., t.line).fill(t.bg).child(field))
        .child(text("Links to a model, a branch or a pull request work too.").font(font(14.)).color(t.soft).wrap())
        .children(failed.then(|| k.problem(h.link_task.error.clone()).padding(0.)))
        .child(k.primary(if h.link_task.busy { "Opening" } else { "Open" }).disabled(off).opacity(if off { 0.4 } else { 1. }).on_press(State::follow_link))
        .children(token);
    let head = k
        .head()
        .justify_between()
        .child(text("Open a repository").font(bold(13.)).color(t.ink).px(6.))
        .child(k.ico(&icons::CLOSE, "Close", false).help_keys(["Esc"]).on_press(|s: &mut State| s.hub.linking = None));
    let sheet = col()
        .key("link-window")
        .role("dialog")
        .label("Open a repository")
        .w(WIDTH.min(s.room.get().0 - 32.))
        .clip_rounded(13.)
        .fill(t.panel)
        .border(1., t.line)
        .radius(13.)
        .modal(true, |s: &mut State| s.hub.linking = None)
        .child(head)
        .child(k.rule())
        .child(form);
    Some(veil(|s| s.hub.linking = None).key("link-veil").center().child(sheet))
}

/// The part of the settings that signs in to GitHub and out of it.
pub fn account(s: &State, k: &Kit) -> El {
    let h = &s.hub;
    let part = col().key("account").w_full().gap(4.).on_mount(|s: &mut State, _| s.ask_mine());
    if h.signed_in.flatten().is_some() && h.token_for.is_empty() {
        return part.child(k.about("Signed in. Your repositories are in the panel on the left.")).child(k.wide("Sign out, or use another token").on_press(State::sign_out));
    }
    let page = token_page(&h.token_for);
    let which = if h.token_for.is_empty() { "those you want to see here" } else { &h.token_for };
    let off = h.token_task.busy || h.token.text.trim().is_empty();
    let field = k.typing("token", &h.token, "github_pat_…", mono(13.), |s| &mut s.hub.token).secure().label("GitHub token").grow(1.).min_w(0.);
    let git = (!PHONE).then(|| k.wide("Use git's sign-in").disabled(h.token_task.busy).on_press(|s: &mut State| s.sign_in(false)));
    part.child(k.wide("Make a token on GitHub").on_press(move |s: &mut State, tx: &mut Tx| browse(s, &page, tx)))
        .child(k.about(format!("Under Repository access choose Only select repositories and pick {which}. Then paste it:")))
        .child(row().w_full().h(k.pick(32., 44.)).px(10.).items_center().radius(7.).border(1., k.t.line).fill(k.t.bg).child(field.on_submit(|s: &mut State, _| s.sign_in(true))))
        .children((!h.token_task.error.is_empty()).then(|| k.problem(h.token_task.error.clone()).px(0.)))
        .child(k.wide(if h.token_task.busy { "Signing in" } else { "Sign in" }).disabled(off).opacity(if off { 0.4 } else { 1. }).on_press(|s: &mut State| s.sign_in(true)))
        .children(git)
        .child(k.about(format!("Facet only reads. The token is kept encrypted on this {DEVICE}.")))
}
