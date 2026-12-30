//! Asks which model in a zip is the open one, when no name in it leaves no doubt.

use super::bits::Kit;
use super::github::veil;
use crate::icons;
use crate::state::{Side, State};
use crate::theme::*;
use facet_library::archive::root_of;
use facet_library::tree::{address_in, name_of};
use rune::{El, SurfaceFit, col, el, icon, row, text};

/// How many models it suggests before it shows all.
const SUGGESTED: usize = 3;
const WIDTH: f32 = 480.;

pub fn sheet(s: &State, k: &Kit) -> Option<El> {
    let (t, c) = (&k.t, s.choosing.as_ref()?);
    let path = s.open_path().unwrap_or_default();
    let name = name_of(&path);
    let all = c.all || c.close.is_empty();
    let twins = c.close.iter().any(|p| name_of(p).eq_ignore_ascii_case(name));
    let words = match (twins, all) {
        (true, _) => format!("{} has several files with that name.", c.zip.label),
        (false, true) => format!("{} has no file with that name.", c.zip.label),
        (false, false) => format!("{} has no file with that name. These are the closest.", c.zip.label),
    };
    let shown = if all { &c.paths[..] } else { &c.close[..c.close.len().min(SUGGESTED)] };
    let root = root_of(&c.zip.source);
    let picks = col().w_full().gap(8.).children(shown.iter().map(|p| pick(s, k, address_in(&root, p), p)));
    let more = (!all).then(|| {
        k.line(None, "Show all models in the zip").h(40.).w_full().on_press(|s: &mut State| {
            if let Some(c) = &mut s.choosing {
                c.all = true;
            }
        })
    });
    let small = s.small();
    let (w, h) = s.room.get();
    let e = col()
        .key("match")
        .role("dialog")
        .label(format!("Which one is {name}?"))
        .w(if small { w } else { WIDTH.min(w - 48.) })
        .max_h(h - if small { 60. } else { 48. })
        .px(16.)
        .py(18.)
        .gap(10.)
        .fill(t.panel)
        .border(1., t.line)
        .modal(true, |s: &mut State| s.choosing = None)
        .child(text(format!("Which one is {name}?")).font(bold(17.)).color(t.ink).wrap_anywhere())
        .child(text(words).font(TEXT).color(t.soft).wrap())
        .child(col().w_full().shrink().min_h(0.).scroll(Default::default()).child(picks))
        .children(more);
    let e = if small { e.corners([16., 16., 0., 0.]) } else { e.radius(13.) };
    let v = veil(|s| s.choosing = None).key("match-veil").items_center();
    Some(if small { v.justify_end().child(e) } else { v.justify_center().child(e) })
}

fn pick(s: &State, k: &Kit, address: String, path: &str) -> El {
    let t = &k.t;
    let picture = el().size(104., 65.).radius(7.).clip_rounded(7.).center().fill(t.raise);
    let picture = match s.thumbs.get(&address).and_then(|x| x.picture.as_ref()) {
        Some(p) => picture.pixels_fit(p, SurfaceFit::Fill),
        None => picture.child(icon(&icons::BOX, 20.).color(t.soft)),
    };
    let folder = path.rsplit_once('/').map(|(f, _)| k.soft(format!("{f}/")).wrap_anywhere());
    let want = address.clone();
    row()
        .key(path.to_string())
        .w_full()
        .padding(7.)
        .gap(13.)
        .items_center()
        .radius(11.)
        .border(1., t.line)
        .hover_fill(t.raise)
        .on_mount(move |s: &mut State, _| s.want_model(&want))
        .child(picture)
        .child(col().grow(1.).min_w(0.).child(text(name_of(path).to_string()).font(bold(13.)).color(t.ink).wrap_anywhere()).children(folder))
        .on_press(move |s: &mut State| {
            s.choosing = None;
            s.compare(Side::File(address.clone()), Side::Work, false, false);
        })
}
