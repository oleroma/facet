//! Git on a computer. Runs the person's own `git`, so that their settings, worktrees, LFS and partial clones
//! behave exactly as on the command line.

use crate::tree::{beside, related};
use crate::*;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Opening a model must never run programs that a repository's settings name.
const SAFE: [&str; 5] = ["-c", "core.fsmonitor=false", "-c", "log.showSignature=false", "--no-pager"];
const MOST_REVISIONS: usize = 300;
/// How many commits there are to choose from.
const MOST_COMMITS: &str = "-n2000";
/// Bigger files are no LFS pointers.
const POINTER_MAX: u64 = 1024;
const LFS: &[u8] = b"version https://git-lfs.github.com/spec/";
const BAD_COMMIT: &str = "Bad commit";
const NOT_HERE: &str = "This version is not on this computer";
/// A file that changed its name as well as its content must be this much alike, in percent.
const ALIKE: u32 = 60;

/// Windows looks in the working folder before PATH, so a repository could bring its own "git.exe".
/// This finds the real one, and only that is ever run.
fn git_path() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let name = if cfg!(windows) { "git.exe" } else { "git" };
            let path = std::env::var_os("PATH").unwrap_or_default();
            let usual = [("ProgramFiles", "Git/cmd"), ("ProgramW6432", "Git/cmd"), ("LOCALAPPDATA", "Programs/Git/cmd")];
            let usual = usual.iter().filter_map(|(v, at)| Some(PathBuf::from(std::env::var_os(v)?).join(at)));
            std::env::split_paths(&path).chain(usual).filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| p.is_file())
        })
        .as_ref()
}

enum Failed {
    NoGit,
    Said(String),
}
impl From<Failed> for String {
    fn from(f: Failed) -> String {
        match f {
            Failed::NoGit => "Git was not found".into(),
            Failed::Said(s) => s,
        }
    }
}
impl From<std::io::Error> for Failed {
    fn from(e: std::io::Error) -> Self {
        Failed::Said(e.to_string())
    }
}

fn command(cwd: &Path) -> Result<Command, Failed> {
    let mut c = Command::new(git_path().ok_or(Failed::NoGit)?);
    c.current_dir(cwd).args(SAFE).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(c)
}

fn finish(mut c: Command, input: Option<&[u8]>) -> Result<Vec<u8>, Failed> {
    let mut p = c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdin = p.stdin.take();
    let out = std::thread::scope(|s| {
        // Written beside reading, or both sides could wait for each other.
        s.spawn(move || stdin.zip(input).map(|(mut to, d)| to.write_all(d)));
        p.wait_with_output()
    })?;
    if out.status.success() { Ok(out.stdout) } else { Err(Failed::Said(String::from_utf8_lossy(&out.stderr).trim().into())) }
}

fn run<S: AsRef<OsStr>>(cwd: &Path, args: &[S], input: Option<&[u8]>) -> Result<Vec<u8>, Failed> {
    let mut c = command(cwd)?;
    c.args(args);
    finish(c, input)
}
fn text<S: AsRef<OsStr>>(cwd: &Path, args: &[S], input: Option<&str>) -> Result<String, Failed> {
    run(cwd, args, input.map(str::as_bytes)).map(|b| String::from_utf8_lossy(&b).into_owned())
}
fn fields(s: &str) -> impl Iterator<Item = &str> {
    s.split('\0').filter(|s| !s.is_empty())
}

/// The repository around a folder.
#[derive(Clone)]
struct Around {
    root: PathBuf,
    /// The folder's own path in it, ending in a slash.
    prefix: String,
    branch: String,
    /// The commit that is checked out, or nothing before the first one.
    commit: String,
}

fn look_around(dir: &Path) -> Result<Around, NoRepo> {
    let out = text(dir, &["rev-parse", "--show-toplevel", "--show-prefix", "--absolute-git-dir"], None).map_err(|e| match e {
        Failed::NoGit => NoRepo::NoGit,
        Failed::Said(s) if s.contains("dubious ownership") => NoRepo::Unsafe(s),
        Failed::Said(_) => NoRepo::NotInOne,
    })?;
    let mut lines = out.lines();
    let (root, prefix, git_dir) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""), lines.next().unwrap_or(""));
    let head = std::fs::read_to_string(Path::new(git_dir).join("HEAD")).map_err(|_| NoRepo::NotInOne)?;
    let branch = head.trim().strip_prefix("ref: refs/heads/").unwrap_or("detached").into();
    let commit = text(dir, &["rev-parse", "--verify", "-q", "HEAD"], None).unwrap_or_default().trim().into();
    // Git writes forward slashes on Windows too.
    let root = if cfg!(windows) { root.replace('/', "\\") } else { root.into() };
    Ok(Around { root: root.into(), prefix: prefix.into(), branch, commit })
}

const RAW: [&str; 5] = ["--raw", "--no-abbrev", "-z", "--no-ext-diff", "--no-textconv"];

/// Commits reachable from `rev` that changed this exact path, newest first.
fn commits(cwd: &Path, rev: &str, rel: &str, limit: usize) -> Result<Vec<Revision>, Failed> {
    let most = format!("-n{limit}");
    let mut args = vec!["--literal-pathspecs", "log", &most];
    args.extend(RAW);
    args.extend(["--no-renames", "--diff-merges=first-parent", "--format=%x1e%H%x1f%an%x1f%aI%x1f%D%x1f%s%x1f%b%x1f", rev, "--", rel]);
    Ok(text(cwd, &args, None)?.split('\x1e').skip(1).filter_map(revision).collect())
}

/// The names in what git writes for "%D".
fn ref_names(refs: &str) -> Vec<String> {
    refs.split(", ").map(|s| s.trim_start_matches("HEAD -> ")).filter(|s| !s.is_empty() && *s != "HEAD").map(str::to_string).collect()
}

fn revision(record: &str) -> Option<Revision> {
    let [hash, author, date, refs, subject, body, raw] = record.split('\x1f').collect::<Vec<_>>()[..] else { return None };
    // Separated by zeros: ":<mode> <mode> <old> <new> <status>", path
    let mut f = raw.split('\0').map(|s| s.trim_start_matches('\n')).skip_while(|s| !s.starts_with(':'));
    let [_, _, _, blob, status] = f.next()?.split(' ').collect::<Vec<_>>()[..] else { return None };
    Some(Revision {
        hash: hash.into(),
        author: author.into(),
        date: date.into(),
        subject: subject.into(),
        body: body.trim().into(),
        refs: ref_names(refs),
        blob: blob.into(),
        status: match status.as_bytes().first()? {
            b'A' => Status::Added,
            b'D' => Status::Removed,
            _ => Status::Changed,
        },
        path: f.next()?.into(),
        from: None,
        size: 0,
    })
}

/// The path a file had before the commit that added it, or nothing if it was new there.
///
/// `git log --follow` is no use for this: it also accepts copies, so any new model that resembles another one in the
/// repository inherits that model's history. Here the old file must be gone after the commit, and a file that changed
/// its name as well as its content must be mostly the same.
fn renamed_from(cwd: &Path, r: &Revision) -> Result<Option<String>, Failed> {
    let name = tree::name_of;
    // Reading every moved file to compare them takes seconds, so try the ones with the same name first.
    let gone = text(cwd, &["diff-tree", "-r", "--no-commit-id", "--name-only", "-z", "--no-renames", "--diff-filter=D", &r.hash], None)?;
    let same: Vec<&str> = fields(&gone).filter(|p| name(p) == name(&r.path)).collect();
    if gone.is_empty() {
        return Ok(None);
    }
    if !same.is_empty() {
        let mut args = vec!["--literal-pathspecs", "diff-tree", "-r", "--no-commit-id"];
        args.extend(RAW);
        args.extend(["-M30%", "--diff-filter=R", &r.hash, "--", &r.path]);
        args.extend(&same);
        let found = text(cwd, &args, None)?;
        if let ([one], true) = (&same[..], fields(&found).any(|p| p == r.path)) {
            return Ok(Some((*one).into()));
        }
    }
    let mut args = vec!["diff-tree", "-r", "--no-commit-id"];
    args.extend(RAW);
    args.extend(["-M30%", "--diff-filter=R", &r.hash]);
    let all = text(cwd, &args, None)?;
    let f: Vec<&str> = fields(&all).collect();
    let Some([what, from, _]) = f.chunks_exact(3).find(|c| c[2] == r.path).and_then(|c| <&[&str; 3]>::try_from(c).ok()) else { return Ok(None) };
    let alike: u32 = what.rsplit(' ').next().and_then(|s| s.get(1..)?.parse().ok()).unwrap_or(0);
    let is_same = if alike == 100 {
        true
    } else if ending(from) != ending(&r.path) {
        false
    } else {
        // All LFS pointers look alike, whatever they point to.
        name(from) == name(&r.path) || related(from, &r.path) || (alike >= ALIKE && !is_pointer(cwd, &r.blob)?)
    };
    Ok(is_same.then(|| (*from).into()))
}

fn is_pointer(cwd: &Path, sha: &str) -> Result<bool, Failed> {
    let size: u64 = text(cwd, &["cat-file", "-s", sha], None)?.trim().parse().unwrap_or(0);
    Ok(size <= POINTER_MAX && run(cwd, &["cat-file", "blob", sha], None)?.starts_with(LFS))
}

/// Options that keep git from running the filter programs that the repository may name for these files, or nothing when that is not possible.
fn no_filters(cwd: &Path, rels: &[&str]) -> Result<Option<Vec<String>>, Failed> {
    // Separated by zeros: path, "filter", name
    let out = text(cwd, &["check-attr", "-z", "--stdin", "filter"], Some(&(rels.join("\0") + "\0")))?;
    let names: BTreeSet<&str> = out.split('\0').skip(2).step_by(3).collect();
    if names.iter().any(|n| !n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))) {
        return Ok(None);
    }
    let own = |name: &str, clean: &str, process: &str| {
        [format!("filter.{name}.clean={clean}"), format!("filter.{name}.process={process}"), format!("filter.{name}.required=false")]
            .into_iter()
            .flat_map(|s| ["-c".to_string(), s])
    };
    Ok(Some(
        names
            .into_iter()
            .filter(|n| !["", "unspecified", "set", "unset"].contains(n))
            .flat_map(|n| if n == "lfs" { own(n, "git-lfs clean -- %f", "git-lfs filter-process") } else { own(n, "", "") })
            .collect(),
    ))
}

/// What git says of one file.
fn status(cwd: &Path, rel: &str) -> Result<String, Failed> {
    let Some(mut args) = no_filters(cwd, &[rel])? else { return Ok(String::new()) };
    args.extend(["--literal-pathspecs", "status", "--porcelain", "-z", "--ignored", "--", rel].map(String::from));
    text(cwd, &args, None)
}

/// The repository's page on GitHub, if that is where it comes from.
fn web_page(cwd: &Path) -> Option<String> {
    let url = text(cwd, &["remote", "get-url", "origin"], None).ok()?;
    let url = url.trim();
    let rest = match url.strip_prefix("https://") {
        Some(u) => u.split_once('@').map_or(u, |(user, host)| if user.contains('/') { u } else { host }).strip_prefix("github.com/")?,
        None => {
            let u = url.strip_prefix("ssh://").unwrap_or(url).strip_prefix("git@github.com")?;
            u.strip_prefix([':', '/'])?
        }
    };
    let rest = rest.trim_end_matches('/');
    let (owner, name) = rest.strip_suffix(".git").unwrap_or(rest).split_once('/')?;
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    (plain(owner) && plain(name)).then(|| format!("https://github.com/{owner}/{name}"))
}

/// The GitHub token that git itself uses. Never opens a sign-in window.
pub fn github_token() -> Option<String> {
    let home = std::env::home_dir()?;
    let mut c = command(&home).ok()?;
    c.args(["-c", "core.askPass=", "credential", "fill"]).env("GCM_INTERACTIVE", "never").env("GIT_ASKPASS", "").env("SSH_ASKPASS", "");
    let out = finish(c, Some(b"protocol=https\nhost=github.com\n\n")).ok()?;
    String::from_utf8_lossy(&out).lines().find_map(|l| l.strip_prefix("password=").map(|p| p.trim().to_string())).filter(|p| !p.is_empty())
}

/// The id and the size in a Git LFS pointer.
pub fn pointer(d: &[u8]) -> Option<(String, u64)> {
    if d.len() as u64 > POINTER_MAX || !d.starts_with(LFS) {
        return None;
    }
    let t = std::str::from_utf8(d).ok()?;
    let line = |k: &str| t.lines().find_map(|l| l.strip_prefix(k));
    let oid = line("oid sha256:").filter(|o| o.len() == 64 && o.bytes().all(|c| c.is_ascii_hexdigit()))?;
    Some((oid.into(), line("size ")?.trim().parse().ok()?))
}

fn is_hash(s: &str) -> bool {
    (40..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// When a folder was looked at and what is around it.
type Known = (Instant, Result<Around, NoRepo>);

/// How long a reader waits for more work. While it runs, Windows cannot delete the repository's pack files.
const READER_IDLE: Duration = Duration::from_secs(3);
/// How long what is known of a folder's repository holds, so that several questions at once ask git only once.
const KNOWN_FOR: Duration = Duration::from_secs(1);

/// A running git that answers with one object after another, which saves starting a program for each.
struct Reader {
    root: PathBuf,
    local: bool,
    process: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    since: Instant,
}

impl Reader {
    fn start(root: &Path, local: bool) -> Result<Reader, Failed> {
        let mut c = command(root)?;
        c.args(["cat-file", "--batch"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if local {
            c.env("GIT_NO_LAZY_FETCH", "1");
        }
        let mut process = c.spawn()?;
        let (to, from) = (process.stdin.take(), process.stdout.take().expect("it is piped"));
        Ok(Reader { root: root.into(), local, process, to, from: BufReader::new(from), since: Instant::now() })
    }
    /// The answer is "<sha> <type> <size>", a new line, the content and a new line; or "<sha> missing".
    fn read(&mut self, sha: &str) -> std::io::Result<Res<Vec<u8>>> {
        let to = self.to.as_mut().expect("it runs");
        writeln!(to, "{sha}")?;
        to.flush()?;
        let mut head = String::new();
        if self.from.read_line(&mut head)? == 0 {
            return Err(std::io::Error::other("Git stopped while reading a version"));
        }
        let [_, kind, size] = head.trim_end().split(' ').collect::<Vec<_>>()[..] else { return Ok(Err(NOT_HERE.into())) };
        let size: usize = size.parse().map_err(std::io::Error::other)?;
        let mut data = vec![0; size + 1];
        self.from.read_exact(&mut data)?;
        data.pop();
        Ok(if kind == "blob" { Ok(data) } else { Err("Not a file".into()) })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Without more questions it ends by itself.
        self.to = None;
        let _ = self.process.wait();
    }
}

static READERS: Mutex<Vec<Reader>> = Mutex::new(Vec::new());

fn read_object(root: &Path, sha: &str, local: bool) -> Res<Vec<u8>> {
    let idle = {
        let mut l = READERS.lock().unwrap();
        l.iter().position(|r| r.root == root && r.local == local).map(|i| l.swap_remove(i))
    };
    let mut r = match idle {
        Some(r) => r,
        None => Reader::start(root, local)?,
    };
    let answer = r.read(sha).map_err(|e| e.to_string())?;
    r.since = Instant::now();
    READERS.lock().unwrap().push(r);
    std::thread::spawn(|| {
        std::thread::sleep(READER_IDLE);
        let mut l = READERS.lock().unwrap();
        let (old, kept) = std::mem::take(&mut *l).into_iter().partition(|r| r.since.elapsed() >= READER_IDLE);
        *l = kept;
        drop(l);
        drop::<Vec<Reader>>(old);
    });
    answer
}

#[derive(Default)]
pub struct GitProgram {
    known: Mutex<HashMap<PathBuf, Known>>,
    /// The ignored folders that a model was opened from, by repository. They stay in the list when another model is opened.
    opened_ignored: Mutex<HashMap<PathBuf, BTreeSet<String>>>,
    /// The folder that all worktrees of a repository share.
    shared: Mutex<HashMap<PathBuf, PathBuf>>,
}

impl GitProgram {
    /// The repository that holds `file` and the file's path in it.
    fn around(&self, file: &str) -> Result<(Around, String), NoRepo> {
        let file = Path::new(file);
        let dir = file.parent().ok_or(NoRepo::NotInOne)?;
        let mut known = self.known.lock().unwrap();
        known.retain(|_, k| k.0.elapsed() < KNOWN_FOR);
        let (_, a) = known.entry(dir.into()).or_insert_with(|| (Instant::now(), look_around(dir)));
        let a = a.clone()?;
        let rel = format!("{}{}", a.prefix, file.file_name().unwrap_or_default().to_string_lossy());
        Ok((a, rel))
    }

    fn shared(&self, cwd: &Path) -> Res<PathBuf> {
        if let Some(p) = self.shared.lock().unwrap().get(cwd) {
            return Ok(p.clone());
        }
        let p = cwd.join(text(cwd, &["rev-parse", "--git-common-dir"], None)?.trim());
        self.shared.lock().unwrap().insert(cwd.into(), p.clone());
        Ok(p)
    }

    /// `local` never downloads.
    fn content(&self, cwd: &Path, data: Vec<u8>, local: bool) -> Res<Vec<u8>> {
        let Some((oid, size)) = pointer(&data) else { return Ok(data) };
        // Starting git-lfs takes longer than reading the file it would read.
        let here = self.shared(cwd).ok().and_then(|s| std::fs::read(s.join("lfs/objects").join(&oid[..2]).join(&oid[2..4]).join(&oid)).ok());
        if let Some(d) = here.filter(|d| d.len() as u64 == size) {
            return Ok(d);
        }
        if local {
            return Err(NOT_HERE.into());
        }
        let failed = |why: &str| format!("This version is stored in Git LFS and could not be downloaded. {why}");
        match run(cwd, &["lfs", "smudge"], Some(&data)) {
            Ok(d) if !d.starts_with(LFS) => Ok(d),
            Ok(_) => Err(failed("")),
            Err(e) => Err(failed(String::from(e).lines().last().unwrap_or(""))),
        }
    }

    /// The topmost ignored folder around a file, or the file's own folder when git ignores only the file. Nothing
    /// when neither is ignored, and for a file at the root, whose folder is the whole repository.
    fn ignored_folder(&self, root: &Path, rel: &str, listed: bool) -> Option<String> {
        let ways: Vec<&str> = rel.match_indices('/').map(|(i, _)| &rel[..i]).chain([rel]).collect();
        // Git ends with an error when it ignores none of them.
        let out = text(root, &["check-ignore", "-z", "--stdin", "--no-index"], Some(&(ways.join("\0") + "\0"))).unwrap_or_default();
        let top = ways.iter().find(|w| fields(&out).any(|i| i == **w))?;
        if *top != rel {
            return Some((*top).into());
        }
        rel.rfind('/').filter(|_| !listed).map(|i| rel[..i].into())
    }
}

/// Every commit up to `from` that changed a file, newest first, following renames; and whether there are more.
fn versions(cwd: &Path, from: &str, rel: &str) -> (Vec<Revision>, bool) {
    let mut list: Vec<Revision> = Vec::new();
    let (mut rev, mut path) = (from.to_string(), rel.to_string());
    while list.len() < MOST_REVISIONS {
        // It fails in a repository with no commits yet.
        let Ok(part) = commits(cwd, &rev, &path, MOST_REVISIONS - list.len()) else { break };
        list.extend(part);
        let Some(first) = list.last_mut().filter(|r| r.status == Status::Added) else { break };
        let Ok(Some(before)) = renamed_from(cwd, first) else { break };
        first.status = Status::Renamed;
        first.from = Some(before.clone());
        rev = format!("{}^", first.hash);
        path = before;
    }
    let truncated = list.len() >= MOST_REVISIONS;
    list.retain(|r| r.blob.bytes().any(|c| c != b'0'));
    sizes(cwd, &mut list);
    (list, truncated)
}

/// Patterns for git that find the models.
fn only_models() -> Vec<String> {
    FORMATS.iter().map(|e| format!(":(icase)*.{e}")).collect()
}
fn with_models(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).chain(["--".into()]).chain(only_models()).collect()
}

impl Git for GitProgram {
    fn history(&self, file: &str) -> History {
        let (repo, rel) = match self.around(file) {
            Ok(r) => r,
            Err(why) => return History::none(why),
        };
        let cwd = repo.root.as_path();
        let (web, state, (revisions, truncated)) = std::thread::scope(|s| {
            let (web, state) = (s.spawn(|| web_page(cwd)), s.spawn(|| status(cwd, &rel).unwrap_or_default()));
            let list = versions(cwd, "HEAD", &rel);
            (web.join().unwrap_or_default(), state.join().unwrap_or_default(), list)
        });
        let tracked = !state.starts_with("??") && !state.starts_with("!!");
        let root = repo.root.to_string_lossy().into_owned();
        History { dirty: tracked && !state.is_empty(), repo: Ok(Repo { root, rel, branch: repo.branch, tracked, web }), revisions, truncated }
    }

    /// Models that git ignores are left out, except `file` itself and those in the ignored folders that a model was opened from.
    fn models(&self, file: &str) -> Res<Option<RepoModels>> {
        let Ok((repo, rel)) = self.around(file) else { return Ok(None) };
        let out = text(&repo.root, &with_models(&["ls-files", "-z", "-t", "--cached", "--deleted", "--others", "--exclude-standard"]), None)?;
        // Deleted files, and those that a sparse checkout leaves out, are only in the index.
        let entries: Vec<(&str, &str)> = fields(&out).filter_map(|s| s.split_once(' ')).collect();
        let missing: BTreeSet<&str> = entries.iter().filter(|e| matches!(e.0, "R" | "S")).map(|e| e.1).collect();
        let mut paths: BTreeSet<String> = entries.iter().map(|e| e.1).filter(|p| !missing.contains(p)).map(String::from).collect();
        let folder = self.ignored_folder(&repo.root, &rel, paths.contains(&rel));
        let folders = {
            let mut l = self.opened_ignored.lock().unwrap();
            let l = l.entry(repo.root.clone()).or_default();
            l.extend(folder);
            l.clone()
        };
        for f in folders {
            // A folder that was deleted since has no models.
            let more = text(&repo.root.join(f), &with_models(&["ls-files", "-z", "--full-name", "--others"]), None).unwrap_or_default();
            paths.extend(fields(&more).map(String::from));
        }
        if is_model(&rel) {
            paths.insert(rel);
        }
        let head = Head { branch: repo.branch, commit: repo.commit, web: web_page(&repo.root) };
        Ok(Some(RepoModels { root: repo.root.to_string_lossy().into_owned(), paths: paths.into_iter().collect(), cut: false, head: Some(head) }))
    }

    fn changes(&self, file: &str) -> Res<Option<RepoChanges>> {
        let Ok((repo, _)) = self.around(file) else { return Ok(None) };
        let cwd = &repo.root;
        let mut changes = RepoChanges { root: cwd.to_string_lossy().into_owned(), files: BTreeMap::new() };
        let tracked = text(cwd, &with_models(&["ls-files", "-z"]), None)?;
        let tracked: Vec<&str> = fields(&tracked).collect();
        let safe = if tracked.is_empty() { Some(vec![]) } else { no_filters(cwd, &tracked)? };
        let Some(mut args) = safe else { return Ok(Some(changes)) };
        args.extend(with_models(&["status", "--porcelain", "-z", "--untracked-files=all", "--no-renames", "--ignore-submodules=all"]));
        let out = text(cwd, &args, None)?;
        // Separated by zeros: two letters for the index and the disk, a space, path
        changes.files = fields(&out)
            .filter_map(|s| Some((s.get(3..)?.to_string(), s.get(..2)?)))
            .map(|(p, s)| (p, if s == "??" || s.contains('A') { Fresh::New } else { Fresh::Changed }))
            .collect();
        Ok(Some(changes))
    }

    fn places(&self, root: &str) -> Res<Places> {
        let cwd = Path::new(root);
        let names = ["for-each-ref", "--sort=-committerdate", "--format=%(symref)%1f%(refname:short)%1f%(objectname)", "refs/heads", "refs/remotes"];
        let branch = |l: &str| {
            let [link, name, at] = l.split('\x1f').collect::<Vec<_>>()[..] else { return None };
            // "origin/HEAD" only repeats another one.
            link.is_empty().then(|| Branch { name: name.into(), at: at.into() })
        };
        let branches = text(cwd, &names, None)?.lines().filter_map(branch).collect();
        // It fails in a repository with no commits yet.
        let log = ["log", MOST_COMMITS, "--format=%H%x1f%an%x1f%aI%x1f%D%x1f%s", "HEAD", "--branches", "--remotes", "--"];
        let commit = |l: &str| {
            let [hash, author, date, refs, subject] = l.splitn(5, '\x1f').collect::<Vec<_>>()[..] else { return None };
            Some(Commit { hash: hash.into(), author: author.into(), date: date.into(), subject: subject.into(), refs: ref_names(refs) })
        };
        let commits = text(cwd, &log, None).unwrap_or_default().lines().filter_map(commit).collect();
        Ok(Places { branches, commits })
    }

    fn models_at(&self, root: &str, commit: &str) -> Res<Vec<String>> {
        if !is_hash(commit) {
            return Err(BAD_COMMIT.into());
        }
        // Separated by zeros: "<mode> <type> <hash>", a tab, path
        let out = text(Path::new(root), &["ls-tree", "-r", "-z", "--full-tree", commit], None)?;
        Ok(fields(&out).filter_map(|e| e.split_once('\t')).filter(|(what, p)| what.starts_with("100") && is_model(p)).map(|e| e.1.into()).collect())
    }

    fn changes_since(&self, root: &str, commit: &str) -> Res<BTreeMap<String, Fresh>> {
        let (cwd, then) = (Path::new(root), self.models_at(root, commit)?);
        let names: Vec<&str> = then.iter().map(String::as_str).collect();
        let safe = if names.is_empty() { None } else { no_filters(cwd, &names)? };
        let Some(mut args) = safe else { return Ok(BTreeMap::new()) };
        args.extend(with_models(&["diff", "--name-status", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", "--ignore-submodules=all", commit]));
        let out = text(cwd, &args, None)?;
        // Separated by zeros: letter, path
        let all: Vec<&str> = fields(&out).collect();
        let fresh = |what: &str| match what {
            "D" => Some(Fresh::Gone),
            // The commit does not have it.
            "A" => None,
            _ => Some(Fresh::Changed),
        };
        Ok(all.chunks_exact(2).filter_map(|c| Some((c[1].to_string(), fresh(c[0])?))).collect())
    }

    fn history_at(&self, root: &str, commit: &str, path: &str) -> History {
        if !is_hash(commit) {
            return History::none(NoRepo::Failed(BAD_COMMIT.into()));
        }
        let cwd = Path::new(root);
        let (revisions, truncated) = versions(cwd, commit, path);
        let repo = Repo { root: root.into(), rel: path.into(), branch: github::ref_name(commit), tracked: true, web: web_page(cwd) };
        History { repo: Ok(repo), revisions, dirty: false, truncated }
    }

    fn blob(&self, root: &str, sha: &str, local: bool) -> Res<Vec<u8>> {
        if !is_hash(sha) {
            return Err("Bad object name".into());
        }
        let root = Path::new(root);
        self.content(root, read_object(root, sha, local)?, local)
    }

    fn sibling(&self, root: &str, rev: &str, model: &str, rel: &str) -> Res<Vec<u8>> {
        if !is_hash(rev) {
            return Err(BAD_COMMIT.into());
        }
        let at = format!("{rev}:{}", beside(model, rel)?);
        let sha = text(Path::new(root), &["rev-parse", "--verify", "--end-of-options", &at], None)?;
        self.blob(root, sha.trim(), false)
    }

    fn smudge(&self, folder: &Path, data: Vec<u8>) -> Res<Vec<u8>> {
        self.content(folder, data, false)
    }

    fn root_of(&self, file: &str) -> Option<String> {
        self.around(file).ok().map(|(r, _)| r.root.to_string_lossy().into_owned())
    }
}

/// Never downloads every version of a partial clone just to learn its size.
fn sizes(cwd: &Path, list: &mut [Revision]) {
    if list.is_empty() {
        return;
    }
    let Ok(mut c) = command(cwd) else { return };
    c.args(["cat-file", "--batch-check=%(objectsize)"]).env("GIT_NO_LAZY_FETCH", "1");
    let names: String = list.iter().map(|r| format!("{}\n", r.blob)).collect();
    let out = finish(c, Some(names.as_bytes())).unwrap_or_default();
    for (r, size) in list.iter_mut().zip(String::from_utf8_lossy(&out).lines()) {
        r.size = size.parse().unwrap_or(0);
        // Git LFS keeps the real size in the pointer.
        if (1..=POINTER_MAX).contains(&r.size)
            && let Some((_, size)) = read_object(cwd, &r.blob, true).ok().and_then(|d| pointer(&d))
        {
            r.size = size;
        }
    }
}
