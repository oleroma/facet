//! The bar at the top of the window.

use super::bits::{Kit, More};
use super::mark;
use crate::column::Hand;
use crate::icons;
use crate::place::Panel;
use crate::state::State;
use crate::theme::*;
use facet_library::{archive, github, tree::name_of};
use rune::{Cx, El, Tx, col, el, icon, row, text};

pub fn pick_file(s: &mut State, tx: &mut Tx) {
    crate::platform::pick(s, tx, |s, path, _| s.open(&path));
}

pub fn title(s: &State, k: &Kit, cx: &Cx<State>) -> El {
    let (t, small, p) = (&k.t, s.small(), s.shown());
    let dark = s.look().dark;
    let chrome = cx.chrome_insets();
    let mut bar =
        row().key("title").w_full().pl(chrome.leading + if small { 6. } else { 12. }).pr(chrome.trailing + 8.).gap(if small { 2. } else { 10. }).items_center().window_drag();
    if !small {
        bar = bar.child(mark(k));
    }
    bar = bar.child(k.ico(&icons::PANEL_LEFT, "Repository", p.tree).help_keys(["T"]).on_press(|s: &mut State| s.toggle(Panel::Tree)));
    if !small {
        bar = bar.child(k.ghosty(Some(&icons::FOLDER_OPEN), "Open", false).help("Open a model on the left").help_keys(["Ctrl", "O"]).on_press(pick_file)).child(
            k.ghosty(Some(&icons::LINK), "Repo link", false)
                .help("Open a repository on GitHub by its name or a link")
                .on_press(|s: &mut State, tx: &mut Tx| s.open_link(Hand::Left, tx)),
        );
    }
    bar = bar.child(crumb(s, k));
    let mut nav = row().gap(if small { 0. } else { 4. }).items_center();
    if let (true, Some(f)) = (s.siblings.len() > 1, &s.file) {
        let at = s.siblings.iter().position(|x| x == f).map_or(0, |i| i + 1);
        nav = nav.child(k.ico(&icons::CHEVRON_LEFT, "Previous model in this folder", false).on_press(|s: &mut State| s.step(-1)));
        if !small {
            nav = nav.child(text(format!("{at} of {}", s.siblings.len())).font(TEXT).color(t.soft));
        }
        nav = nav.child(k.ico(&icons::CHEVRON_RIGHT, "Next model in this folder", false).on_press(|s: &mut State| s.step(1)));
        if !small {
            nav = nav.child(el().w(4.));
        }
    }
    if !small {
        let (i, name) = if dark { (&icons::SUN, "Light theme") } else { (&icons::MOON, "Dark theme") };
        nav = nav.child(k.ico(i, name, false).on_press(|s: &mut State| s.set(|l| l.dark = !l.dark)));
    }
    let off = small && s.file.is_none();
    nav = nav.child(k.ico(&icons::SLIDERS_HORIZONTAL, "Settings", p.view).help_keys(["V"]).on_press(|s: &mut State| s.toggle(Panel::View))).child(
        k.ico(&icons::PANEL_RIGHT, "History", p.history).help_keys(["H"]).disabled(off).opacity(if off { 0.4 } else { 1. }).on_press(|s: &mut State| s.toggle(Panel::History)),
    );
    bar.child(nav)
}

/// The two versions that are compared.
pub fn pair(s: &State, k: &Kit) -> Option<El> {
    let c = s.compare.as_ref()?;
    let name = |side, color| text(s.side_name(side)).font(mono(12.)).color(color).truncate().shrink();
    let arrow = icon(&icons::CHEVRON_RIGHT, 12.).color(k.t.soft);
    Some(row().gap(4.).items_center().min_w(0.).max_w(240.).child(name(&c.old, k.t.del)).child(arrow).child(name(&c.new, k.t.add)))
}

fn crumb(s: &State, k: &Kit) -> El {
    let t = &k.t;
    let Some(f) = &s.file else { return el().grow(1.) };
    let small = s.small();
    let name = text(name_of(f).to_string()).font(bold(if small { 15. } else { 13. })).color(t.ink).truncate().shrink().help(f.clone());
    let branch = s.repo.as_ref().and_then(|r| r.as_ref().ok()).map(|r| r.branch.clone());
    if small {
        return col().grow(1.).min_w(0.).px(6.).child(name).children(whence(s, k, branch));
    }
    let e = row().grow(1.).min_w(0.).gap(12.).items_center().clip().child(name);
    let e = e.children(branch.map(|b| row().gap(4.).items_center().child(icon(&icons::GIT_BRANCH, 13.).color(t.soft)).child(text(b).font(TEXT).color(t.soft))));
    e.children(s.dirty.then(|| text("Uncommitted changes").font(TEXT).color(t.changed)))
}

/// Under the name on a small screen: the two versions that are compared, or where the model is from.
fn whence(s: &State, k: &Kit, branch: Option<String>) -> Option<El> {
    if s.comparing() {
        return pair(s, k);
    }
    let f = s.file.as_ref()?;
    let from = if archive::in_zip(f) {
        archive::label_of(f)
    } else if github::on_github(f) {
        let p = github::place_of(f);
        format!("{}, {}", name_of(&p.repo), github::ref_name(&p.at))
    } else {
        branch?
    };
    Some(k.soft(from).truncate())
}
