// Models that live on GitHub and were never copied here. A model has an address, github://owner/name/ref/path,
// which works wherever the app takes a file path. The rules for its history are those of electron/git.cjs.
import { host, type History, type Repo, type RepoModels, type Revision, type Reach } from './host'
import { buildFile, releaseFile } from './archive'

const PREFIX = 'github://'
/** Files that a git repository may hold on GitHub are smaller than this; LFS files are not counted. */
const KEEP = 96 * 1024 * 1024
const HISTORY_LIMIT = 300
const PAGE = 100

export interface Place { repo: string; ref: string; path: string }

export const onGitHub = (address: string) => address.startsWith(PREFIX)
export const addressOf = (p: Place) => `${PREFIX}${p.repo}/${encodeURIComponent(p.ref)}/${p.path}`
export function placeOf(address: string): Place {
  const [owner, name, ref, ...path] = address.slice(PREFIX.length).split('/')
  return { repo: `${owner}/${name}`, ref: decodeURIComponent(ref), path: path.join('/') }
}

/** Readable names for commits that stand for something else, such as the head of a pull request. */
const names = new Map<string, string>()
export const nameRef = (ref: string, name: string) => names.set(ref, name)
export const refName = (ref: string) => names.get(ref) ?? (/^[0-9a-f]{40}$/.test(ref) ? ref.slice(0, 7) : ref)

// ---- Requests ----

export class GitHubError extends Error { constructor(public status: number, message: string) { super(message) } }

/** GitHub's answer to a failed request, in words for the person who made it. */
export function explain(e: unknown): GitHubError {
  if (e instanceof GitHubError) return e
  const text = ((e as Error)?.message ?? '').replace(/^Error invoking remote method '\w+': (Error: )?/, '')
  const [, code, rest] = /^(\d{3}) ([\s\S]*)$/.exec(text) ?? []
  if (!code) return new GitHubError(0, /failed to fetch|net::|resolve host|timeout|timed out/i.test(text) ? 'GitHub cannot be reached. Check the connection.' : text || 'GitHub cannot be reached')
  let said = ''
  try { said = JSON.parse(rest).message } catch { said = rest }
  if (code === '401') return new GitHubError(401, said.startsWith('Sign in') ? said : 'GitHub no longer accepts this sign-in. Sign in again.')
  if (/rate limit/i.test(said)) return new GitHubError(429, 'GitHub limits how often Facet may ask. Try again in a few minutes.')
  if (code === '404') return new GitHubError(404, 'GitHub cannot find this, or this sign-in may not read it.')
  if (code === '403') return new GitHubError(403, `This sign-in may not read that. ${said}`)
  return new GitHubError(+code, `GitHub answered: ${said || code}`)
}

const bytes = async (path: string, accept?: string, query?: string) => { try { return await host.github(path, accept, query) } catch (e) { throw explain(e) } }
const json = async (path: string, query?: string) => JSON.parse(new TextDecoder().decode(await bytes(path, undefined, query)))

async function graph(query: string, variables: Record<string, unknown>): Promise<any> {
  const r = await json('/graphql', JSON.stringify({ query, variables }))
  if (!r.data?.repository) throw explain(new Error(`404 ${JSON.stringify({ message: r.errors?.[0]?.message ?? '' })}`))
  return r.data.repository
}

const split = (repo: string) => { const [owner, name] = repo.split('/'); return { owner, name } }
const part = (s: string) => s.split('/').map(encodeURIComponent).join('/')

// ---- Reading a model ----

const kept = new Map<string, Uint8Array>()

/** Git LFS leaves a small text in place of the file. */
export function pointer(data: Uint8Array): { oid: string; size: number } | null {
  if (data.length > 1024) return null
  const t = new TextDecoder().decode(data)
  const oid = /^oid sha256:([0-9a-f]{64})$/m.exec(t), size = /^size (\d+)$/m.exec(t)
  return t.startsWith('version https://git-lfs.github.com/spec/') && oid && size ? { oid: oid[1], size: +size[1] } : null
}

async function real(repo: string, data: Uint8Array) {
  const p = pointer(data)
  return p ? host.githubLfs(repo, p.oid, p.size) : data
}

/** The content of a git object. The last ones are kept, because a thumbnail and a comparison need the same versions. */
async function blob(repo: string, sha: string): Promise<Uint8Array> {
  let d = kept.get(sha)
  if (d) kept.delete(sha)
  else d = await real(repo, await bytes(`/repos/${repo}/git/blobs/${sha}`, 'application/vnd.github.raw+json'))
  kept.set(sha, d)
  let total = 0
  for (const x of kept.values()) total += x.length
  for (const [k, x] of kept) { if (total <= KEEP) break; kept.delete(k); total -= x.length }
  // Reading a model gives its buffer away to the worker.
  return d.slice()
}

async function entry(p: Place): Promise<{ sha: string; size: number }> {
  const r = await graph('query($owner:String!,$name:String!,$at:String!){repository(owner:$owner,name:$name){object(expression:$at){... on Blob{oid byteSize}}}}', { ...split(p.repo), at: `${p.ref}:${p.path}` })
  if (!r.object?.oid) throw new GitHubError(404, `${p.path.split('/').pop()} is not in ${refName(p.ref)}`)
  return { sha: r.object.oid, size: r.object.byteSize }
}

/** Resolves a companion's path beside the model; it must stay inside the repository. */
export function beside(model: string, rel: string): string {
  const out = model.split('/').slice(0, -1)
  for (const s of rel.replace(/\\/g, '/').split('/')) {
    if (s === '..') { if (!out.length) throw new Error('Outside the repository'); out.pop() } else if (s && s !== '.') out.push(s)
  }
  return out.join('/')
}

async function companion(p: Place, rel: string) {
  return real(p.repo, await bytes(`/repos/${p.repo}/contents/${part(beside(p.path, rel))}?ref=${encodeURIComponent(p.ref)}`, 'application/vnd.github.raw+json'))
}

// ---- History ----

interface Commit { oid: string; messageHeadline: string; messageBody: string; authoredDate: string; author: { name: string } | null; parents: { totalCount: number; nodes: { oid: string }[] }; file: { oid: string; size: number; type: string } | null }

const COMMITS = `query($owner:String!,$name:String!,$at:String!,$path:String!,$count:Int!,$after:String){repository(owner:$owner,name:$name){object(expression:$at){... on Commit{history(path:$path,first:$count,after:$after){pageInfo{hasNextPage endCursor} nodes{
  oid messageHeadline messageBody authoredDate author{name} parents(first:1){totalCount nodes{oid}} file(path:$path){oid size type}}}}}}}`

/** Commits reachable from `at` that changed this path, newest first, and whether that is all of them. */
async function commits(repo: string, at: string, path: string, limit: number): Promise<{ list: Commit[]; all: boolean }> {
  const list: Commit[] = []
  let after: string | null = null
  while (list.length < limit) {
    const r: any = await graph(COMMITS, { ...split(repo), at, path, count: Math.min(PAGE, limit - list.length), after })
    const h = r.object?.history
    if (!h) break
    list.push(...h.nodes)
    if (!h.pageInfo.hasNextPage) return { list, all: true }
    after = h.pageInfo.endCursor
  }
  return { list, all: false }
}

const ending = (p: string) => /\.[^./]*$/.exec(p)?.[0].toLowerCase() ?? ''
const file = (p: string) => p.split('/').pop()!

/** bracket.stl and bracket-v2.stl are versions of one model; part-1.stl and part-2.stl need not be. */
export function related(a: string, b: string): boolean {
  const [x, y] = [a, b].map((p) => file(p).replace(/\.[^.]*$/, '').toLowerCase()).sort((p, q) => p.length - q.length)
  return x.length > 2 && y.startsWith(x) && /^([\s._(-]|v?\d)/.test(y.slice(x.length))
}

/** The path a model had before the commit that added it here. GitHub doesn't say how alike the two are, so an unrelated name counts only when nothing else changed. */
async function renamedFrom(repo: string, c: Commit, path: string): Promise<string | null> {
  const parent = c.parents.nodes[0]?.oid
  if (!parent) return null
  for (let page = 1; page <= 3; page++) {
    const r = await json(`/repos/${repo}/commits/${c.oid}?per_page=${PAGE}&page=${page}`)
    const f = r.files?.find((x: any) => x.filename === path)
    if (f) {
      if (f.status !== 'renamed') return null
      const from: string = f.previous_filename
      if (ending(from) !== ending(path)) return null
      if (file(from) === file(path) || related(from, path)) return from
      return (await entry({ repo, ref: parent, path: from })).sha === c.file?.oid ? from : null
    }
    if ((r.files?.length ?? 0) < PAGE) return null
  }
  return null
}

async function tags(repo: string): Promise<Map<string, string[]>> {
  const r = await graph('query($owner:String!,$name:String!){repository(owner:$owner,name:$name){refs(refPrefix:"refs/tags/",last:100){nodes{name target{oid ... on Tag{target{oid}}}}}}}', split(repo))
  const out = new Map<string, string[]>()
  for (const t of r.refs?.nodes ?? []) { const at = t.target.target?.oid ?? t.target.oid; out.set(at, [...(out.get(at) ?? []), t.name]) }
  return out
}

async function history(address: string): Promise<History> {
  const { repo, ref, path } = placeOf(address)
  const at: Repo = { ok: true, root: PREFIX + repo, rel: path, branch: refName(ref), tracked: true, web: `https://github.com/${repo}` }
  const marks = await tags(repo).catch(() => new Map<string, string[]>())
  const revisions: Revision[] = []
  let from = ref, rel = path, seen = 0, more = false
  while (seen < HISTORY_LIMIT) {
    const { list, all } = await commits(repo, from, rel, HISTORY_LIMIT - seen)
    seen += list.length
    more = !all
    for (const c of list) {
      // Merges only repeat what their branches changed.
      if (!c.file || c.parents.totalCount > 1) continue
      revisions.push({ hash: c.oid, author: c.author?.name ?? '', date: c.authoredDate, subject: c.messageHeadline, body: c.messageBody, refs: marks.get(c.oid) ?? [], blob: c.file.oid, status: 'M', path: rel, from: null, size: c.file.size })
    }
    const first = list.at(-1)
    if (!all || !first?.file) break
    const before = await renamedFrom(repo, first, rel)
    const last = revisions.at(-1)
    if (last?.hash === first.oid) { last.status = before ? 'R' : 'A'; last.from = before }
    if (!before) break
    from = first.parents.nodes[0].oid; rel = before
  }
  return { repo: at, revisions, dirty: false, truncated: more }
}

// ---- Every model of a repository ----

/** The last list. Opening the next model of the same repository needs no new request. */
let listed: { root: string; models: Promise<RepoModels> } | null = null

function modelsAround(address: string): Promise<RepoModels> {
  const { repo, ref } = placeOf(address)
  const root = `${PREFIX}${repo}/${encodeURIComponent(ref)}`
  if (listed?.root === root) return listed.models
  const models = modelsIn(repo, ref).then(({ list, cut }) => ({ root, paths: list.map((m) => m.path), cut }))
  const mine = (listed = { root, models })
  models.catch(() => { if (listed === mine) listed = null })
  return models
}

// ---- The app's file calls, for addresses on GitHub ----

/** What the API says of one file. GraphQL needs a sign-in, and this does not. */
async function plainEntry(p: Place): Promise<{ sha: string; size: number }> {
  const f = await json(`/repos/${p.repo}/contents/${part(p.path)}?ref=${encodeURIComponent(p.ref)}`)
  return { sha: f.sha, size: f.size }
}
const signedOut = (e: unknown) => e instanceof GitHubError && e.status === 401

async function namesIn(p: Place, dir: string): Promise<string[]> {
  const t = await modelsAround(addressOf(p)), start = dir ? `${dir}/` : ''
  if (!t.cut) return t.paths.filter((x) => x.startsWith(start)).map((x) => x.slice(start.length)).filter((x) => !x.includes('/'))
  const r = await graph('query($owner:String!,$name:String!,$at:String!){repository(owner:$owner,name:$name){object(expression:$at){... on Tree{entries{name type}}}}}', { ...split(p.repo), at: `${p.ref}:${dir}` })
  return (r.object?.entries ?? []).filter((e: any) => e.type === 'blob' && MODEL.test(e.name)).map((e: any) => e.name)
}

export const remote = {
  async read(path: string): Promise<{ data: Uint8Array; mtime: number; size: number; id?: string }> {
    const p = placeOf(path), e = await entry(p).catch((why) => { if (signedOut(why)) return plainEntry(p); throw why })
    const data = await blob(p.repo, e.sha)
    return { data, mtime: 0, size: data.length, id: e.sha }
  },
  readSibling: (path: string, rel: string) => companion(placeOf(path), rel),
  async history(path: string): Promise<History> {
    try { return await history(path) } catch (e) {
      if (!signedOut(e)) throw e
      const { repo, ref, path: rel } = placeOf(path)
      return { repo: { ok: false, reason: 'signed-out', root: PREFIX + repo, rel, branch: refName(ref) }, revisions: [], dirty: false }
    }
  },
  models: modelsAround,
  /** On GitHub everything is committed. */
  changes: async () => null,
  blob: (root: string, sha: string) => blob(root.slice(PREFIX.length), sha),
  blobSibling: (root: string, rev: string, path: string, rel: string) => companion({ repo: root.slice(PREFIX.length), ref: rev, path }, rel),
  async folder(path: string): Promise<string[]> {
    const p = placeOf(path), dir = p.path.split('/').slice(0, -1).join('/')
    return (await namesIn(p, dir)).sort(byName).map((n) => addressOf({ ...p, path: dir ? `${dir}/${n}` : n }))
  },
}

export const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })
export const MODEL = /\.(stl|obj|glb|gltf|ply|3mf|fbx|dae|off|3ds|amf|wrl)$/i

// ---- Browsing ----

export interface RepoItem { name: string; description: string | null; branch: string; pushed: string; hidden: boolean }
export interface PullItem { number: number; title: string; author: string; state: 'open' | 'merged' | 'closed' | 'draft'; updated: string; head: string; base: string }
export interface ModelItem { path: string; size: number }
export interface ChangeItem { path: string; from: string; status: 'added' | 'removed' | 'changed' | 'renamed' }

const repoItem = (r: any): RepoItem => ({ name: r.full_name, description: r.description, branch: r.default_branch, pushed: r.pushed_at, hidden: r.private })

/** How many repositories it asks about at the same time. */
const AT_ONCE = 20

/** Whether GitHub answers this path for the sign-in there is. */
async function allows(path: string): Promise<boolean> {
  try { await json(path); return true } catch (e) {
    if (e instanceof GitHubError && [403, 404].includes(e.status)) return false
    throw e
  }
}
/**
 * Was the token made for this repository? GitHub does not tell, and lists every public one too. A private one can be
 * read only then. A public one always can, but who works on it is answered only to a token made for it.
 */
const madeFor = (r: RepoItem) => allows(`/repos/${r.name}/${r.hidden ? 'branches' : 'collaborators'}?per_page=1`)

/** The repositories of the person who signed in, the last changed first. For a token made for `chosen` ones, only those. */
export async function repositories(reach: Reach): Promise<RepoItem[]> {
  const all: RepoItem[] = []
  for (let page = 1; page <= 5; page++) {
    const l = await json(`/user/repos?sort=pushed&per_page=${PAGE}&page=${page}`)
    all.push(...l.map(repoItem))
    if (l.length < PAGE) break
  }
  if (reach === 'all') return all
  const out: RepoItem[] = []
  for (let i = 0; i < all.length; i += AT_ONCE) {
    const some = all.slice(i, i + AT_ONCE), ok = await Promise.all(some.map(madeFor))
    out.push(...some.filter((_, k) => ok[k]))
  }
  return out
}
export const repository = async (name: string) => repoItem(await json(`/repos/${name}`))

export async function branches(repo: string): Promise<string[]> {
  return (await json(`/repos/${repo}/branches?per_page=${PAGE}`)).map((b: any) => b.name)
}

export async function modelsIn(repo: string, ref: string): Promise<{ list: ModelItem[]; cut: boolean }> {
  const t = await json(`/repos/${repo}/git/trees/${encodeURIComponent(ref)}?recursive=1`)
  const list = t.tree.filter((e: any) => e.type === 'blob' && MODEL.test(e.path)).map((e: any) => ({ path: e.path, size: e.size ?? 0 }))
  return { list: list.sort((a: ModelItem, b: ModelItem) => byName(a.path, b.path)), cut: !!t.truncated }
}

export const pullItem = (p: any): PullItem => ({
  number: p.number, title: p.title, author: p.user?.login ?? '', updated: p.updated_at, head: p.head.sha, base: p.base.sha,
  state: p.merged_at ? 'merged' : p.state === 'closed' ? 'closed' : p.draft ? 'draft' : 'open',
})
export async function pulls(repo: string): Promise<PullItem[]> {
  return (await json(`/repos/${repo}/pulls?state=all&sort=updated&direction=desc&per_page=50`)).map(pullItem)
}
export const pull = async (repo: string, n: number) => pullItem(await json(`/repos/${repo}/pulls/${n}`))

/** The models that a pull request changes, and the commit it is compared with: where its branch left the base. */
export async function changesIn(repo: string, p: PullItem): Promise<{ list: ChangeItem[]; base: string }> {
  const base = json(`/repos/${repo}/compare/${p.base}...${p.head}?per_page=1`).then((c) => c.merge_base_commit.sha as string)
  const list: ChangeItem[] = []
  for (let page = 1; page <= 10; page++) {
    const l = await json(`/repos/${repo}/pulls/${p.number}/files?per_page=${PAGE}&page=${page}`)
    for (const f of l) {
      if (!MODEL.test(f.filename)) continue
      const status = ({ added: 'added', copied: 'added', removed: 'removed', renamed: 'renamed' } as const)[f.status as 'added'] ?? 'changed'
      list.push({ path: f.filename, from: f.previous_filename ?? f.filename, status })
    }
    if (l.length < PAGE) break
  }
  return { list, base: await base }
}

// ---- Releases and builds ----

export interface FileItem { source: string; name: string; size: number; /** GitHub has deleted it. */ gone?: boolean }
/** A release, or a run of a workflow, and the files it left. */
export interface Bundle { id: number; title: string; /** How a version from it is called. */ label: string; about: string; date: string; state: 'release' | 'passed' | 'failed'; files: FileItem[] }

/** Releases with a zip or a model, newest first. */
export async function releases(repo: string): Promise<Bundle[]> {
  const l = await json(`/repos/${repo}/releases?per_page=${PAGE}`)
  return l.map((r: any): Bundle => ({
    id: r.id, title: r.tag_name, label: r.tag_name, about: r.name && r.name !== r.tag_name ? r.name : '', date: r.published_at ?? r.created_at, state: 'release',
    files: r.assets.filter((a: any) => /\.zip$/i.test(a.name) || MODEL.test(a.name)).map((a: any) => ({ source: releaseFile(repo, a.id), name: a.name, size: a.size })),
  })).filter((b: Bundle) => b.files.length)
}

/** Runs of GitHub Actions that left files, newest first. */
export async function builds(repo: string): Promise<Bundle[]> {
  const [{ artifacts }, { workflow_runs: runs }] = await Promise.all([json(`/repos/${repo}/actions/artifacts?per_page=${PAGE}`), json(`/repos/${repo}/actions/runs?per_page=${PAGE}`)])
  const byRun = new Map<number, any[]>()
  for (const a of artifacts) { const id = a.workflow_run?.id ?? 0; byRun.set(id, [...(byRun.get(id) ?? []), a]) }
  return [...byRun].map(([id, l]): Bundle => {
    // An old run can be missing from the list of runs; its files still say where they come from.
    const run = runs.find((r: any) => r.id === id), at = l[0].workflow_run, sha = at?.head_sha?.slice(0, 7) ?? ''
    return {
      id, title: run ? `${run.name} #${run.run_number}` : `Build of ${sha}`, label: run ? `#${run.run_number}` : sha,
      about: [at?.head_branch, sha].filter(Boolean).join(', '), date: run?.run_started_at ?? l[0].created_at, state: run?.conclusion === 'failure' ? 'failed' : 'passed',
      files: l.map((a: any) => ({ source: buildFile(repo, a.id), name: `${a.name}.zip`, size: a.size_in_bytes, gone: a.expired })),
    }
  }).sort((a, b) => b.date.localeCompare(a.date))
}

export interface Link { repo: string; pull?: number; path?: string; ref?: string; /** The branch and the path as they stand in the link: where one ends only the list of branches tells. */ tail?: string }
/** What a pasted github.com address, or a typed "owner/name", points to. */
export function readLink(text: string): Link | null {
  const t = text.trim().replace(/^(https?:\/\/)?(www\.)?github\.com\//i, '').replace(/[?#].*$/, '')
  const m = /^([\w.-]+)\/([\w.-]+?)(?:\.git)?(?:\/(.*))?$/.exec(t)
  if (!m || /^\w+:/.test(t)) return null
  const repo = `${m[1]}/${m[2]}`, rest = m[3]?.replace(/\/$/, '') ?? ''
  const n = /^pull\/(\d+)/.exec(rest)
  if (n) return { repo, pull: +n[1] }
  const f = /^(?:blob|raw|tree)\/([^/]+)(?:\/(.+))?$/.exec(rest)
  if (f) return { repo, tail: decodeURIComponent(f[2] ? `${f[1]}/${f[2]}` : f[1]), ref: decodeURIComponent(f[1]), path: f[2] && MODEL.test(f[2]) ? decodeURIComponent(f[2]) : undefined }
  return rest ? null : { repo }
}

/** The same link with its branch and path told apart, for branches such as "feature/lid". */
export async function settle(l: Link): Promise<Link> {
  const { tail } = l
  if (!tail?.includes('/')) return l
  const ref = (await branches(l.repo)).filter((b) => tail === b || tail.startsWith(`${b}/`)).sort((a, b) => b.length - a.length)[0]
  if (!ref) return l
  const path = tail.slice(ref.length + 1)
  return { ...l, ref, path: MODEL.test(path) ? path : undefined }
}
