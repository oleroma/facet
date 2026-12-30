//! Facet on a phone. What only Android's own libraries can do is in `Host.kt`: git, the sign-in, and files of other apps.

use crate::state::{Line, State};
use facet_library::archive::Archives;
use facet_library::cache::Cache;
use facet_library::downloads::Downloads;
use facet_library::github::{GitHub, Tokens, ref_name};
use facet_library::web::Internet;
use facet_library::{Branch, Commit, Fresh, Git, Head, History, Library, NoRepo, Places, Repo, RepoChanges, RepoModels, Res, Revision, Status, is_local};
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use rune::{App, Tx};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Room for downloaded zips.
const DOWNLOADS: u64 = 1 << 29;

// ---- Asking Android ----

static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// Called by `Host.kt` before the first window.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_facet_viewer_Host_connect(env: JNIEnv, host: JClass) {
    let link = env.get_java_vm().and_then(|vm| Ok((vm, env.new_global_ref(host)?)));
    HOST.set(link.expect("Android gives its own classes")).ok();
}

const TEXT: &str = "Ljava/lang/String;";
const BYTES: &str = "[B";

enum Arg<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
    Flag(bool),
}

/// Calls a function of `Host.kt`. What it throws becomes the error.
fn call<T>(name: &str, args: &[Arg], gives: &str, read: impl FnOnce(&mut JNIEnv, JObject) -> jni::errors::Result<T>) -> Res<T> {
    let (vm, host) = HOST.get().ok_or("Android is not there yet")?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let signature: String = args
        .iter()
        .map(|a| {
            if let Arg::Text(_) = a {
                TEXT
            } else if let Arg::Bytes(_) = a {
                BYTES
            } else {
                "Z"
            }
        })
        .collect();
    let answer = env.with_local_frame(16, |env| {
        let mut given: Vec<JObject> = vec![];
        for a in args {
            given.push(match a {
                Arg::Text(t) => env.new_string(t)?.into(),
                Arg::Bytes(b) => env.byte_array_from_slice(b)?.into(),
                Arg::Flag(_) => JObject::null(),
            });
        }
        let values: Vec<JValue> = args.iter().zip(&given).map(|(a, o)| if let Arg::Flag(f) = a { JValue::Bool((*f).into()) } else { JValue::Object(o) }).collect();
        let class: &JClass = host.as_obj().into();
        let answer = env.call_static_method(class, name, format!("({signature}){gives}"), &values)?;
        let answer = if gives == "V" { JObject::null() } else { answer.l()? };
        read(env, answer)
    });
    answer.map_err(|e| thrown(&mut env).unwrap_or_else(|| e.to_string()).into())
}

/// The message of what a call threw.
fn thrown(env: &mut JNIEnv) -> Option<String> {
    let e = env.exception_occurred().ok().filter(|e| !e.is_null())?;
    env.exception_clear().ok()?;
    let message = env.call_method(&e, "getMessage", format!("(){TEXT}"), &[]).and_then(|m| m.l());
    let message = message.ok().filter(|m| !m.is_null()).and_then(|m| env.get_string(&JString::from(m)).map(String::from).ok());
    env.exception_clear().ok()?;
    Some(message.unwrap_or_else(|| "Android refused".into()))
}

fn text(name: &str, args: &[Arg]) -> Res<Option<String>> {
    call(name, args, TEXT, |env, o| if o.is_null() { Ok(None) } else { env.get_string(&JString::from(o)).map(|s| Some(s.into())) })
}
fn bytes(name: &str, args: &[Arg]) -> Res<Vec<u8>> {
    call(name, args, BYTES, |env, o| env.convert_byte_array(JByteArray::from(o)))
}
fn tell(name: &str, args: &[Arg]) -> Res<()> {
    call(name, args, "V", |_, _| Ok(()))
}
/// Tells Android something that it can do without an answer.
fn hint(name: &str, args: &[Arg]) {
    if let Err(e) = tell(name, args) {
        eprintln!("{name}: {}", String::from(e));
    }
}

// ---- Git, which is a Java library here ----

#[derive(Deserialize)]
struct Found {
    /// Why there is no history, if so.
    none: Option<String>,
    #[serde(default)]
    root: String,
    #[serde(default)]
    rel: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    tracked: bool,
    web: Option<String>,
    #[serde(default)]
    revisions: Vec<Version>,
    #[serde(default)]
    dirty: bool,
    #[serde(default)]
    truncated: bool,
}
#[derive(Deserialize)]
struct Version {
    hash: String,
    author: String,
    date: String,
    subject: String,
    body: String,
    refs: Vec<String>,
    blob: String,
    status: String,
    path: String,
    from: Option<String>,
    size: u64,
}
#[derive(Deserialize)]
struct Paths {
    root: String,
    paths: Vec<String>,
    branch: String,
    commit: String,
    web: Option<String>,
}
#[derive(Deserialize)]
struct Refs {
    branches: Vec<Named>,
    commits: Vec<Commits>,
}
#[derive(Deserialize)]
struct Named {
    name: String,
    at: String,
}
#[derive(Deserialize)]
struct Commits {
    hash: String,
    author: String,
    date: String,
    subject: String,
    refs: Vec<String>,
}
#[derive(Deserialize)]
struct Changes {
    root: String,
    files: BTreeMap<String, String>,
}

impl From<Version> for Revision {
    fn from(v: Version) -> Self {
        let status = match v.status.as_str() {
            "A" => Status::Added,
            "R" => Status::Renamed,
            "D" => Status::Removed,
            _ => Status::Changed,
        };
        let Version { hash, author, date, subject, body, refs, blob, path, from, size, .. } = v;
        Revision { hash, author, date, subject, body, refs, blob, status, path, from, size }
    }
}
impl From<Found> for History {
    fn from(f: Found) -> Self {
        let repo = match f.none.as_deref() {
            None => Ok(Repo { root: f.root, rel: f.rel, branch: f.branch, tracked: f.tracked, web: f.web }),
            Some("no-access") => Err(NoRepo::NoAccess),
            Some("copy") => Err(NoRepo::Copy),
            Some(_) => Err(NoRepo::NotInOne),
        };
        History { repo, revisions: f.revisions.into_iter().map(Revision::from).collect(), dirty: f.dirty, truncated: f.truncated }
    }
}

fn read<T: serde::de::DeserializeOwned>(json: &str) -> Res<T> {
    serde_json::from_str(json).map_err(|e| e.to_string().into())
}

/// The words of `Change` in `GitHistory.kt`.
fn fresh(files: BTreeMap<String, String>) -> BTreeMap<String, Fresh> {
    let one = |id: &str| match id {
        "new" => Fresh::New,
        "gone" => Fresh::Gone,
        _ => Fresh::Changed,
    };
    files.into_iter().map(|(path, id)| (path, one(&id))).collect()
}

struct JavaGit;

impl Git for JavaGit {
    fn history(&self, file: &str) -> History {
        let found = text("history", &[Arg::Text(file)]).and_then(|t| read::<Found>(&t.unwrap_or_default()));
        found.map_or_else(|e| History::none(NoRepo::Failed(e.into())), History::from)
    }
    fn models(&self, file: &str) -> Res<Option<RepoModels>> {
        let paths = text("models", &[Arg::Text(file)])?.map(|t| read::<Paths>(&t)).transpose()?;
        Ok(paths.map(|p| RepoModels { root: p.root, paths: p.paths, cut: false, head: Some(Head { branch: p.branch, commit: p.commit, web: p.web }) }))
    }
    fn changes(&self, file: &str) -> Res<Option<RepoChanges>> {
        let changes = text("changes", &[Arg::Text(file)])?.map(|t| read::<Changes>(&t)).transpose()?;
        Ok(changes.map(|c| RepoChanges { root: c.root, files: fresh(c.files) }))
    }
    fn places(&self, root: &str) -> Res<Places> {
        let r = read::<Refs>(&text("places", &[Arg::Text(root)])?.unwrap_or_default())?;
        let commit = |c: Commits| Commit { hash: c.hash, author: c.author, date: c.date, subject: c.subject, refs: c.refs };
        Ok(Places { branches: r.branches.into_iter().map(|b| Branch { name: b.name, at: b.at }).collect(), commits: r.commits.into_iter().map(commit).collect() })
    }
    fn models_at(&self, root: &str, commit: &str) -> Res<Vec<String>> {
        read(&text("modelsAt", &[Arg::Text(root), Arg::Text(commit)])?.unwrap_or_default())
    }
    fn changes_since(&self, root: &str, commit: &str) -> Res<BTreeMap<String, Fresh>> {
        read(&text("changesSince", &[Arg::Text(root), Arg::Text(commit)])?.unwrap_or_default()).map(fresh)
    }
    fn history_at(&self, root: &str, commit: &str, path: &str) -> History {
        let found = text("historyAt", &[Arg::Text(root), Arg::Text(commit), Arg::Text(path)]).and_then(|t| read::<Found>(&t.unwrap_or_default()));
        let found = found.map(|f| Found { branch: ref_name(commit), ..f });
        found.map_or_else(|e| History::none(NoRepo::Failed(e.into())), History::from)
    }
    fn blob(&self, root: &str, sha: &str, local: bool) -> Res<Vec<u8>> {
        bytes("blob", &[Arg::Text(root), Arg::Text(sha), Arg::Flag(local)])
    }
    fn sibling(&self, root: &str, rev: &str, model: &str, rel: &str) -> Res<Vec<u8>> {
        bytes("sibling", &[Arg::Text(root), Arg::Text(rev), Arg::Text(model), Arg::Text(rel)])
    }
    fn smudge(&self, folder: &Path, data: Vec<u8>) -> Res<Vec<u8>> {
        if facet_library::git::pointer(&data).is_none() {
            return Ok(data);
        }
        bytes("smudge", &[Arg::Text(&folder.to_string_lossy()), Arg::Bytes(&data)])
    }
    fn root_of(&self, file: &str) -> Option<String> {
        text("rootOf", &[Arg::Text(file)]).ok().flatten()
    }
}

/// The sign-in, encrypted with a key that never leaves the phone's key store.
struct Safe;

impl Tokens for Safe {
    fn get(&self) -> Option<String> {
        text("token", &[]).ok().flatten()
    }
    fn set(&self, token: Option<&str>) -> Res<()> {
        tell("setToken", &[Arg::Text(token.unwrap_or_default())])
    }
}

// ---- What the app asks for ----

pub fn git_token() -> Option<String> {
    None
}
pub fn ask_file_access() {
    hint("askFileAccess", &[]);
}
/// Names the window in the list of recent apps after its model, and lets Android bring the model back.
pub fn remember(address: &str) {
    hint("shown", &[Arg::Text(address), Arg::Flag(is_local(address))]);
}
/// Android asks which app opens this type, with the choice to always use it. No app may make itself the default.
pub fn choose_default(file: &str) -> Res<()> {
    tell("chooseDefault", &[Arg::Text(file)])
}
pub fn show_folder(file: &str) -> Res<()> {
    tell("showFolder", &[Arg::Text(file)])
}

pub fn pick(s: &State, _: &mut Tx, then: impl FnOnce(&mut State, String, &mut Tx) + Send + 'static) {
    // The call waits for the person, and then the file may have to be copied.
    s.work(
        "pick",
        || text("pick", &[]),
        |s, r, tx| match r {
            Ok(Some(path)) => then(s, path, tx),
            Ok(None) => {}
            Err(e) => s.complain(e),
        },
    );
}
pub fn save_picture(s: &State, name: String, png: Vec<u8>, _: &mut Tx) {
    s.work(
        "save",
        move || text("savePicture", &[Arg::Text(&name), Arg::Bytes(&png)]),
        |s, r, _| match r {
            Ok(at) => s.say(format!("Saved {}", at.unwrap_or_default())),
            Err(e) => s.complain(e),
        },
    );
}

// ---- The program ----

fn library(cache: &Path, line: &Line) -> Library {
    let line = line.clone();
    let tell = move |path: &str, got: u64| {
        let path = path.to_string();
        line.tell(move |s, _| s.downloaded(&path, got));
    };
    Library {
        git: Box::new(JavaGit),
        github: GitHub::new(Box::new(Internet::default()), Box::new(Safe)),
        archives: Archives::new(Downloads::new(cache.join("downloads"), DOWNLOADS, Box::new(tell))),
        cache: Cache::new(cache.join("thumbs")),
    }
}

/// What `MainActivity.kt` says through the address of a link: a model to open, something that went wrong, or that
/// Facet may now read all files.
fn heard(s: &mut State, address: &str, _: &mut Tx) {
    let plain = |t: &str| percent_encoding::percent_decode_str(t).decode_utf8_lossy().into_owned();
    if let Some(path) = address.strip_prefix("file://") {
        s.open(&plain(path));
    } else if let Some(why) = address.strip_prefix("facet://error/") {
        s.complain(plain(why));
    } else if address.starts_with("facet://access")
        && let Some(file) = s.file.clone()
    {
        s.open(&file);
    }
}

fn start() {
    let folder: PathBuf = rune::android::files_dir().unwrap_or_default();
    let cache = rune::android::cache_dir().unwrap_or_else(|| folder.clone());
    let line = Line::default();
    let app = App::new(crate::spec());
    line.connect(app.handle());
    let mine = line.clone();
    let app = app.init(move || {
        let mut s = State::new(mine.clone(), library(&cache, &mine), folder);
        s.start();
        s
    });
    crate::hooks(app, &line, Default::default()).on_open_url(heard).run();
}

rune::android_main!(start);
