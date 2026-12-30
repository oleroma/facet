//! History, lists and content from real repositories.

use facet_library::git::GitProgram;
use facet_library::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Repository {
    dir: TempDir,
}

impl Repository {
    fn new() -> Self {
        let r = Repository { dir: tempfile::Builder::new().prefix("facet test ").tempdir().unwrap() };
        r.run(&["init", "-q", "-b", "main"]);
        r
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(p)
    }
    fn name(&self, p: &str) -> String {
        self.at(p).to_string_lossy().into_owned()
    }
    fn try_run(&self, args: &[&str]) -> Option<String> {
        let out = Command::new("git").args(["-c", "user.name=Ann", "-c", "user.email=a@example.com"]).args(args).current_dir(self.dir.path()).output().unwrap();
        out.status.success().then(|| String::from_utf8(out.stdout).unwrap().trim().into())
    }
    fn run(&self, args: &[&str]) -> String {
        self.try_run(args).unwrap_or_else(|| panic!("git {args:?} failed"))
    }
    fn put(&self, p: &str, s: &str) {
        let p = self.at(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }
    fn commit(&self, m: &str) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-qm", m]);
    }
    fn history(&self, p: &str) -> History {
        GitProgram::default().history(&self.name(p))
    }
    fn subjects(&self, p: &str) -> Vec<String> {
        self.history(p).revisions.into_iter().map(|r| r.subject).collect()
    }
}
fn text(d: Res<Vec<u8>>) -> String {
    String::from_utf8(d.unwrap()).unwrap()
}
fn pointer(c: &str, size: u32) -> String {
    format!("version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {size}\n", c.repeat(64))
}
/// Lines of which the first `own` are different for each `n`.
fn body(n: usize, own: usize) -> String {
    (0..200).map(|i| format!("v {i} {} 0\n", if i < own { n } else { 0 })).collect()
}

#[test]
fn follows_a_file_through_a_rename_in_a_folder_with_spaces_and_accents() {
    let r = Repository::new();
    let (git, body) = (GitProgram::default(), |n: u32| "v 0 0 0\n".repeat(50) + &format!("v {n} 0 0\n"));
    r.put("parts é/a.obj", &body(1));
    r.put("parts é/a.mtl", "old");
    r.commit("one");
    r.put("parts é/a.obj", &body(2));
    r.put("parts é/a.mtl", "new");
    r.commit("two\n\nwith\n\na longer body");
    r.put("other.txt", "x");
    r.commit("unrelated");
    fs::rename(r.at("parts é/a.obj"), r.at("parts é/b.obj")).unwrap();
    r.commit("rename");
    let h = r.history("parts é/b.obj");
    let repo = h.repo.clone().unwrap();
    assert_eq!((repo.branch.as_str(), repo.tracked, repo.rel.as_str(), h.dirty), ("main", true, "parts é/b.obj", false));
    assert_eq!(h.revisions.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(), ["rename", "two", "one"]);
    let first = &h.revisions[0];
    assert_eq!((first.from.as_deref(), first.path.as_str(), first.author.as_str(), first.status), (Some("parts é/a.obj"), "parts é/b.obj", "Ann", Status::Renamed));
    assert_eq!(first.refs, ["main"]);
    assert!(h.revisions[1].body.contains("a longer body"));
    let one = &h.revisions[2];
    assert!(text(git.blob(&repo.root, &one.blob, false)).contains("v 1 0 0"));
    assert!(one.size > 400);
    assert_eq!(text(git.sibling(&repo.root, &one.hash, &one.path, "a.mtl")), "old");
    assert!(git.sibling(&repo.root, &one.hash, &one.path, "../../x").unwrap_err().contains("Outside"));
    r.put("parts é/b.obj", "changed");
    assert!(r.history("parts é/b.obj").dirty);
}

#[test]
fn lists_every_model_without_ignored_and_deleted_ones() {
    let r = Repository::new();
    let git = GitProgram::default();
    let list = |p: &str| git.models(&r.name(p)).unwrap().unwrap().paths;
    let sorted = |l: &[&str]| {
        let mut l: Vec<String> = l.iter().map(|s| s.to_string()).collect();
        l.sort();
        l
    };
    ["top.stl", "a é/deep/B.STL", "a é/notes.txt", "gone.obj", "docs/x.md"].iter().for_each(|p| r.put(p, ""));
    r.put(".gitignore", "/out/\n*.off\n");
    r.commit("models");
    fs::remove_file(r.at("gone.obj")).unwrap();
    ["new/fresh.glb", "out/built.stl", "out/kept.stl", "own.off", "other.off"].iter().for_each(|p| r.put(p, ""));
    r.run(&["add", "-f", "out/kept.stl"]);
    let all = ["a é/deep/B.STL", "new/fresh.glb", "out/kept.stl", "top.stl"];
    assert_eq!(list("a é/deep/B.STL"), sorted(&all));
    // The open file is there even when git ignores it.
    assert_eq!(list("own.off"), sorted(&[&all[..], &["own.off"]].concat()));
    // From an ignored folder, all its models are there, and they stay when another model is opened.
    ["out/v1/deep.OBJ", "out/readme.md", "cache/no.stl", "parts/a.off", "parts/b.off"].iter().for_each(|p| r.put(p, ""));
    r.put(".gitignore", "/out/\n/cache/\n*.off\n");
    let opened = [&all[..], &["out/built.stl", "out/v1/deep.OBJ"]].concat();
    assert_eq!(list("out/v1/deep.OBJ"), sorted(&opened));
    assert_eq!(list("top.stl"), sorted(&opened));
    // When git ignores the file and not its folder, that folder's models are there.
    assert_eq!(list("parts/a.off"), sorted(&[&opened[..], &["parts/a.off", "parts/b.off"]].concat()));
    fs::remove_dir_all(r.at("out/v1")).unwrap();
    fs::remove_dir_all(r.at("parts")).unwrap();
    assert_eq!(list("top.stl"), sorted(&[&all[..], &["out/built.stl"]].concat()));
    // A sparse checkout leaves files out that are still in the index.
    r.run(&["update-index", "--skip-worktree", "top.stl"]);
    fs::remove_file(r.at("top.stl")).unwrap();
    assert!(!list("new/fresh.glb").contains(&"top.stl".into()));
    let outside = TempDir::new().unwrap();
    assert_eq!(git.models(&outside.path().join("x.stl").to_string_lossy()), Ok(None));
}

#[test]
fn copes_with_files_outside_git_and_files_never_committed() {
    let outside = TempDir::new().unwrap();
    assert_eq!(GitProgram::default().history(&outside.path().join("x.stl").to_string_lossy()).repo, Err(NoRepo::NotInOne));
    let r = Repository::new();
    r.put("new.stl", "");
    let h = r.history("new.stl");
    assert!(!h.repo.unwrap().tracked && h.revisions.is_empty() && !h.dirty);
}

#[test]
fn never_mixes_in_the_history_of_a_similar_model() {
    let r = Repository::new();
    r.put("cup.obj", &body(1, 0));
    r.commit("cup");
    r.put("cup.obj", &body(2, 5));
    r.commit("cup edit");
    // A copy that stays beside the original, then an edit to it.
    r.put("mug.obj", &body(2, 10));
    r.commit("mug");
    r.put("mug.obj", &body(3, 12));
    r.commit("mug edit");
    assert_eq!(r.subjects("mug.obj"), ["mug edit", "mug"]);
    assert_eq!(r.subjects("cup.obj"), ["cup edit", "cup"]);
    // One model removed and a loosely similar one added in the same commit.
    fs::remove_file(r.at("cup.obj")).unwrap();
    r.put("jug.obj", &body(9, 110));
    r.commit("jug for cup");
    assert_eq!(r.subjects("jug.obj"), ["jug for cup"]);
    // Moved to another folder with an edit: still the same model.
    fs::remove_file(r.at("mug.obj")).unwrap();
    r.put("moved/mug.obj", &body(4, 90));
    r.commit("move mug");
    assert_eq!(r.subjects("moved/mug.obj"), ["move mug", "mug edit", "mug"]);
}

#[test]
fn does_not_take_one_lfs_model_for_another() {
    let r = Repository::new();
    r.put("p1.3mf", &pointer("a", 1234567));
    r.commit("p1");
    fs::remove_file(r.at("p1.3mf")).unwrap();
    r.put("p2.3mf", &pointer("b", 1234567));
    r.commit("p2");
    assert_eq!(r.subjects("p2.3mf"), ["p2"]);
}

#[test]
fn keeps_apart_names_with_brackets_and_lists_a_merge_that_changed_the_model() {
    let r = Repository::new();
    r.put("part[1].stl", "a");
    r.put("part1.stl", "a");
    r.commit("one");
    r.put("part1.stl", "b");
    assert!(!r.history("part[1].stl").dirty);
    r.run(&["checkout", "-q", "--", "part1.stl"]);
    r.run(&["checkout", "-qb", "side"]);
    r.put("part1.stl", "side");
    r.commit("side");
    r.run(&["checkout", "-q", "main"]);
    r.put("part1.stl", "main");
    r.commit("main edit");
    assert!(r.try_run(&["merge", "side"]).is_none(), "the conflict is wanted");
    r.put("part1.stl", "both");
    r.commit("merged");
    let h = r.history("part1.stl");
    assert_eq!(h.revisions[0].subject, "merged");
    assert_eq!(text(GitProgram::default().blob(&h.repo.unwrap().root, &h.revisions[0].blob, false)), "both");
}

#[test]
fn reads_many_versions_at_once_and_names_those_that_are_missing() {
    let r = Repository::new();
    let texts = ["".into(), "x".into(), "\n\n".into(), "line\n".repeat(60_000), "a missing b\n".into(), "z".repeat(300_000)];
    let shas: Vec<String> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            r.put(&format!("f{i}"), t);
            r.run(&["hash-object", "-w", &format!("f{i}")])
        })
        .collect();
    let (git, root) = (GitProgram::default(), r.name(""));
    std::thread::scope(|s| {
        for (sha, t) in shas.iter().zip(&texts).cycle().take(texts.len() * 2) {
            s.spawn(|| assert!(text(git.blob(&root, sha, false)) == *t));
        }
        s.spawn(|| assert_eq!(git.blob(&root, &"ab".repeat(20), false).unwrap_err(), "This version is not on this computer"));
    });
}

#[test]
fn reads_lfs_files_from_the_repository_itself_and_downloads_none_when_asked_not_to() {
    let r = Repository::new();
    let git = GitProgram::default();
    r.put(&format!(".git/lfs/objects/cc/cc/{}", "c".repeat(64)), "stored here");
    r.put("kept.3mf", &pointer("c", 11));
    r.put("away.3mf", &pointer("d", 5_000_000));
    r.commit("lfs files");
    let (kept, away) = (r.history("kept.3mf"), r.history("away.3mf"));
    assert_eq!(text(git.blob(&kept.repo.unwrap().root, &kept.revisions[0].blob, true)), "stored here");
    assert_eq!(away.revisions[0].size, 5_000_000);
    assert!(git.blob(&away.repo.unwrap().root, &away.revisions[0].blob, true).unwrap_err().contains("not on this computer"));
}

#[cfg(unix)]
#[test]
fn runs_no_program_that_the_settings_of_a_repository_name() {
    let r = Repository::new();
    let mark = r.at("ran");
    r.put("trap.stl", "one");
    r.commit("trap");
    let program = format!("sh -c \"echo x > '{}'; cat\"", mark.display());
    for name in ["evil", "lfs"] {
        r.put(".git/info/attributes", &format!("trap.stl filter={name}\n"));
        r.run(&["config", &format!("filter.{name}.clean"), &program]);
        r.run(&["config", &format!("filter.{name}.required"), "true"]);
        r.put("trap.stl", &format!("two {name}"));
        assert!(r.history("trap.stl").dirty);
        assert!(!mark.exists());
    }
}

#[test]
fn tells_which_models_are_new_and_which_have_changed() {
    let r = Repository::new();
    let changes = || GitProgram::default().changes(&r.name("same.stl")).unwrap().unwrap().files;
    r.put("same.stl", "a");
    assert_eq!(changes().into_iter().collect::<Vec<_>>(), [("same.stl".to_string(), Fresh::New)]);
    ["é b/edited.STL", "staged.obj", "gone.stl", "old.stl", "notes.txt"].iter().for_each(|p| r.put(p, &format!("one {p}")));
    r.put(".gitignore", "/out/\n");
    r.commit("models");
    assert!(changes().is_empty());
    ["é b/edited.STL", "staged.obj", "notes.txt"].iter().for_each(|p| r.put(p, "two"));
    r.run(&["add", "staged.obj"]);
    ["deep/er/fresh.stl", "added.stl", "out/built.stl"].iter().for_each(|p| r.put(p, ""));
    r.run(&["add", "added.stl"]);
    r.run(&["mv", "old.stl", "moved.stl"]);
    let c = changes();
    for (p, s) in [("é b/edited.STL", Fresh::Changed), ("staged.obj", Fresh::Changed), ("deep/er/fresh.stl", Fresh::New), ("added.stl", Fresh::New), ("moved.stl", Fresh::New)] {
        assert_eq!(c.get(p), Some(&s), "{p}");
    }
    assert!(["same.stl", "out/built.stl", "notes.txt"].iter().all(|p| !c.contains_key(*p)));
    r.put(".gitattributes", "*.STL filter=evil\n");
    r.run(&["config", "filter.evil.clean", "touch ran; cat"]);
    r.put("é b/edited.STL", "one é b/edited.STX");
    assert_eq!(changes().get("é b/edited.STL"), Some(&Fresh::Changed));
    assert!(!Path::new(&r.at("ran")).exists());
}

#[test]
fn shows_a_whole_repository_at_an_old_commit_without_checking_it_out() {
    let r = Repository::new();
    r.put("a.stl", "one");
    r.put("gone.stl", "gone");
    r.put("same.stl", "same");
    r.commit("first");
    let first = r.run(&["rev-parse", "HEAD"]);
    r.put("a.stl", "two");
    fs::remove_file(r.at("gone.stl")).unwrap();
    r.put("later.stl", "later");
    r.commit("second");
    r.run(&["branch", "side", &first]);
    r.put("a.stl", "three");

    let git = GitProgram::default();
    let root = r.name("");
    let root = root.trim_end_matches('/');
    let places = git.places(root).unwrap();
    assert_eq!(places.branches.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["main", "side"]);
    assert_eq!(places.commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["second", "first"]);
    assert_eq!(places.branches[1].at, first);
    let head = git.models(&r.name("a.stl")).unwrap().unwrap().head.unwrap();
    assert_eq!((head.branch.as_str(), &head.commit), ("main", &places.commits[0].hash));

    assert_eq!(git.models_at(root, &first).unwrap(), ["a.stl", "gone.stl", "same.stl"]);
    let differ: Vec<_> = git.changes_since(root, &first).unwrap().into_iter().collect();
    assert_eq!(differ, [("a.stl".to_string(), Fresh::Changed), ("gone.stl".into(), Fresh::Gone)]);
    let h = git.history_at(root, &first, "a.stl");
    assert_eq!(h.revisions.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(), ["first"]);
    assert!(git.models_at(root, "--output=x").is_err());

    let address = tree::address_in(&commit::root_of(root, &first), "a.stl");
    assert_eq!(commit::place_of(&address), commit::Place { commit: first, root: root.into(), path: "a.stl".into() });
    assert!(!is_local(&address));
    assert_eq!(fs::read_to_string(r.at("a.stl")).unwrap(), "three");
}
