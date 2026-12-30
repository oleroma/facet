//! Models inside zips: on disk, attached to a GitHub release, or made by a build. A model in one has an address,
//! zip://source/path, which works wherever the app takes a file path. A model attached on its own counts as a zip of one.

use crate::downloads::Downloads;
use crate::github::GitHub;
use crate::tree::{beside, by_name, name_of};
use crate::*;
use facet_engine::zip::{self, Entry, Source};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Mutex;

const PREFIX: &str = "zip://";
/// Begins the source of what GitHub holds; the rest is the path of its API that downloads it.
const GITHUB: &str = "github:";
/// What an address leaves as it is.
pub(crate) const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// A file to look into.
#[derive(Clone, PartialEq, Debug)]
pub struct Archive {
    /// Its path on disk, or `github:` and the path of GitHub's API.
    pub source: String,
    pub file: String,
    /// What to call the version that its models are, such as "v2.1".
    pub label: String,
}

pub fn in_zip(address: &str) -> bool {
    address.starts_with(PREFIX)
}
pub fn root_of(source: &str) -> String {
    format!("{PREFIX}{}", utf8_percent_encode(source, ESCAPED))
}
/// The source and the path in it.
pub fn zip_place(address: &str) -> (String, String) {
    let rest = address.strip_prefix(PREFIX).unwrap_or(address);
    let (source, path) = rest.split_once('/').unwrap_or((rest, ""));
    (percent_decode_str(source).decode_utf8_lossy().into_owned(), path.into())
}
pub fn on_disk(file: &str) -> Archive {
    Archive { source: file.into(), file: name_of(file).into(), label: name_of(file).into() }
}
pub fn release_file(repo: &str, id: u64) -> String {
    format!("{GITHUB}/repos/{repo}/releases/assets/{id}")
}
pub fn build_file(repo: &str, id: u64) -> String {
    format!("{GITHUB}/repos/{repo}/actions/artifacts/{id}/zip")
}
/// The path of GitHub's API that a source stands for.
pub fn api_path(source: &str) -> Option<&str> {
    source.strip_prefix(GITHUB)
}
/// The repository on GitHub that a zip comes from.
pub fn repo_of(address: &str) -> Option<String> {
    let (source, _) = zip_place(address);
    let mut parts = api_path(&source)?.strip_prefix("/repos/")?.split('/');
    Some(format!("{}/{}", parts.next()?, parts.next()?))
}

/// Files and labels of the zips that were looked into, by source: addresses alone don't hold them.
static KNOWN: Mutex<Vec<Archive>> = Mutex::new(Vec::new());
fn known(address: &str) -> Archive {
    let (source, _) = zip_place(address);
    let list = KNOWN.lock().unwrap();
    list.iter().find(|a| a.source == source).cloned().unwrap_or_else(|| on_disk(&source))
}
pub fn label_of(address: &str) -> String {
    known(address).label
}
pub fn file_of(address: &str) -> String {
    known(address).file
}

/// Macs add these next to every file.
fn is_noise(path: &str) -> bool {
    path.split('/').any(|s| s == "__MACOSX" || s.starts_with("._"))
}

struct OnDisk(PathBuf);

impl OnDisk {
    fn open(&self) -> Res<std::fs::File> {
        std::fs::File::open(&self.0).map_err(|_| format!("{} is not there any more", self.0.file_name().unwrap_or_default().to_string_lossy()))
    }
}
impl Source for OnDisk {
    fn size(&self) -> Res<u64> {
        self.open()?.metadata().map(|m| m.len()).map_err(|e| e.to_string())
    }
    fn read(&self, start: u64, length: u64) -> Res<Vec<u8>> {
        let mut f = self.open()?;
        let mut out = Vec::new();
        f.seek(SeekFrom::Start(start)).and_then(|_| f.take(length).read_to_end(&mut out)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

pub struct Archives {
    pub downloads: Downloads,
    entries: Mutex<HashMap<String, Arc<Vec<Entry>>>>,
}

fn model_paths(l: &[Entry]) -> Vec<String> {
    let mut paths: Vec<String> = l.iter().map(|e| &e.path).filter(|p| is_model(p) && !is_noise(p)).cloned().collect();
    paths.sort_by(|a, b| by_name(a, b));
    paths
}

/// Names the content of a file in a zip, wherever that zip is.
fn id_of(source: &str, e: &Entry) -> String {
    /// Enough of a path to tell it from others.
    const TAIL: usize = 80;
    if e.crc != 0 {
        return format!("z{:x}-{}", e.crc, e.size);
    }
    let plain: String = source.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("z{}", &plain[plain.len().saturating_sub(TAIL)..])
}

impl Archives {
    pub fn new(downloads: Downloads) -> Self {
        Archives { downloads, entries: Mutex::default() }
    }

    fn file(&self, source: &str) -> Res<OnDisk> {
        match api_path(source) {
            Some(p) => self.downloads.place(p).map(OnDisk),
            None => Ok(OnDisk(source.into())),
        }
    }

    /// Looks into a zip, downloading it first if it is on GitHub and not here yet. Gives the paths of its models.
    pub fn open(&self, a: &Archive, github: &GitHub) -> Res<Vec<String>> {
        {
            let mut known = KNOWN.lock().unwrap();
            known.retain(|k| k.source != a.source);
            known.push(a.clone());
        }
        if let Some(l) = self.entries.lock().unwrap().get(&a.source) {
            return Ok(model_paths(l));
        }
        if let Some(p) = api_path(&a.source) {
            self.downloads.get(p, || Ok(github.file(p)?))?;
        }
        let file = self.file(&a.source)?;
        let list = if ending(&a.file) == "zip" {
            zip::list(&file)?
        } else {
            let size = file.size()?;
            vec![Entry { path: a.file.clone(), size, packed: size, at: 0, method: 0, locked: false, crc: 0 }]
        };
        let paths = model_paths(&list);
        self.entries.lock().unwrap().insert(a.source.clone(), Arc::new(list));
        Ok(paths)
    }

    /// Forgets what a zip held, to look into it again.
    pub fn forget(&self, source: &str) {
        self.entries.lock().unwrap().remove(source);
    }

    fn list(&self, source: &str) -> Arc<Vec<Entry>> {
        self.entries.lock().unwrap().get(source).cloned().unwrap_or_default()
    }

    fn content(&self, address: &str, wanted: impl Fn(&Entry) -> bool) -> Res<(Vec<u8>, String)> {
        let (source, _) = zip_place(address);
        let list = self.list(&source);
        let e = list.iter().find(|e| wanted(e)).ok_or_else(|| format!("That is not in {}", file_of(address)))?;
        let file = self.file(&source)?;
        let data = if ending(&file_of(address)) == "zip" { zip::read(&file, e)? } else { file.read(0, e.size)? };
        Ok((data, id_of(&source, e)))
    }

    /// What a picture of a model in a zip needs to know.
    pub fn version(&self, address: &str) -> Res<Revision> {
        let (source, path) = zip_place(address);
        let list = self.list(&source);
        let e = list.iter().find(|e| e.path == path).ok_or_else(|| format!("That is not in {}", file_of(address)))?;
        Ok(Revision {
            hash: path.clone(),
            blob: id_of(&source, e),
            size: e.size,
            path,
            status: Status::Added,
            author: String::new(),
            date: String::new(),
            subject: String::new(),
            body: String::new(),
            refs: vec![],
            from: None,
        })
    }

    pub(crate) fn read(&self, address: &str) -> Res<File> {
        let (_, path) = zip_place(address);
        let (data, id) = self.content(address, |e| e.path == path)?;
        Ok(File { data: Arc::new(data), id })
    }
    pub(crate) fn sibling(&self, address: &str, rel: &str) -> Res<Vec<u8>> {
        let path = beside(&zip_place(address).1, rel)?.to_lowercase();
        Ok(self.content(address, |e| e.path.to_lowercase() == path)?.0)
    }
    pub(crate) fn blob(&self, root: &str, id: &str) -> Res<Data> {
        let (source, _) = zip_place(root);
        Ok(Arc::new(self.content(root, |e| id_of(&source, e) == id)?.0))
    }
    pub(crate) fn models(&self, address: &str) -> Res<RepoModels> {
        let (source, _) = zip_place(address);
        Ok(RepoModels { root: root_of(&source), paths: model_paths(&self.list(&source)), cut: false })
    }
    pub(crate) fn folder(&self, address: &str) -> Res<Vec<String>> {
        let (_, path) = zip_place(address);
        let folder = &path[..path.rfind('/').map_or(0, |i| i + 1)];
        let RepoModels { root, paths, .. } = self.models(address)?;
        Ok(paths.iter().filter(|p| p.strip_prefix(folder).is_some_and(|n| !n.contains('/'))).map(|p| format!("{root}/{p}")).collect())
    }
}
