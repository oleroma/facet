//! The repositories on GitHub that were added to Facet. The first is the one it opens next time.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub name: String,
    /// Its branch.
    pub at: String,
    /// The model that was open last.
    pub path: Option<String>,
}

pub fn find<'a>(list: &'a [Kept], name: &str) -> Option<&'a Kept> {
    list.iter().find(|x| x.name.eq_ignore_ascii_case(name))
}

/// The list with this repository first. Without a path it keeps the one it had on the same branch.
pub fn with_first(list: &[Kept], k: Kept) -> Vec<Kept> {
    let had = find(list, &k.name);
    let path = k.path.or_else(|| had.filter(|h| h.at == k.at)?.path.clone());
    std::iter::once(Kept { path, name: k.name.clone(), at: k.at }).chain(without(list, &k.name)).collect()
}

pub fn without(list: &[Kept], name: &str) -> Vec<Kept> {
    list.iter().filter(|x| !x.name.eq_ignore_ascii_case(name)).cloned().collect()
}
