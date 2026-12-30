//! The folders of a repository that lead to models, for the panel on the left, and finding models by name.

use crate::{archive, github};
use std::cmp::Ordering;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Folder {
    /// A folder that holds nothing but one other folder shares a row with it, as in "parts/left".
    pub name: String,
    /// From the root of the repository.
    pub path: String,
    pub folders: Vec<Folder>,
    /// Paths from the root of the repository.
    pub models: Vec<String>,
}

/// The last part of a path, whatever its slashes.
pub fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// By name, with numbers in counting order and whatever the case.
pub fn by_name(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
        let digits: String = std::iter::from_fn(|| it.next_if(char::is_ascii_digit)).collect();
        digits.trim_start_matches('0').to_string()
    };
    loop {
        let order = match (x.peek(), y.peek()) {
            (None, None) => return a.cmp(b),
            (None, _) => Ordering::Less,
            (_, None) => Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let (p, q) = (number(&mut x), number(&mut y));
                p.len().cmp(&q.len()).then(p.cmp(&q))
            }
            (Some(&p), Some(&q)) => {
                x.next();
                y.next();
                let group = |c: char| (c.is_alphabetic(), c.is_ascii_digit());
                group(p).cmp(&group(q)).then_with(|| p.to_lowercase().cmp(q.to_lowercase()))
            }
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

fn parent(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// Only folders with a model somewhere inside are there, because only paths of models come in.
pub fn folder_tree(paths: &[String]) -> Folder {
    let mut root = Folder::default();
    for p in paths {
        let mut at = &mut root;
        for (i, _) in p.match_indices('/') {
            let path = &p[..i];
            let k = at.folders.iter().rposition(|f| f.path == path).unwrap_or_else(|| {
                at.folders.push(Folder { name: name_of(path).into(), path: path.into(), ..Folder::default() });
                at.folders.len() - 1
            });
            at = &mut at.folders[k];
        }
        at.models.push(p.clone());
    }
    tidy(&mut root);
    root
}

fn tidy(f: &mut Folder) {
    f.models.sort_by(|a, b| by_name(name_of(a), name_of(b)));
    for g in &mut f.folders {
        while g.models.is_empty() && g.folders.len() == 1 {
            let inner = g.folders.remove(0);
            *g = Folder { name: format!("{}/{}", g.name, inner.name), ..inner };
        }
        tidy(g);
    }
    f.folders.sort_by(|a, b| by_name(&a.name, &b.name));
}

/// Every model inside a folder, in the order the panel shows them.
pub fn models_in(f: &Folder) -> Vec<String> {
    f.folders.iter().flat_map(models_in).chain(f.models.iter().cloned()).collect()
}

/// Does the text have every word of the search somewhere, in any order?
pub fn holds(text: &str, find: &str) -> bool {
    let text = text.to_lowercase();
    find.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

/// The paths that a search finds, by the names of files and folders. A path may be typed the Windows way.
pub fn find_models(paths: &[String], find: &str) -> Vec<String> {
    let find = find.replace('\\', "/");
    paths.iter().filter(|p| holds(p, &find)).cloned().collect()
}

/// Is `path` somewhere inside `folder`?
pub fn holds_path(folder: &str, path: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// What to open for a path in the repository at `root`.
pub fn address_in(root: &str, path: &str) -> String {
    let top = root.strip_suffix(['/', '\\']).unwrap_or(root);
    if root.contains('\\') { format!("{top}\\{}", path.replace('/', "\\")) } else { format!("{top}/{path}") }
}

/// The name of the repository at `root`.
pub fn repo_name(root: &str) -> String {
    if archive::in_zip(root) {
        return archive::file_of(root);
    }
    if github::on_github(root) {
        return name_of(&github::place_of(root).repo).into();
    }
    root.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(root).into()
}

/// How many of the folders right above two files have the same names.
fn shared_folders(a: &str, b: &str) -> usize {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    a.rsplit('/').skip(1).zip(b.rsplit('/').skip(1)).take_while(|(x, y)| x == y).count()
}

fn without_ending(name: &str) -> &str {
    name.rfind('.').map_or(name, |i| &name[..i])
}

/// A model's name without its ending and its number: bracket for bracket-v2.stl.
fn stem(path: &str) -> String {
    let name = without_ending(name_of(path)).to_lowercase();
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if bare.len() == name.len() {
        return name;
    }
    let bare = bare.strip_suffix('v').unwrap_or(bare);
    bare.trim_end_matches(|c: char| c.is_whitespace() || "._-".contains(c)).into()
}

/// bracket.stl and bracket-v2.stl are versions of one model; part-1.stl and part-2.stl need not be.
pub fn related(a: &str, b: &str) -> bool {
    let (x, y) = (without_ending(name_of(a)).to_lowercase(), without_ending(name_of(b)).to_lowercase());
    let (short, long) = if x.len() <= y.len() { (x, y) } else { (y, x) };
    let Some(rest) = long.strip_prefix(&short).filter(|_| short.chars().count() > 2) else { return false };
    let mut c = rest.chars();
    match c.next() {
        Some('v') => c.next().is_some_and(|d| d.is_ascii_digit()),
        Some(d) => d.is_ascii_digit() || d.is_whitespace() || "._(-".contains(d),
        None => false,
    }
}

/// Which model in a zip is the open one.
#[derive(Clone, PartialEq, Debug)]
pub struct Match {
    /// Only when its name leaves no doubt.
    pub sure: Option<String>,
    /// The ones to choose from, best first.
    pub close: Vec<String>,
}

pub fn match_in(paths: &[String], path: &str) -> Match {
    let name = name_of(path).to_lowercase();
    let mut named: Vec<String> = paths.iter().filter(|p| name_of(p).to_lowercase() == name).cloned().collect();
    named.sort_by_key(|p| std::cmp::Reverse(shared_folders(p, path)));
    match &named[..] {
        [] => {
            let mut close: Vec<String> = paths.iter().filter(|p| related(p, path) || stem(p) == stem(path)).cloned().collect();
            close.sort_by_key(|p| crate::ending(p) != crate::ending(path));
            Match { sure: None, close }
        }
        [a, b, ..] if shared_folders(a, path) == shared_folders(b, path) => Match { sure: None, close: named },
        [a, ..] => Match { sure: Some(a.clone()), close: named },
    }
}

/// Resolves a companion's path beside the model; it must stay inside the repository.
pub fn beside(model: &str, rel: &str) -> crate::Res<String> {
    let mut out: Vec<&str> = parent(model).split('/').filter(|s| !s.is_empty()).collect();
    let rel = rel.replace('\\', "/");
    for s in rel.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop().ok_or("Outside the repository")?;
            }
            s => out.push(s),
        }
    }
    Ok(out.join("/"))
}
