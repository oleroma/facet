//! GitHub, zips and downloads, with a stand-in for the web.

use facet_library::archive::{self, *};
use facet_library::downloads::Downloads;
use facet_library::github::*;
use facet_library::shelf::{Kept, with_first};
use facet_library::web::{Answer, Request, Web};
use facet_library::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex};

type Reply = Box<dyn Fn(&Request) -> Res<Answer> + Send + Sync>;
struct Fake {
    reply: Reply,
    asked: Arc<Mutex<Vec<Request>>>,
}
impl Web for Fake {
    fn send(&self, r: &Request) -> Res<Answer> {
        self.asked.lock().unwrap().push(r.clone());
        (self.reply)(r)
    }
}
#[derive(Default, Clone)]
struct Memory(Arc<Mutex<Option<String>>>);
impl Tokens for Memory {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, t: Option<&str>) -> Res<()> {
        *self.0.lock().unwrap() = t.map(String::from);
        Ok(())
    }
}

fn answer(status: u16, body: impl Into<Vec<u8>>) -> Res<Answer> {
    Ok(Answer { status, location: None, body: Box::new(Cursor::new(body.into())) })
}
fn ok(v: Value) -> Res<Answer> {
    answer(200, v.to_string())
}
type Asked = Arc<Mutex<Vec<Request>>>;
fn signed(token: Option<&str>, reply: impl Fn(&Request) -> Res<Answer> + Send + Sync + 'static) -> (GitHub, Asked, Memory) {
    let asked = Asked::default();
    let store = Memory(Arc::new(Mutex::new(token.map(String::from))));
    (GitHub::new(Box::new(Fake { reply: Box::new(reply), asked: asked.clone() }), Box::new(store.clone())), asked, store)
}
fn github(reply: impl Fn(&Request) -> Res<Answer> + Send + Sync + 'static) -> GitHub {
    signed(Some("secret"), reply).0
}
/// GitHub with the rest of the app, where a call goes by address.
fn library(github: GitHub, folder: &std::path::Path) -> Library {
    let downloads = Downloads::new(folder.join("downloads"), 100, Box::new(|_, _| {}));
    Library { git: Box::new(git::GitProgram::default()), github, archives: Archives::new(downloads), cache: cache::Cache::new(folder.join("cache")) }
}
fn header<'a>(r: &'a Request, k: &str) -> Option<&'a str> {
    r.headers.iter().find(|h| h.0 == k).map(|h| h.1.as_str())
}

#[test]
fn keeps_every_part_of_an_address() {
    let p = Place { repo: "ann/cups".into(), at: "feature/50% é".into(), path: "my parts/a#1.stl".into() };
    assert_eq!(place_of(&address_of(&p)), p);
    assert!(on_github(&address_of(&p)) && !on_github("/storage/emulated/0/a.stl"));
}

#[test]
fn reads_the_links_people_paste() {
    let link = |repo: &str| Link { repo: repo.into(), ..Link::default() };
    assert_eq!(read_link("https://github.com/ann/cups.git"), Some(link("ann/cups")));
    assert_eq!(read_link("github.com/ann/cups/pull/12/files#diff"), Some(Link { pull: Some(12), ..link("ann/cups") }));
    assert_eq!(
        read_link("https://github.com/ann/cups/blob/main/my%20parts/a.STL?raw=true"),
        Some(Link { at: Some("main".into()), path: Some("my parts/a.STL".into()), tail: Some("main/my parts/a.STL".into()), ..link("ann/cups") })
    );
    assert_eq!(read_link("https://github.com/ann/cups/tree/dev"), Some(Link { at: Some("dev".into()), tail: Some("dev".into()), ..link("ann/cups") }));
    for t in ["cups", "https://example.com/ann/cups", "https://github.com/ann/cups/issues/3"] {
        assert_eq!(read_link(t), None, "{t}");
    }
}

#[test]
fn keeps_companions_inside_the_repository() {
    assert_eq!(tree::beside("a/b/m.gltf", "../tex\\wood.png").unwrap(), "a/tex/wood.png");
    assert!(tree::beside("m.gltf", "../x").unwrap_err().contains("Outside"));
}

struct Was {
    oid: &'static str,
    blob: &'static str,
    merge: bool,
}
fn c(oid: &'static str, blob: &'static str) -> Was {
    Was { oid, blob, merge: false }
}
/// GitHub with these commits per path, newest first, and these renames by commit: from, to and the old content.
fn repository(paths: Vec<(&'static str, Vec<Was>)>, renames: Vec<(&'static str, [&'static str; 3])>) -> GitHub {
    github(move |r| {
        let Some(body) = &r.body else {
            let found = renames.iter().find(|x| r.url.contains(&format!("/commits/{}?", x.0)));
            return ok(
                json!({ "files": found.map(|(_, [from, to, _])| json!({ "filename": to, "previous_filename": from, "status": "renamed" })).into_iter().collect::<Vec<_>>() }),
            );
        };
        let q: Value = serde_json::from_str(body).unwrap();
        let (query, v) = (q["query"].as_str().unwrap(), &q["variables"]);
        if query.contains("refPrefix") {
            return ok(json!({ "data": { "repository": { "refs": { "nodes": [{ "name": "v1", "target": { "oid": "tag", "target": { "oid": "c2" } } }] } } } }));
        }
        if query.contains("byteSize") {
            let blob = renames.iter().find(|x| v["at"].as_str().unwrap().ends_with(&format!(":{}", x.1[0]))).unwrap().1[2];
            return ok(json!({ "data": { "repository": { "object": { "oid": blob, "byteSize": 9 } } } }));
        }
        let list = paths.iter().find(|p| v["path"] == p.0).map_or(&[][..], |p| &p.1);
        let nodes: Vec<Value> = list
            .iter()
            .map(|c| {
                json!({ "oid": c.oid, "messageHeadline": c.oid, "messageBody": "", "authoredDate": "2026-01-01T00:00:00Z", "author": { "name": "Ann" },
                    "parents": { "totalCount": if c.merge { 2 } else { 1 }, "nodes": [{ "oid": format!("{}^", c.oid) }] }, "file": { "oid": c.blob, "size": 9, "type": "blob" } })
            })
            .collect();
        ok(json!({ "data": { "repository": { "object": { "history": { "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes } } } } }))
    })
}

#[test]
fn follows_a_model_through_a_rename_but_not_into_another_model() {
    let dir = tempfile::tempdir().unwrap();
    let paths = vec![
        ("cup-v2.stl", vec![c("c4", "b4"), Was { merge: true, ..c("m", "b4") }, c("c3", "b3")]),
        ("cup.stl", vec![c("c2", "b2"), c("c1", "b1")]),
        ("jug.stl", vec![c("c5", "b5")]),
        ("same.stl", vec![c("c6", "b1")]),
    ];
    let l = library(repository(paths, vec![("c3", ["cup.stl", "cup-v2.stl", "b2"]), ("c5", ["cup.stl", "jug.stl", "b2"])]), dir.path());
    let subjects = |l: &Library, p: &str| l.history(&format!("github://ann/cups/main/{p}")).revisions.into_iter().map(|r| r.subject).collect::<Vec<_>>();
    let h = l.history("github://ann/cups/main/cup-v2.stl");
    assert_eq!(h.revisions.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(), ["c4", "c3", "c2", "c1"]);
    assert_eq!((h.revisions[1].status, h.revisions[1].from.as_deref()), (Status::Renamed, Some("cup.stl")));
    assert_eq!((h.revisions[2].path.as_str(), h.revisions[2].refs.clone()), ("cup.stl", vec!["v1".to_string()]));
    let repo = h.repo.unwrap();
    assert_eq!((repo.branch.as_str(), repo.web.as_deref(), h.dirty, h.truncated), ("main", Some("https://github.com/ann/cups"), false, false));
    assert_eq!(subjects(&l, "jug.stl"), ["c5"]);
    let l = library(repository(vec![("same.stl", vec![c("c6", "b1")]), ("cup.stl", vec![c("c1", "b1")])], vec![("c6", ["cup.stl", "same.stl", "b1"])]), dir.path());
    assert_eq!(subjects(&l, "same.stl"), ["c6", "c1"]);
}

#[test]
fn downloads_a_version_once() {
    let (g, asked, _) = signed(None, |_| answer(200, "solid"));
    for _ in 0..2 {
        assert_eq!(**g.blob("ann/cups", &"f".repeat(40)).unwrap(), *b"solid");
    }
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn explains_what_went_wrong() {
    let say = |s: &str| Problem::from(s.to_string());
    assert!(say("401 {\"message\":\"Bad credentials\"}").message.contains("Sign in again"));
    assert!(say("403 {\"message\":\"API rate limit exceeded\"}").message.contains("few minutes"));
    assert!(say("No connection: host not found").message.contains("connection"));
}

#[test]
fn keeps_a_token_only_when_github_accepts_it() {
    let token = format!("ghp_{}", "x".repeat(30));
    let (g, _, store) = signed(None, |_| answer(401, "{\"message\":\"Bad credentials\"}"));
    assert_eq!(g.sign_in(&token).unwrap_err().status, 401);
    assert_eq!(store.get(), None);
    assert!(g.sign_in("two words that are long enough").unwrap_err().message.contains("look like"));
    let (g, _, store) = signed(None, |_| ok(json!({})));
    g.sign_in(&format!(" {token}\n")).unwrap();
    assert_eq!(store.get(), Some(token));
    assert_eq!(g.signed_in(), Some(Reach::All));
}

#[test]
fn fetches_lfs_files_without_giving_the_token_to_the_server_that_holds_them() {
    let oid: String = Sha256::digest("real content").iter().map(|b| format!("{b:02x}")).collect();
    for (good, id) in [(true, oid), (false, "b".repeat(64))] {
        let pointer = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize 12\n");
        let (g, asked, _) = signed(Some("secret"), move |r| match &r.url {
            u if u.starts_with("https://api.github.com/") => answer(200, pointer.clone()),
            u if u.starts_with("https://github.com/") => {
                ok(json!({ "objects": [{ "actions": { "download": { "href": "https://cdn.example.com/x", "header": { "X-Key": "1" } } } }] }))
            }
            _ => answer(200, "real content"),
        });
        match g.blob("ann/cups", &"e".repeat(40)) {
            Ok(d) => assert!(good && **d == *b"real content"),
            Err(e) => assert!(!good && e.message.contains("damaged")),
        }
        let asked = asked.lock().unwrap();
        assert!(header(&asked[1], "Authorization").is_some());
        assert_eq!(asked[2].headers, [("X-Key".to_string(), "1".to_string())]);
    }
}

#[test]
fn sends_no_token_to_the_server_that_holds_a_release_file_or_a_build() {
    let (g, asked, _) = signed(Some("secret"), |r| if r.once { Ok(Answer { location: Some("https://cdn.example.com/x".into()), ..answer(302, "")? }) } else { answer(200, "zip") });
    let mut got = String::new();
    g.file("/repos/ann/cups/releases/assets/5").unwrap().read_to_string(&mut got).unwrap();
    assert_eq!(got, "zip");
    let asked = asked.lock().unwrap();
    assert_eq!((header(&asked[0], "Authorization"), header(&asked[0], "Accept")), (Some("Bearer secret"), Some("application/octet-stream")));
    assert!(asked[1].headers.is_empty() && asked[1].url == "https://cdn.example.com/x");
    let gone = github(|_| answer(410, "{\"message\":\"Artifact has expired\"}"));
    assert_eq!(gone.file("/repos/ann/cups/actions/artifacts/8/zip").err().unwrap().status, 410);
}

#[test]
fn lists_the_models_of_a_repository_once_for_all_its_models() {
    let first = Mutex::new(true);
    let (g, asked, _) = signed(Some("secret"), move |_| {
        if std::mem::take(&mut *first.lock().unwrap()) {
            return answer(500, "{}");
        }
        ok(
            json!({ "truncated": false, "tree": [{ "type": "blob", "path": "hw/b.stl" }, { "type": "tree", "path": "hw" }, { "type": "blob", "path": "readme.md" }, { "type": "blob", "path": "a.stl" }] }),
        )
    });
    let at = |p: &str| address_of(&Place { repo: "ann/trees".into(), at: "feature/x".into(), path: p.into() });
    assert!(g.models(&at("a.stl")).is_err());
    let list = g.models(&at("a.stl")).unwrap();
    assert_eq!(list, RepoModels { root: "github://ann/trees/feature%2Fx".into(), paths: vec!["a.stl".into(), "hw/b.stl".into()], cut: false });
    assert_eq!(g.models(&at("hw/b.stl")).unwrap(), list);
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn tells_a_branch_with_a_slash_from_the_folders_after_it() {
    let g = github(|_| ok(json!([{ "name": "feature" }, { "name": "feature/lid" }, { "name": "main" }])));
    let at = |url: &str| {
        let l = g.settle(read_link(url).unwrap()).unwrap();
        (l.at.unwrap(), l.path)
    };
    assert_eq!(at("https://github.com/ann/cups/blob/feature/lid/parts/a.stl"), ("feature/lid".into(), Some("parts/a.stl".into())));
    assert_eq!(at("https://github.com/ann/cups/tree/feature/lid"), ("feature/lid".into(), None));
    assert_eq!(at("https://github.com/ann/cups/blob/v1.2/a.stl"), ("v1.2".into(), Some("a.stl".into())));
}

#[test]
fn lists_releases_with_zips_or_models_and_builds_with_the_run_they_came_from() {
    let g = github(|r| {
        ok(if r.url.contains("/releases") {
            json!([{ "id": 1, "tag_name": "v2", "name": "Second", "published_at": "2026-02-01T00:00:00Z", "assets": [{ "id": 5, "name": "parts.zip", "size": 9 }, { "id": 6, "name": "notes.pdf", "size": 1 }] },
                { "id": 2, "tag_name": "v1", "name": "v1", "assets": [] }])
        } else if r.url.contains("/artifacts") {
            json!({ "artifacts": [
                { "id": 7, "name": "models", "size_in_bytes": 3, "expired": true, "created_at": "2026-01-01T00:00:00Z", "workflow_run": { "id": 70, "head_branch": "main", "head_sha": "a".repeat(40) } },
                { "id": 8, "name": "models", "size_in_bytes": 3, "expired": false, "created_at": "2026-03-01T00:00:00Z", "workflow_run": { "id": 80, "head_branch": "dev", "head_sha": "b".repeat(40) } }] })
        } else {
            json!({ "workflow_runs": [{ "id": 80, "name": "Export", "run_number": 12, "conclusion": "failure", "run_started_at": "2026-03-01T00:00:00Z" }] })
        })
    });
    let r = g.releases("ann/cups").unwrap();
    assert_eq!((r.len(), r[0].title.as_str(), r[0].about.as_str(), r[0].files.len()), (1, "v2", "Second", 1));
    assert_eq!(r[0].files[0].source, "github:/repos/ann/cups/releases/assets/5");
    let b = g.builds("ann/cups").unwrap();
    assert_eq!((b[0].title.as_str(), b[0].label.as_str(), b[0].about.as_str(), b[0].state), ("Export #12", "#12", "dev, bbbbbbb", BundleState::Failed));
    assert_eq!((b[0].files[0].source.as_str(), b[0].files[0].name.as_str()), ("github:/repos/ann/cups/actions/artifacts/8/zip", "models.zip"));
    assert!(b[1].title == "Build of aaaaaaa" && b[1].files[0].gone);
}

#[test]
fn shows_a_public_model_without_a_sign_in_but_no_history() {
    let dir = tempfile::tempdir().unwrap();
    let (g, ..) = signed(None, |r| if r.url.contains("/contents/") { ok(json!({ "sha": "7".repeat(40), "size": 5 })) } else { answer(200, "solid") });
    let l = library(g, dir.path());
    assert_eq!(l.read("github://ann/cups/main/a.stl").unwrap().id, "7".repeat(40));
    assert_eq!(l.history("github://ann/cups/main/a.stl").repo, Err(NoRepo::SignedOut));
}

#[test]
fn lists_only_the_repositories_a_token_was_made_for() {
    let repo = |name: &str, hidden: bool| json!({ "full_name": name, "private": hidden, "default_branch": "main", "pushed_at": "", "description": null });
    let g = github(move |r| match r.url.trim_start_matches("https://api.github.com") {
        u if u.starts_with("/user/repos") => ok(json!([repo("ann/chosen", true), repo("ann/hidden", true), repo("ann/open", false), repo("ann/open-chosen", false)])),
        "/repos/ann/chosen/branches?per_page=1" | "/repos/ann/open-chosen/collaborators?per_page=1" => ok(json!([])),
        u if u.contains("/collaborators") => answer(403, "{\"message\":\"Resource not accessible by personal access token\"}"),
        _ => answer(404, "{\"message\":\"Not Found\"}"),
    });
    let names: Vec<String> = g.repositories(Reach::Chosen).unwrap().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["ann/chosen", "ann/open-chosen"]);
    assert_eq!(g.repositories(Reach::All).unwrap().len(), 4);
    let limited = github(move |r| if r.url.contains("/user/repos") { ok(json!([repo("ann/a", true)])) } else { answer(403, "{\"message\":\"API rate limit exceeded\"}") });
    assert!(limited.repositories(Reach::Chosen).unwrap_err().message.contains("limits how often"));
}

// ---- Zips ----

/// A zip without packing.
fn zip(list: &[(&str, &str)]) -> Vec<u8> {
    let u16s = |n: &[u16]| n.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let u32s = |n: &[u32]| n.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let (mut local, mut central) = (vec![], vec![]);
    for (i, (name, body)) in list.iter().enumerate() {
        let (at, size, crc) = (local.len() as u32, body.len() as u32, i as u32 + 1);
        local.extend(
            [u32s(&[0x04034b50]), u16s(&[20, 0, 0, 0, 0]), u32s(&[crc, size, size]), u16s(&[name.len() as u16, 0]), name.as_bytes().to_vec(), body.as_bytes().to_vec()].concat(),
        );
        central.extend(
            [u32s(&[0x02014b50]), u16s(&[20, 20, 0, 0, 0, 0]), u32s(&[crc, size, size]), u16s(&[name.len() as u16, 0, 0, 0, 0]), u32s(&[0, at]), name.as_bytes().to_vec()].concat(),
        );
    }
    let (n, size, at) = (list.len() as u16, central.len() as u32, local.len() as u32);
    [local, central, u32s(&[0x06054b50]), u16s(&[0, 0, n, n]), u32s(&[size, at]), u16s(&[0])].concat()
}

#[test]
fn opens_models_in_a_zip_like_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v2#1.zip");
    std::fs::write(&path, zip(&[("top.stl", "one"), ("case/shell.obj", "two"), ("case/shell.mtl", "three"), ("readme.md", "-"), ("__MACOSX/case/._shell.obj", "-")])).unwrap();
    let l = library(github(|_| panic!("nothing is on the web")), dir.path());
    let a = on_disk(&path.to_string_lossy());
    assert_eq!(l.archives.open(&a, &l.github).unwrap(), ["case/shell.obj", "top.stl"]);
    let (root, address) = (archive::root_of(&a.source), format!("{}/case/shell.obj", archive::root_of(&a.source)));
    assert_eq!(zip_place(&address), (a.source.clone(), "case/shell.obj".into()));
    let read = l.read(&address).unwrap();
    assert_eq!(**read.data, *b"two");
    assert_eq!(l.sibling(&address, "SHELL.mtl").unwrap(), b"three");
    assert!(l.sibling(&address, "../../x").is_err());
    assert_eq!(**l.blob(&root, &read.id, false).unwrap(), *b"two");
    assert_eq!(l.folder(&address).unwrap(), std::slice::from_ref(&address));
    assert_eq!(l.history(&address).repo, Err(NoRepo::Zip));
    assert_eq!((label_of(&address).as_str(), facet_library::repo_of(&address)), ("v2#1.zip", None));
}

#[test]
fn downloads_what_is_on_github_once_and_takes_a_model_on_its_own_as_a_zip_of_one() {
    let dir = tempfile::tempdir().unwrap();
    let (g, asked, _) = signed(None, |_| answer(200, "solid"));
    let l = library(g, dir.path());
    let a = Archive { source: release_file("ann/cups", 5), file: "cup.stl".into(), label: "v1".into() };
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| assert_eq!(l.archives.open(&a, &l.github).unwrap(), ["cup.stl"]));
        }
    });
    assert_eq!(asked.lock().unwrap().len(), 1);
    let address = format!("{}/cup.stl", archive::root_of(&a.source));
    assert_eq!(**l.read(&address).unwrap().data, *b"solid");
    assert_eq!((label_of(&address).as_str(), facet_library::repo_of(&address).as_deref()), ("v1", Some("ann/cups")));
}

#[test]
fn can_try_a_failed_download_again() {
    let dir = tempfile::tempdir().unwrap();
    let first = Mutex::new(true);
    let l = library(github(move |_| if std::mem::take(&mut *first.lock().unwrap()) { Err("offline".into()) } else { answer(200, zip(&[("a.stl", "x")])) }), dir.path());
    let a = Archive { source: build_file("ann/cups", 9), file: "models.zip".into(), label: "#3".into() };
    assert_eq!(l.archives.open(&a, &l.github).unwrap_err(), "offline");
    assert_eq!(l.archives.open(&a, &l.github).unwrap(), ["a.stl"]);
}

// ---- Downloads ----

fn asset(id: u32) -> String {
    format!("/repos/ann/cups/releases/assets/{id}")
}
fn body(s: &'static str) -> Res<Box<dyn Read + Send>> {
    Ok(Box::new(Cursor::new(s)))
}

#[test]
fn takes_only_release_files_and_builds() {
    let d = Downloads::new("x".into(), 100, Box::new(|_, _| {}));
    for p in ["/user".to_string(), format!("{}/../../x", asset(1)), "https://example.com/".into()] {
        assert_eq!(d.place(&p).unwrap_err(), "Bad address");
    }
}

struct Endless;
impl Read for Endless {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        std::thread::sleep(std::time::Duration::from_millis(5));
        Ok(b.len().min(9))
    }
}

#[test]
fn leaves_nothing_behind_when_a_download_stops_or_fails() {
    let dir = tempfile::tempdir().unwrap();
    let d = Downloads::new(dir.path().into(), 100, Box::new(|_, _| {}));
    std::thread::scope(|s| {
        let run = s.spawn(|| d.get(&asset(1), || Ok(Box::new(Endless))));
        std::thread::sleep(std::time::Duration::from_millis(60));
        d.stop(&asset(1));
        assert_eq!(run.join().unwrap().unwrap_err(), "Stopped");
    });
    assert_eq!(d.get(&asset(2), || Err("410 gone".into())).unwrap_err(), "410 gone");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn drops_the_download_that_was_used_longest_ago_when_there_is_no_room() {
    let dir = tempfile::tempdir().unwrap();
    let d = Downloads::new(dir.path().into(), 16, Box::new(|_, _| {}));
    for id in [1, 2] {
        let file = d.get(&asset(id), || body("12345678")).unwrap();
        let used = std::time::UNIX_EPOCH + std::time::Duration::from_secs(id as u64);
        std::fs::File::options().append(true).open(file).unwrap().set_modified(used).unwrap();
    }
    d.get(&asset(3), || body("12345678")).unwrap();
    let mut left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["release-2", "release-3"]);
}

// ---- The repositories that were added ----

#[test]
fn puts_the_open_repository_first_with_its_last_model() {
    let kept = |name: &str, at: &str, path: Option<&str>| Kept { name: name.into(), at: at.into(), path: path.map(String::from) };
    let list = [kept("ann/cups", "main", Some("cup.stl")), kept("ann/jugs", "main", None)];
    assert_eq!(with_first(&list, kept("Ann/Jugs", "dev", Some("jug.stl"))), [kept("Ann/Jugs", "dev", Some("jug.stl")), list[0].clone()]);
    assert_eq!(with_first(&list, kept("ann/cups", "main", None))[0], list[0]);
    assert_eq!(with_first(&list, kept("ann/cups", "dev", None))[0], kept("ann/cups", "dev", None));
}

#[test]
fn keeps_pictures_under_plain_names_only() {
    let dir = tempfile::tempdir().unwrap();
    let c = cache::Cache::new(dir.path().into());
    c.put("t7-abcdef", b"x").unwrap();
    assert!(c.get("t7-abcdef") == Some(b"x".to_vec()) && c.has("t7-abcdef") && !c.has("t7-abcdeg"));
    assert!(c.put("../../evil-file", b"x").is_err());
}

#[test]
fn a_model_reads_no_files_outside_its_folder_and_repository() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("models/tex")).unwrap();
    for p in ["secret.png", "models/tex/wood.png", "models/a.gltf"] {
        std::fs::write(dir.path().join(p), p).unwrap();
    }
    let l = library(github(|_| panic!("nothing is on the web")), dir.path());
    let model = dir.path().join("models/a.gltf").to_string_lossy().into_owned();
    assert_eq!(l.sibling(&model, "tex\\wood.png").unwrap(), b"models/tex/wood.png");
    assert!(l.sibling(&model, "../secret.png").is_err());
}
