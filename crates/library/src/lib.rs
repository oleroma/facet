//! Where models come from: files on disk, versions in git, repositories on GitHub and zips. Everything here
//! waits for its answer, so it is called from background threads only.

pub mod archive;
pub mod cache;
pub mod downloads;
pub mod git;
pub mod github;
pub mod shelf;
pub mod tree;
pub mod watch;
pub mod web;

pub use facet_engine::parse::Res;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

pub type Data = Arc<Vec<u8>>;

/// The file formats that Facet opens. The same list is in packaging/installer.nsi, AndroidManifest.xml and Models.kt.
pub const FORMATS: [&str; 12] = ["stl", "obj", "glb", "gltf", "ply", "3mf", "fbx", "dae", "off", "3ds", "amf", "wrl"];

pub fn ending(name: &str) -> String {
    let name = tree::name_of(name);
    name.rfind('.').map_or(String::new(), |i| name[i + 1..].to_lowercase())
}
pub fn is_model(name: &str) -> bool {
    FORMATS.contains(&ending(name).as_str())
}
pub fn is_zip(path: &str) -> bool {
    ending(path) == "zip" && !archive::in_zip(path)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Status {
    Added,
    Changed,
    Renamed,
    Removed,
}

/// One version of a model.
#[derive(Clone, PartialEq, Debug)]
pub struct Revision {
    pub hash: String,
    pub author: String,
    /// As ISO 8601 writes it.
    pub date: String,
    pub subject: String,
    pub body: String,
    pub refs: Vec<String>,
    /// Names the content.
    pub blob: String,
    pub status: Status,
    pub path: String,
    /// The path it had before, when this version renamed it.
    pub from: Option<String>,
    pub size: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Repo {
    pub root: String,
    /// The model's path in it, with forward slashes.
    pub rel: String,
    pub branch: String,
    pub tracked: bool,
    /// The repository's page on GitHub.
    pub web: Option<String>,
}

/// Why a model has no history.
#[derive(Clone, PartialEq, Debug)]
pub enum NoRepo {
    /// Git is not installed.
    NoGit,
    NotInOne,
    /// Git refuses a folder that belongs to someone else.
    Unsafe(String),
    /// Android has not allowed Facet to read the folders around the model.
    NoAccess,
    /// Another app handed over a copy.
    Copy,
    Zip,
    SignedOut,
    Failed(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct History {
    pub repo: Result<Repo, NoRepo>,
    pub revisions: Vec<Revision>,
    /// The file differs from its last version.
    pub dirty: bool,
    pub truncated: bool,
}

impl History {
    pub fn none(why: NoRepo) -> Self {
        History { repo: Err(why), revisions: vec![], dirty: false, truncated: false }
    }
}

/// The models of a repository, as paths from its root.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct RepoModels {
    pub root: String,
    pub paths: Vec<String>,
    /// Too many for GitHub to list them all.
    pub cut: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fresh {
    /// Never committed.
    New,
    Changed,
}

/// The models that differ from the last commit, by their path from the root.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct RepoChanges {
    pub root: String,
    pub files: std::collections::BTreeMap<String, Fresh>,
}

/// A model's file.
pub struct File {
    pub data: Data,
    /// Names this content.
    pub id: String,
}

/// Git on this device: the installed program on a computer, a library on a phone.
pub trait Git: Send + Sync {
    fn history(&self, file: &str) -> History;
    /// Every model in the repository around a file, or nothing when there is none.
    fn models(&self, file: &str) -> Res<Option<RepoModels>>;
    fn changes(&self, file: &str) -> Res<Option<RepoChanges>>;
    /// `local` refuses what would have to be downloaded first.
    fn blob(&self, root: &str, sha: &str, local: bool) -> Res<Vec<u8>>;
    /// A file next to the model as it was in the same commit.
    fn sibling(&self, root: &str, rev: &str, model: &str, rel: &str) -> Res<Vec<u8>>;
    /// The content that a Git LFS pointer on disk stands for; anything else comes back as it is.
    fn smudge(&self, folder: &Path, data: Vec<u8>) -> Res<Vec<u8>>;
    /// The top of the repository around a file.
    fn root_of(&self, file: &str) -> Option<String>;
}

/// The calls for a model, wherever it is: a path on disk, an address on GitHub or one in a zip.
pub struct Library {
    pub git: Box<dyn Git>,
    pub github: github::GitHub,
    pub archives: archive::Archives,
    pub cache: cache::Cache,
}

/// Files that a model may name from elsewhere in its repository.
const COMPANIONS: [&str; 10] = ["mtl", "bin", "png", "jpg", "jpeg", "webp", "tga", "bmp", "gif", "ktx2"];

enum Kind {
    Disk,
    GitHub,
    Zip,
}

fn kind(address: &str) -> Kind {
    if archive::in_zip(address) {
        Kind::Zip
    } else if github::on_github(address) {
        Kind::GitHub
    } else {
        Kind::Disk
    }
}

/// Is it a file of its own on this device, not something on GitHub or in a zip?
pub fn is_local(address: &str) -> bool {
    matches!(kind(address), Kind::Disk)
}
/// The repository on GitHub that an address belongs to.
pub fn repo_of(address: &str) -> Option<String> {
    match kind(address) {
        Kind::Disk => None,
        Kind::GitHub => Some(github::place_of(address).repo),
        Kind::Zip => archive::repo_of(address),
    }
}

impl Library {
    pub fn read(&self, address: &str) -> Res<File> {
        match kind(address) {
            Kind::Zip => self.archives.read(address),
            Kind::GitHub => self.github.read(address),
            Kind::Disk => {
                let path = Path::new(address);
                let name = || path.file_name().unwrap_or_default().to_string_lossy();
                let info = std::fs::metadata(path).map_err(|_| format!("{} is not there any more", name()))?;
                let data = std::fs::read(path).map_err(|e| format!("{} could not be read: {e}", name()))?;
                let data = self.git.smudge(path.parent().unwrap_or(Path::new("")), data)?;
                let time = info.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_millis());
                Ok(File { data: Arc::new(data), id: format!("{time}-{}", info.len()) })
            }
        }
    }

    pub fn sibling(&self, address: &str, rel: &str) -> Res<Vec<u8>> {
        match kind(address) {
            Kind::Zip => self.archives.sibling(address, rel),
            Kind::GitHub => Ok(self.github.companion(&github::place_of(address), rel)?),
            Kind::Disk => {
                let missing = |_| format!("{rel} is missing");
                let folder = Path::new(address).parent().unwrap_or(Path::new("")).canonicalize().map_err(missing)?;
                let file = folder.join(rel.replace('\\', "/")).canonicalize().map_err(missing)?;
                // A model may name its companions beside it, or pictures and the like elsewhere in its repository. Nothing else.
                let allowed = file.starts_with(&folder)
                    || (COMPANIONS.contains(&ending(rel).as_str())
                        && self.git.root_of(address).and_then(|r| Path::new(&r).canonicalize().ok()).is_some_and(|r| file.starts_with(r)));
                if !allowed {
                    return Err(format!("{rel} is outside the model's folder"));
                }
                std::fs::read(file).map_err(|_| format!("{rel} could not be read"))
            }
        }
    }

    pub fn history(&self, address: &str) -> History {
        match kind(address) {
            Kind::Zip => History::none(NoRepo::Zip),
            Kind::GitHub => self.github.history(address).unwrap_or_else(|e| History::none(NoRepo::Failed(e.message))),
            Kind::Disk => self.git.history(address),
        }
    }

    pub fn models(&self, address: &str) -> Res<Option<RepoModels>> {
        match kind(address) {
            Kind::Zip => self.archives.models(address).map(Some),
            Kind::GitHub => Ok(Some(self.github.models(address)?)),
            Kind::Disk => self.git.models(address),
        }
    }

    pub fn changes(&self, address: &str) -> Res<Option<RepoChanges>> {
        match kind(address) {
            Kind::Disk => self.git.changes(address),
            _ => Ok(None),
        }
    }

    pub fn blob(&self, root: &str, sha: &str, local: bool) -> Res<Data> {
        match kind(root) {
            Kind::Zip => self.archives.blob(root, sha),
            Kind::GitHub => Ok(self.github.blob(&github::repo_at(root), sha)?),
            Kind::Disk => self.git.blob(root, sha, local).map(Arc::new),
        }
    }

    pub fn blob_sibling(&self, root: &str, rev: &str, model: &str, rel: &str) -> Res<Vec<u8>> {
        match kind(root) {
            Kind::Zip => self.archives.sibling(&format!("{root}/{model}"), rel),
            Kind::GitHub => Ok(self.github.companion(&github::Place { repo: github::repo_at(root), at: rev.into(), path: model.into() }, rel)?),
            Kind::Disk => self.git.sibling(root, rev, model, rel),
        }
    }

    /// The models in the same folder, in order.
    pub fn folder(&self, address: &str) -> Res<Vec<String>> {
        match kind(address) {
            Kind::Zip => self.archives.folder(address),
            Kind::GitHub => Ok(self.github.folder(address)?),
            Kind::Disk => {
                let folder = Path::new(address).parent().unwrap_or(Path::new(""));
                let names = std::fs::read_dir(folder).map_err(|e| e.to_string())?;
                let mut names: Vec<String> = names.filter_map(|n| n.ok()?.file_name().into_string().ok()).filter(|n| is_model(n)).collect();
                names.sort_by(|a, b| tree::by_name(a, b));
                Ok(names.into_iter().map(|n| folder.join(n).to_string_lossy().into_owned()).collect())
            }
        }
    }
}
