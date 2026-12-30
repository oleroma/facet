//! A repository on this device as it was at one of its commits. Nothing is checked out: a model there has an address,
//! commit://hash/repository/path, which works wherever the app takes a file path.

use crate::archive::ESCAPED;
use percent_encoding::{percent_decode_str, utf8_percent_encode};

const PREFIX: &str = "commit://";

#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub commit: String,
    /// The repository's folder.
    pub root: String,
    pub path: String,
}

pub fn in_commit(address: &str) -> bool {
    address.starts_with(PREFIX)
}
pub fn root_of(repository: &str, commit: &str) -> String {
    format!("{PREFIX}{commit}/{}", utf8_percent_encode(repository, ESCAPED))
}
pub fn place_of(address: &str) -> Place {
    let mut parts = address.strip_prefix(PREFIX).unwrap_or(address).splitn(3, '/');
    let mut next = || parts.next().unwrap_or("");
    let (commit, root, path) = (next(), next(), next());
    Place { commit: commit.into(), root: percent_decode_str(root).decode_utf8_lossy().into_owned(), path: path.into() }
}
/// The root of the repository itself, whether or not one of its commits shows.
pub fn home_of(root: &str) -> String {
    if in_commit(root) { place_of(root).root } else { root.into() }
}
