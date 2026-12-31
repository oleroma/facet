//! Models that live on GitHub and were never copied here. A model has an address, github://owner/name/ref/path,
//! which works wherever the app takes a file path. The rules for its history are those of git.rs.
//! Only ever reads: GET, and GraphQL queries.

use crate::archive::{ESCAPED, build_file, release_file};
use crate::git::pointer;
use crate::tree::{beside, by_name, name_of, related};
use crate::web::{Request, UNREACHED, Web};
use crate::*;
use base64::Engine;
use percent_encoding::{percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::sync::Mutex;

const PREFIX: &str = "github://";
const API: &str = "https://api.github.com";
/// The last versions are kept up to this many bytes, because a picture and a comparison need the same ones.
const KEEP: usize = 96 << 20;
const MOST_REVISIONS: usize = 300;
const PAGE: usize = 100;
const LFS_TYPE: &str = "application/vnd.git-lfs+json";
const RAW: &str = "application/vnd.github.raw+json";

#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub repo: String,
    /// A branch, a tag or a commit.
    pub at: String,
    pub path: String,
}

pub fn on_github(address: &str) -> bool {
    address.starts_with(PREFIX)
}
fn escape(s: &str) -> String {
    utf8_percent_encode(s, ESCAPED).to_string()
}
fn escape_path(s: &str) -> String {
    s.split('/').map(escape).collect::<Vec<_>>().join("/")
}
pub fn address_of(p: &Place) -> String {
    format!("{PREFIX}{}/{}/{}", p.repo, escape(&p.at), p.path)
}
pub fn root_of(repo: &str, at: &str) -> String {
    format!("{PREFIX}{repo}/{}", escape(at))
}
pub fn place_of(address: &str) -> Place {
    let mut parts = address.strip_prefix(PREFIX).unwrap_or(address).splitn(4, '/');
    let mut next = || parts.next().unwrap_or("");
    let repo = format!("{}/{}", next(), next());
    Place { repo, at: percent_decode_str(next()).decode_utf8_lossy().into_owned(), path: next().into() }
}
/// The repository of a root, which may leave out the branch.
pub fn repo_at(root: &str) -> String {
    place_of(root).repo
}

/// Readable names for commits that stand for something else, such as the head of a pull request.
static NAMES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
pub fn name_ref(at: &str, name: &str) {
    NAMES.lock().unwrap().insert(at.into(), name.into());
}
/// Is it the full name of a commit, not that of a branch?
pub fn is_commit(at: &str) -> bool {
    at.len() == 40 && at.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn ref_name(at: &str) -> String {
    NAMES.lock().unwrap().get(at).cloned().unwrap_or_else(|| if is_commit(at) { at[..7].into() } else { at.into() })
}

// ---- Requests ----

#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    /// GitHub's answer, or 0 when there was none.
    pub status: u16,
    pub message: String,
}
type Got<T> = Result<T, Problem>;

const SIGNED_OUT: u16 = 401;
const TOO_OFTEN: u16 = 429;

impl From<Problem> for String {
    fn from(p: Problem) -> String {
        p.message
    }
}
impl From<String> for Problem {
    /// GitHub's answer to a failed request, in words for the person who made it.
    fn from(text: String) -> Self {
        let say = |status, message: String| Problem { status, message };
        let code = text.split(' ').next().and_then(|c| c.parse::<u16>().ok()).filter(|c| (100..600).contains(c));
        let Some(status) = code else {
            return say(0, if text.starts_with(UNREACHED) || text.is_empty() { "GitHub cannot be reached. Check the connection.".into() } else { text });
        };
        let rest = text.split_once(' ').map_or("", |x| x.1);
        let said = serde_json::from_str::<Value>(rest).ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_else(|| rest.into());
        match status {
            SIGNED_OUT if said.starts_with("Sign in") => say(status, said),
            SIGNED_OUT => say(status, "GitHub no longer accepts this sign-in. Sign in again.".into()),
            _ if said.to_lowercase().contains("rate limit") => say(TOO_OFTEN, "GitHub limits how often Facet may ask. Try again in a few minutes.".into()),
            404 => say(status, "GitHub cannot find this, or this sign-in may not read it.".into()),
            403 => say(status, format!("This sign-in may not read that. {said}")),
            _ => say(status, format!("GitHub answered: {}", if said.is_empty() { status.to_string() } else { said })),
        }
    }
}

fn problem(status: u16, message: impl Into<String>) -> Problem {
    Problem { status, message: message.into() }
}

/// Where the sign-in is kept.
pub trait Tokens: Send + Sync {
    fn get(&self) -> Option<String>;
    fn set(&self, token: Option<&str>) -> Res<()>;
}

/// What a sign-in is for: everything the person has, or only repositories chosen when the token was made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    All,
    Chosen,
}

type Listed = (String, RepoModels);

pub struct GitHub {
    web: Box<dyn Web>,
    tokens: Box<dyn Tokens>,
    /// The last versions read, oldest first.
    kept: Mutex<Vec<(String, Data)>>,
    /// The last list. Opening the next model of the same repository needs no new request.
    listed: Mutex<Option<Listed>>,
}

const COMMITS: &str = "query($owner:String!,$name:String!,$at:String!,$path:String!,$count:Int!,$after:String){repository(owner:$owner,name:$name){object(expression:$at){... on Commit{history(path:$path,first:$count,after:$after){pageInfo{hasNextPage endCursor} nodes{
  oid messageHeadline messageBody authoredDate author{name} parents(first:1){totalCount nodes{oid}} file(path:$path){oid size type}}}}}}}";
const TAGS: &str =
    "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){refs(refPrefix:\"refs/tags/\",last:100){nodes{name target{oid ... on Tag{target{oid}}}}}}}";
const BLOB: &str = "query($owner:String!,$name:String!,$at:String!){repository(owner:$owner,name:$name){object(expression:$at){... on Blob{oid byteSize}}}}";
const TREE: &str = "query($owner:String!,$name:String!,$at:String!){repository(owner:$owner,name:$name){object(expression:$at){... on Tree{entries{name type}}}}}";

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}
fn string(v: &Value) -> String {
    v.as_str().unwrap_or("").into()
}

struct Commit {
    v: Value,
}
impl Commit {
    fn oid(&self) -> &str {
        self.v["oid"].as_str().unwrap_or("")
    }
    fn blob(&self) -> Option<&str> {
        self.v["file"]["oid"].as_str()
    }
    fn parent(&self) -> Option<&str> {
        self.v["parents"]["nodes"][0]["oid"].as_str()
    }
    fn revision(&self, path: &str, tags: &HashMap<String, Vec<String>>) -> Option<Revision> {
        // Merges only repeat what their branches changed.
        if self.v["parents"]["totalCount"].as_u64()? > 1 {
            return None;
        }
        Some(Revision {
            hash: self.oid().into(),
            author: string(&self.v["author"]["name"]),
            date: string(&self.v["authoredDate"]),
            subject: string(&self.v["messageHeadline"]),
            body: string(&self.v["messageBody"]),
            refs: tags.get(self.oid()).cloned().unwrap_or_default(),
            blob: self.blob()?.into(),
            status: Status::Changed,
            path: path.into(),
            from: None,
            size: self.v["file"]["size"].as_u64().unwrap_or(0),
        })
    }
}

struct Entry {
    sha: String,
}

impl GitHub {
    pub fn new(web: Box<dyn Web>, tokens: Box<dyn Tokens>) -> Self {
        GitHub { web, tokens, kept: Mutex::default(), listed: Mutex::default() }
    }

    fn ask(&self, path: &str, accept: Option<&str>, query: Option<String>, token: Option<&str>, once: bool) -> Res<web::Answer> {
        if !path.starts_with('/') {
            return Err("Bad address".into());
        }
        let mut headers = vec![("Accept".into(), accept.unwrap_or("application/vnd.github+json").into()), ("X-GitHub-Api-Version".into(), "2022-11-28".into())];
        headers.extend(token.map(|t| ("Authorization".into(), format!("Bearer {t}"))));
        self.web.send(&Request { url: format!("{API}{path}"), headers, body: query, once })
    }
    fn bytes(&self, path: &str, accept: Option<&str>) -> Got<Vec<u8>> {
        Ok(self.ask(path, accept, None, self.tokens.get().as_deref(), false)?.bytes()?)
    }
    fn json(&self, path: &str) -> Got<Value> {
        parsed(&self.bytes(path, None)?)
    }
    fn graph(&self, query: &str, repo: &str, more: Value) -> Got<Value> {
        // Public repositories can be read without a sign-in, but GraphQL can't.
        let token = self.tokens.get().ok_or_else(|| problem(SIGNED_OUT, "Sign in to GitHub first"))?;
        let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
        let mut variables = more;
        variables["owner"] = owner.into();
        variables["name"] = name.into();
        let body = json!({ "query": query, "variables": variables }).to_string();
        let mut answer = parsed(&self.ask("/graphql", None, Some(body), Some(&token), false)?.bytes()?)?;
        let found = answer["data"]["repository"].take();
        if found.is_null() {
            return Err(format!("404 {}", json!({ "message": answer["errors"][0]["message"] })).into());
        }
        Ok(found)
    }

    // ---- The sign-in ----

    pub fn signed_in(&self) -> Option<Reach> {
        // A token of the newer kind is made for chosen repositories; any other sign-in reaches all of them.
        self.tokens.get().map(|t| if t.starts_with("github_pat_") { Reach::Chosen } else { Reach::All })
    }
    /// Keeps the token only if GitHub accepts it.
    pub fn sign_in(&self, token: &str) -> Got<()> {
        const LENGTH: std::ops::RangeInclusive<usize> = 20..=300;
        let t = token.trim();
        if t.is_empty() {
            return Err(problem(0, "Paste a token first"));
        }
        if !LENGTH.contains(&t.len()) || !t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(problem(0, "That does not look like a GitHub token"));
        }
        self.ask("/user", None, None, Some(t), false)?.bytes()?;
        Ok(self.tokens.set(Some(t))?)
    }
    pub fn sign_out(&self) -> Res<()> {
        self.tokens.set(None)
    }

    // ---- Reading a model ----

    /// A file of a release or a build. GitHub sends it from another server, which must not get the token.
    pub fn file(&self, path: &str) -> Got<Box<dyn Read + Send>> {
        let accept = path.contains("/releases/").then_some("application/octet-stream");
        let first = self.ask(path, accept, None, self.tokens.get().as_deref(), true)?;
        let Some(to) = first.location else { return Ok(first.ok()?.body) };
        if !to.starts_with("https:") {
            return Err(problem(0, "The download's address is not https"));
        }
        Ok(self.web.send(&Request { url: to, ..Request::default() })?.ok()?.body)
    }

    /// Git LFS leaves a small text in place of the file; this gets the file.
    fn real(&self, repo: &str, data: Vec<u8>) -> Got<Vec<u8>> {
        let Some((oid, size)) = pointer(&data) else { return Ok(data) };
        let failed = |why: String| problem(0, format!("This version is stored in Git LFS and could not be downloaded. {why}"));
        let mut headers = vec![("Accept".to_string(), LFS_TYPE.to_string()), ("Content-Type".into(), LFS_TYPE.into())];
        headers.extend(self.tokens.get().map(|t| ("Authorization".into(), format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{t}"))))));
        let body = json!({ "operation": "download", "transfers": ["basic"], "objects": [{ "oid": oid, "size": size }] }).to_string();
        let answer = self.web.send(&Request { url: format!("https://github.com/{repo}.git/info/lfs/objects/batch"), headers, body: Some(body), once: false })?;
        let status = answer.status;
        let answer = parsed(&answer.bytes().map_err(|_| failed(format!("GitHub answered {status}.")))?)?;
        let file = &answer["objects"][0];
        let from = &file["actions"]["download"];
        let Some(href) = from["href"].as_str() else { return Err(failed(file["error"]["message"].as_str().unwrap_or("GitHub does not have it.").into())) };
        if !href.starts_with("https:") {
            return Err(failed("The address is not https.".into()));
        }
        let headers = from["header"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), string(v))).collect();
        let data = self.web.send(&Request { url: href.into(), headers, ..Request::default() })?;
        let status = data.status;
        let data = data.bytes().map_err(|_| failed(format!("The download answered {status}.")))?;
        let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        if sum == oid { Ok(data) } else { Err(failed("The download is damaged.".into())) }
    }

    /// The content of a git object.
    pub fn blob(&self, repo: &str, sha: &str) -> Got<Data> {
        let have = {
            let mut kept = self.kept.lock().unwrap();
            kept.iter().position(|k| k.0 == sha).map(|i| kept.remove(i).1)
        };
        let data = match have {
            Some(d) => d,
            None => Arc::new(self.real(repo, self.bytes(&format!("/repos/{repo}/git/blobs/{sha}"), Some(RAW))?)?),
        };
        let mut kept = self.kept.lock().unwrap();
        kept.push((sha.into(), data.clone()));
        while kept.len() > 1 && kept.iter().map(|k| k.1.len()).sum::<usize>() > KEEP {
            kept.remove(0);
        }
        Ok(data)
    }

    fn entry(&self, p: &Place) -> Got<Entry> {
        let r = self.graph(BLOB, &p.repo, json!({ "at": format!("{}:{}", p.at, p.path) }));
        let sha = match r {
            Ok(r) => r["object"]["oid"].as_str().map(String::from),
            // The other API says it too, and needs no sign-in for a public repository.
            Err(e) if e.status == SIGNED_OUT => self.json(&format!("/repos/{}/contents/{}?ref={}", p.repo, escape_path(&p.path), escape(&p.at)))?["sha"].as_str().map(String::from),
            Err(e) => return Err(e),
        };
        sha.map(|sha| Entry { sha }).ok_or_else(|| problem(404, format!("{} is not in {}", name_of(&p.path), ref_name(&p.at))))
    }

    pub(crate) fn read(&self, address: &str) -> Res<File> {
        let p = place_of(address);
        let e = self.entry(&p)?;
        Ok(File { data: self.blob(&p.repo, &e.sha)?, id: e.sha })
    }

    /// A file next to a model in the same version.
    pub(crate) fn companion(&self, p: &Place, rel: &str) -> Got<Vec<u8>> {
        let path = beside(&p.path, rel)?;
        self.real(&p.repo, self.bytes(&format!("/repos/{}/contents/{}?ref={}", p.repo, escape_path(&path), escape(&p.at)), Some(RAW))?)
    }

    // ---- History ----

    /// Commits reachable from `at` that changed this path, newest first, and whether that is all of them.
    fn commits(&self, repo: &str, at: &str, path: &str, limit: usize) -> Got<(Vec<Commit>, bool)> {
        let mut out = Vec::new();
        let mut after = Value::Null;
        while out.len() < limit {
            let r = self.graph(COMMITS, repo, json!({ "at": at, "path": path, "count": PAGE.min(limit - out.len()), "after": after }))?;
            let h = &r["object"]["history"];
            if h.is_null() {
                break;
            }
            out.extend(list(&h["nodes"]).iter().map(|v| Commit { v: v.clone() }));
            if h["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                return Ok((out, true));
            }
            after = h["pageInfo"]["endCursor"].clone();
        }
        Ok((out, false))
    }

    /// The path a model had before the commit that added it here. GitHub doesn't say how alike the two are, so an
    /// unrelated name counts only when nothing else changed.
    fn renamed_from(&self, repo: &str, c: &Commit, path: &str) -> Got<Option<String>> {
        const PAGES: usize = 3;
        let Some(parent) = c.parent() else { return Ok(None) };
        for page in 1..=PAGES {
            let r = self.json(&format!("/repos/{repo}/commits/{}?per_page={PAGE}&page={page}", c.oid()))?;
            let files = list(&r["files"]);
            if let Some(f) = files.iter().find(|f| f["filename"] == path) {
                let from = f["previous_filename"].as_str().filter(|_| f["status"] == "renamed");
                let Some(from) = from.filter(|p| ending(p) == ending(path)) else { return Ok(None) };
                let is_same = name_of(from) == name_of(path)
                    || related(from, path)
                    || Some(self.entry(&Place { repo: repo.into(), at: parent.into(), path: from.into() })?.sha.as_str()) == c.blob();
                return Ok(is_same.then(|| from.into()));
            }
            if files.len() < PAGE {
                break;
            }
        }
        Ok(None)
    }

    fn tags(&self, repo: &str) -> Got<HashMap<String, Vec<String>>> {
        let r = self.graph(TAGS, repo, json!({}))?;
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for t in list(&r["refs"]["nodes"]) {
            let at = t["target"]["target"]["oid"].as_str().or(t["target"]["oid"].as_str()).unwrap_or("");
            out.entry(at.into()).or_default().push(string(&t["name"]));
        }
        Ok(out)
    }

    pub(crate) fn history(&self, address: &str) -> Got<History> {
        let Place { repo, at, path } = place_of(address);
        if self.tokens.get().is_none() {
            return Ok(History::none(NoRepo::SignedOut));
        }
        // Without its tags the history still helps.
        let tags = self.tags(&repo).unwrap_or_default();
        let mut revisions: Vec<Revision> = Vec::new();
        let (mut from, mut rel, mut seen, mut truncated) = (at.clone(), path.clone(), 0, false);
        while seen < MOST_REVISIONS {
            let (commits, all) = self.commits(&repo, &from, &rel, MOST_REVISIONS - seen)?;
            seen += commits.len();
            truncated = !all;
            revisions.extend(commits.iter().filter_map(|c| c.revision(&rel, &tags)));
            let Some(first) = commits.last().filter(|c| all && c.blob().is_some()) else { break };
            let before = self.renamed_from(&repo, first, &rel)?;
            if let Some(last) = revisions.last_mut().filter(|r| r.hash == first.oid()) {
                last.status = if before.is_some() { Status::Renamed } else { Status::Added };
                last.from = before.clone();
            }
            let (Some(before), Some(parent)) = (before, first.parent()) else { break };
            (from, rel) = (parent.into(), before);
        }
        let web = Some(format!("https://github.com/{repo}"));
        let place = Repo { root: format!("{PREFIX}{repo}"), rel: path, branch: ref_name(&at), tracked: true, web };
        Ok(History { repo: Ok(place), revisions, dirty: false, truncated })
    }

    // ---- Every model of a repository ----

    pub fn models(&self, address: &str) -> Got<RepoModels> {
        let Place { repo, at, .. } = place_of(address);
        let root = root_of(&repo, &at);
        let mut listed = self.listed.lock().unwrap();
        if let Some((_, m)) = listed.as_ref().filter(|l| l.0 == root) {
            return Ok(m.clone());
        }
        let t = self.json(&format!("/repos/{repo}/git/trees/{}?recursive=1", escape(&at)))?;
        let mut paths: Vec<String> = list(&t["tree"]).iter().filter(|e| e["type"] == "blob").map(|e| string(&e["path"])).filter(|p| is_model(p)).collect();
        paths.sort_by(|a, b| by_name(a, b));
        let m = RepoModels { root: root.clone(), paths, cut: t["truncated"].as_bool() == Some(true), head: None };
        *listed = Some((root, m.clone()));
        Ok(m)
    }

    pub(crate) fn folder(&self, address: &str) -> Got<Vec<String>> {
        let p = place_of(address);
        let dir = p.path.rfind('/').map_or("", |i| &p.path[..i + 1]);
        let t = self.models(address)?;
        let mut names: Vec<String> = if t.cut {
            let r = self.graph(TREE, &p.repo, json!({ "at": format!("{}:{}", p.at, dir.trim_end_matches('/')) }))?;
            list(&r["object"]["entries"]).iter().filter(|e| e["type"] == "blob").map(|e| string(&e["name"])).filter(|n| is_model(n)).collect()
        } else {
            t.paths.iter().filter_map(|x| x.strip_prefix(dir)).filter(|n| !n.contains('/')).map(String::from).collect()
        };
        names.sort_by(|a, b| by_name(a, b));
        Ok(names.into_iter().map(|n| address_of(&Place { path: format!("{dir}{n}"), ..p.clone() })).collect())
    }

    // ---- Browsing ----

    /// Whether GitHub answers this path for the sign-in there is.
    fn allows(&self, path: &str) -> Got<bool> {
        match self.json(path) {
            Ok(_) => Ok(true),
            Err(e) if matches!(e.status, 403 | 404) => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Was the token made for this repository? GitHub does not tell, and lists every public one too. A private one can
    /// be read only then. A public one always can, but who works on it is answered only to a token made for it.
    fn made_for(&self, r: &RepoItem) -> Got<bool> {
        self.allows(&format!("/repos/{}/{}?per_page=1", r.name, if r.hidden { "branches" } else { "collaborators" }))
    }

    /// The repositories of the person who signed in, the last changed first. For a token made for chosen ones, only those.
    pub fn repositories(&self, reach: Reach) -> Got<Vec<RepoItem>> {
        const PAGES: usize = 5;
        /// How many repositories it asks about at the same time.
        const AT_ONCE: usize = 20;
        let mut all = Vec::new();
        for page in 1..=PAGES {
            let l = self.json(&format!("/user/repos?sort=pushed&per_page={PAGE}&page={page}"))?;
            all.extend(list(&l).iter().map(repo_item));
            if list(&l).len() < PAGE {
                break;
            }
        }
        if reach == Reach::All {
            return Ok(all);
        }
        let mut out = Vec::new();
        for some in all.chunks(AT_ONCE) {
            let ok: Vec<Got<bool>> = std::thread::scope(|s| {
                let asked: Vec<_> = some.iter().map(|r| s.spawn(|| self.made_for(r))).collect();
                asked.into_iter().map(|t| t.join().expect("it does not panic")).collect()
            });
            for (r, ok) in some.iter().zip(ok) {
                if ok? {
                    out.push(r.clone());
                }
            }
        }
        Ok(out)
    }
    pub fn repository(&self, name: &str) -> Got<RepoItem> {
        Ok(repo_item(&self.json(&format!("/repos/{name}"))?))
    }
    fn branches(&self, repo: &str) -> Got<Vec<String>> {
        Ok(list(&self.json(&format!("/repos/{repo}/branches?per_page={PAGE}"))?).iter().map(|b| string(&b["name"])).collect())
    }
    /// The branches, and the latest commits of the main one.
    pub(crate) fn places(&self, repo: &str) -> Got<Places> {
        let branches = self.branches(repo)?.into_iter().map(|name| Branch { at: name.clone(), name }).collect();
        let commit = |c: &Value| {
            let (message, author) = (c["commit"]["message"].as_str().unwrap_or(""), &c["commit"]["author"]);
            let subject = message.lines().next().unwrap_or("").into();
            crate::Commit { hash: string(&c["sha"]), author: string(&author["name"]), date: string(&author["date"]), subject, refs: vec![] }
        };
        let commits = list(&self.json(&format!("/repos/{repo}/commits?per_page={PAGE}"))?).iter().map(commit).collect();
        Ok(Places { branches, commits })
    }
    pub fn pulls(&self, repo: &str) -> Got<Vec<Pull>> {
        Ok(list(&self.json(&format!("/repos/{repo}/pulls?state=all&sort=updated&direction=desc&per_page=50"))?).iter().map(pull_item).collect())
    }
    pub fn pull(&self, repo: &str, number: u64) -> Got<Pull> {
        Ok(pull_item(&self.json(&format!("/repos/{repo}/pulls/{number}"))?))
    }
    /// The models that a pull request changes, and the commit it is compared with: where its branch left the base.
    pub fn changes_in(&self, repo: &str, p: &Pull) -> Got<PullModels> {
        const PAGES: usize = 10;
        let c = self.json(&format!("/repos/{repo}/compare/{}...{}?per_page=1", p.base, p.head))?;
        let mut models = Vec::new();
        for page in 1..=PAGES {
            let l = self.json(&format!("/repos/{repo}/pulls/{}/files?per_page={PAGE}&page={page}", p.number))?;
            models.extend(list(&l).iter().map(|f| {
                let path = string(&f["filename"]);
                let status = match f["status"].as_str() {
                    Some("added" | "copied") => Status::Added,
                    Some("removed") => Status::Removed,
                    Some("renamed") => Status::Renamed,
                    _ => Status::Changed,
                };
                PullModel { from: f["previous_filename"].as_str().unwrap_or(&path).into(), path, status }
            }));
            if list(&l).len() < PAGE {
                break;
            }
        }
        models.retain(|m| is_model(&m.path));
        Ok(PullModels { models, base: string(&c["merge_base_commit"]["sha"]) })
    }

    // ---- Releases and builds ----

    /// Releases with a zip or a model, newest first.
    pub fn releases(&self, repo: &str) -> Got<Vec<Bundle>> {
        let l = self.json(&format!("/repos/{repo}/releases?per_page={PAGE}"))?;
        let bundle = |r: &Value| {
            let (tag, name) = (string(&r["tag_name"]), string(&r["name"]));
            let files = list(&r["assets"]).iter().map(|a| (string(&a["name"]), a)).filter(|(n, _)| is_zip(n) || is_model(n));
            Bundle {
                id: r["id"].as_u64().unwrap_or(0),
                about: if name == tag { String::new() } else { name },
                date: string(if r["published_at"].is_null() { &r["created_at"] } else { &r["published_at"] }),
                state: BundleState::Release,
                files: files
                    .map(|(name, a)| BundleFile { source: release_file(repo, a["id"].as_u64().unwrap_or(0)), name, size: a["size"].as_u64().unwrap_or(0), gone: false })
                    .collect(),
                label: tag.clone(),
                title: tag,
            }
        };
        Ok(list(&l).iter().map(bundle).filter(|b| !b.files.is_empty()).collect())
    }

    /// Runs of GitHub Actions that left files, newest first.
    pub fn builds(&self, repo: &str) -> Got<Vec<Bundle>> {
        let artifacts = self.json(&format!("/repos/{repo}/actions/artifacts?per_page={PAGE}"))?;
        let runs = self.json(&format!("/repos/{repo}/actions/runs?per_page={PAGE}"))?;
        let mut by_run: BTreeMap<u64, Vec<&Value>> = BTreeMap::new();
        for a in list(&artifacts["artifacts"]) {
            by_run.entry(a["workflow_run"]["id"].as_u64().unwrap_or(0)).or_default().push(a);
        }
        let bundle = |(id, l): (u64, Vec<&Value>)| {
            // An old run can be missing from the list of runs; its files still say where they come from.
            let run = list(&runs["workflow_runs"]).iter().find(|r| r["id"].as_u64() == Some(id));
            let at = &l[0]["workflow_run"];
            let sha: String = string(&at["head_sha"]).chars().take(7).collect();
            let number = run.map(|r| format!("#{}", r["run_number"]));
            Bundle {
                id,
                title: run.map_or_else(|| format!("Build of {sha}"), |r| format!("{} #{}", string(&r["name"]), r["run_number"])),
                about: [string(&at["head_branch"]), sha.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
                date: run.and_then(|r| r["run_started_at"].as_str()).map_or_else(|| string(&l[0]["created_at"]), String::from),
                state: if run.is_some_and(|r| r["conclusion"] == "failure") { BundleState::Failed } else { BundleState::Passed },
                files: l
                    .iter()
                    .map(|a| BundleFile {
                        source: build_file(repo, a["id"].as_u64().unwrap_or(0)),
                        name: format!("{}.zip", string(&a["name"])),
                        size: a["size_in_bytes"].as_u64().unwrap_or(0),
                        gone: a["expired"].as_bool() == Some(true),
                    })
                    .collect(),
                label: number.unwrap_or(sha),
            }
        };
        let mut out: Vec<Bundle> = by_run.into_iter().map(bundle).collect();
        out.sort_by(|a, b| b.date.cmp(&a.date));
        Ok(out)
    }

    /// The same link with its branch and path told apart, for branches such as "feature/lid".
    pub fn settle(&self, l: Link) -> Got<Link> {
        let Some(tail) = l.tail.clone().filter(|t| t.contains('/')) else { return Ok(l) };
        let mut names: Vec<String> = self.branches(&l.repo)?.into_iter().filter(|b| tail == *b || tail.starts_with(&format!("{b}/"))).collect();
        names.sort_by_key(|b| std::cmp::Reverse(b.len()));
        let Some(at) = names.into_iter().next() else { return Ok(l) };
        let path = tail.get(at.len() + 1..).filter(|p| is_model(p)).map(String::from);
        Ok(Link { at: Some(at), path, ..l })
    }
}

fn parsed(b: &[u8]) -> Got<Value> {
    serde_json::from_slice(b).map_err(|_| problem(0, "GitHub's answer could not be read"))
}

#[derive(Clone, PartialEq, Debug)]
pub struct RepoItem {
    pub name: String,
    pub description: String,
    pub branch: String,
    pub pushed: String,
    /// Private.
    pub hidden: bool,
}

fn repo_item(r: &Value) -> RepoItem {
    RepoItem {
        name: string(&r["full_name"]),
        description: string(&r["description"]),
        branch: string(&r["default_branch"]),
        pushed: string(&r["pushed_at"]),
        hidden: r["private"].as_bool() == Some(true),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PullState {
    Open,
    Merged,
    Closed,
    Draft,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub state: PullState,
    pub updated: String,
    /// The last commit of its branch, and of the branch it goes to.
    pub head: String,
    pub base: String,
}

fn pull_item(p: &Value) -> Pull {
    let state = match (p["merged_at"].is_string(), p["state"].as_str(), p["draft"].as_bool()) {
        (true, ..) => PullState::Merged,
        (_, Some("closed"), _) => PullState::Closed,
        (_, _, Some(true)) => PullState::Draft,
        _ => PullState::Open,
    };
    Pull {
        number: p["number"].as_u64().unwrap_or(0),
        title: string(&p["title"]),
        author: string(&p["user"]["login"]),
        state,
        updated: string(&p["updated_at"]),
        head: string(&p["head"]["sha"]),
        base: string(&p["base"]["sha"]),
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct PullModel {
    pub path: String,
    pub from: String,
    pub status: Status,
}
#[derive(Clone, PartialEq, Debug)]
pub struct PullModels {
    pub models: Vec<PullModel>,
    pub base: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BundleFile {
    pub source: String,
    pub name: String,
    pub size: u64,
    /// GitHub has deleted it.
    pub gone: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BundleState {
    Release,
    Passed,
    Failed,
}
/// A release, or a run of a workflow, and the files it left.
#[derive(Clone, PartialEq, Debug)]
pub struct Bundle {
    pub id: u64,
    pub title: String,
    /// How a version from it is called.
    pub label: String,
    pub about: String,
    pub date: String,
    pub state: BundleState,
    pub files: Vec<BundleFile>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Link {
    pub repo: String,
    pub pull: Option<u64>,
    pub path: Option<String>,
    pub at: Option<String>,
    /// The branch and the path as they stand in the link: where one ends only the list of branches tells.
    pub tail: Option<String>,
}

/// What a pasted github.com address, or a typed "owner/name", points to.
pub fn read_link(text: &str) -> Option<Link> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let host = ["https://www.github.com/", "https://github.com/", "http://github.com/", "www.github.com/", "github.com/"].iter().find(|h| lower.starts_with(**h));
    let t = &t[host.map_or(0, |h| h.len())..];
    let t = t.split(['?', '#']).next()?;
    let mut parts = t.splitn(3, '/');
    let (owner, name, rest) = (parts.next()?, parts.next()?, parts.next().unwrap_or("").trim_end_matches('/'));
    let name = name.strip_suffix(".git").unwrap_or(name);
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    if !plain(owner) || !plain(name) {
        return None;
    }
    let link = Link { repo: format!("{owner}/{name}"), ..Link::default() };
    let decoded = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
    match rest.split('/').collect::<Vec<_>>()[..] {
        [""] => Some(link),
        ["pull", n, ..] => Some(Link { pull: Some(n.parse().ok()?), ..link }),
        ["blob" | "raw" | "tree", at, ..] => {
            let tail = decoded(&rest[rest.find('/')? + 1..]);
            let path = tail.split_once('/').map(|x| x.1.to_string()).filter(|p| is_model(p));
            Some(Link { at: Some(decoded(at)), path, tail: Some(tail), ..link })
        }
        _ => None,
    }
}
