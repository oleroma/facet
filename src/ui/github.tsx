// The GitHub window: sign in, choose a repository, then open one of its models or what a pull request changes.
import { useEffect, useMemo, useState } from 'preact/hooks'
import type { ComponentChildren } from 'preact'
import { signal } from '@preact/signals'
import { ArrowLeft, Box, CircleAlert, FolderGit2, GitBranch, GitPullRequest, Lock, Search, X } from 'lucide-preact'
import { host } from '../host'
import * as gh from '../github'
import * as st from '../store'
import { ago, bytes } from './bits'

type Page = { at: 'repos' } | { at: 'repo'; repo: gh.RepoItem; tab: 'models' | 'pulls'; ref: string } | { at: 'pull'; repo: gh.RepoItem; pull: gh.PullItem }

/** Pages from the first to the one shown, or null while the window is closed. */
export const pages = signal<Page[] | null>(null)
const signedIn = signal<boolean | null>(null)
const TOKEN_PAGE = 'https://github.com/settings/personal-access-tokens/new?name=Facet&description=Lets+Facet+read+models+and+their+history&contents=read&pull_requests=read'

export async function openGitHub() {
  pages.value ??= [{ at: 'repos' }]
  signedIn.value = await host.githubSignedIn()
}
export const closeGitHub = () => { pages.value = null }
/** One page back, or closes the window from the first. */
export function back() { const l = pages.value!; pages.value = l.length > 1 ? l.slice(0, -1) : null }
// The window may have been closed while a page was loading.
const go = (p: Page) => { if (pages.value) pages.value = [...pages.value, p] }
const swap = (p: Page) => { if (pages.value) pages.value = [...pages.value.slice(0, -1), p] }

/** Runs `get` again whenever `key` changes. */
function useLoad<T>(key: string, get: () => Promise<T>): { data?: T; error?: string } {
  const [r, set] = useState<{ key: string; data?: T; error?: string }>({ key })
  useEffect(() => {
    let on = true
    get().then((data) => { if (on) set({ key, data }) }, (e) => {
      const why = gh.explain(e)
      if (why.status === 401) signedIn.value = false
      if (on) set({ key, error: why.message })
    })
    return () => { on = false }
  }, [key])
  return r.key === key ? r : {}
}

export function GitHubWindow() {
  const l = pages.value
  if (!l) return null
  const p = l.at(-1)!
  return (
    <div class="veil" onClick={(e) => { if (e.target === e.currentTarget) closeGitHub() }}>
      <section class="github" role="dialog" aria-modal="true" aria-label="GitHub">
        <div class="tabs">
          {l.length > 1 && <button class="ico" aria-label="Back" title="Back" onClick={back}><ArrowLeft size={16} /></button>}
          <b>{p.at === 'repos' ? 'GitHub' : p.at === 'repo' ? p.repo.name : `#${p.pull.number} ${p.pull.title}`}</b>
          {signedIn.value && p.at === 'repos' && <button class="other" onClick={async () => { await host.githubSignOut(); signedIn.value = false }}>Sign out</button>}
          <button class={`ico ${signedIn.value && p.at === 'repos' ? '' : 'end'}`} aria-label="Close" title="Close (Esc)" onClick={closeGitHub}><X size={16} /></button>
        </div>
        {signedIn.value === false ? <SignIn /> : signedIn.value && (p.at === 'repos' ? <Repos /> : p.at === 'repo' ? <Repo page={p} /> : <Pull page={p} />)}
      </section>
    </div>
  )
}

function SignIn() {
  const [token, setToken] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const enter = async (t?: string) => {
    setBusy(true); setError('')
    try { await host.githubSignIn(t); signedIn.value = true } catch (e) { setError(gh.explain(e).message) }
    setBusy(false)
  }
  return (
    <form class="signin" onSubmit={(e) => { e.preventDefault(); enter(token) }}>
      <p>Open models straight from your repositories, with their history, and see what a pull request changes. Facet only reads.</p>
      {!host.phone && <><button type="button" class="primary" disabled={busy} onClick={() => enter()}>Use git's sign-in</button><p class="or">or with a token</p></>}
      <ol>
        <li><button type="button" class="link" onClick={() => host.openUrl(TOKEN_PAGE)}>Make a token on GitHub</button>. Under Repository access, choose All repositories to include private ones.</li>
        <li>Paste it here.</li>
      </ol>
      <input type="password" autocomplete="off" aria-label="GitHub token" placeholder="github_pat_…" value={token} onInput={(e) => setToken(e.currentTarget.value)} />
      <button class={host.phone ? 'primary' : 'ghosty line'} disabled={busy || !token.trim()}>{busy ? 'Signing in' : 'Sign in'}</button>
      {error && <Problem text={error} />}
      <small>{host.phone ? 'The token is kept encrypted on this phone.' : 'The sign-in is kept encrypted on this computer.'}</small>
    </form>
  )
}

const Problem = ({ text }: { text: string }) => <p class="problem" role="alert"><CircleAlert size={16} />{text}</p>

/** A list that is loading, failed, empty or there. */
function Results<T>({ r, none, children }: { r: { data?: T[]; error?: string }; none: string; children: (x: T) => ComponentChildren }) {
  if (r.error) return <Problem text={r.error} />
  if (!r.data) return <div class="loading" role="status" aria-label="Loading"><i /><i /><i /><i /></div>
  return r.data.length ? <>{r.data.map(children)}</> : <p class="note">{none}</p>
}

const Find = ({ value, on, hint, go }: { value: string; on: (v: string) => void; hint: string; go?: () => void }) => (
  <form class="find" onSubmit={(e) => { e.preventDefault(); go?.() }}><Search size={15} /><input type="search" aria-label={hint} placeholder={hint} value={value} onInput={(e) => on(e.currentTarget.value)} /></form>
)
const holds = (text: string, find: string) => find.toLowerCase().split(/\s+/).every((w) => text.toLowerCase().includes(w))

const enterRepo = (r: gh.RepoItem) => go({ at: 'repo', repo: r, tab: 'models', ref: r.branch })

/** Follows a pasted address to the repository, pull request or model it names. */
async function follow(link: gh.Link) {
  try {
    const l = await gh.settle(link)
    if (l.path && l.ref) { openModel(gh.addressOf({ repo: l.repo, ref: l.ref, path: l.path })); return }
    const repo = await gh.repository(l.repo)
    if (l.pull) go({ at: 'pull', repo, pull: await gh.pull(l.repo, l.pull) })
    else go({ at: 'repo', repo, tab: 'models', ref: l.ref ?? repo.branch })
  } catch (e) { st.say(gh.explain(e).message, true) }
}

function Repos() {
  const [find, setFind] = useState('')
  const r = useLoad('repos', gh.repositories)
  const link = find.includes('/') ? gh.readLink(find) : null
  const shown = { ...r, data: link ? r.data?.filter((x) => holds(x.name, link.repo)) : r.data?.filter((x) => holds(`${x.name} ${x.description ?? ''}`, find)) }
  return (
    <>
      <Find value={find} on={setFind} hint="Find a repository, or paste a GitHub link" go={() => link && follow(link)} />
      <div class="list">
        {link && <button class="row" onClick={() => follow(link)}><FolderGit2 size={17} /><span><strong>Open {link.repo}</strong><small>{link.pull ? `Pull request #${link.pull}` : link.path ?? 'By its address'}</small></span></button>}
        {!(link && !shown.data?.length) && <Results r={shown} none={find ? 'No repository with that name.' : 'This sign-in can read no repositories yet.'}>
          {(x) => <button class="row" key={x.name} onClick={() => enterRepo(x)}><FolderGit2 size={17} /><span><strong>{x.name}{x.hidden && <Lock size={12} aria-label="Private" />}</strong><small>{x.description || `Changed ${ago(x.pushed)}`}</small></span></button>}
        </Results>}
      </div>
    </>
  )
}

function Repo({ page }: { page: Extract<Page, { at: 'repo' }> }) {
  const { repo, tab, ref } = page
  const [find, setFind] = useState('')
  const refs = useLoad(repo.name, () => gh.branches(repo.name))
  const all = useMemo(() => [...new Set([ref, repo.branch, ...(refs.data ?? [])])], [refs.data, ref])
  return (
    <>
      <div class="within">
        <div class="seg" role="tablist">
          <button role="tab" aria-selected={tab === 'models'} aria-checked={tab === 'models'} onClick={() => swap({ ...page, tab: 'models' })}>Models</button>
          <button role="tab" aria-selected={tab === 'pulls'} aria-checked={tab === 'pulls'} onClick={() => swap({ ...page, tab: 'pulls' })}>Pull requests</button>
        </div>
        {tab === 'models' && <label class="pick"><GitBranch size={14} /><select aria-label="Branch" value={ref} onChange={(e) => swap({ ...page, ref: e.currentTarget.value })}>{all.map((b) => <option value={b}>{b}</option>)}</select></label>}
      </div>
      <Find value={find} on={setFind} hint={tab === 'models' ? 'Find a model' : 'Find a pull request'} />
      <div class="list">{tab === 'models' ? <Models repo={repo.name} branch={ref} find={find} /> : <Pulls repo={repo} find={find} />}</div>
    </>
  )
}

function openModel(address: string) { closeGitHub(); st.openFile(address) }

function Models({ repo, branch, find }: { repo: string; branch: string; find: string }) {
  const r = useLoad(`${repo} ${branch}`, () => gh.modelsIn(repo, branch))
  const list = r.data?.list.filter((m) => holds(m.path, find))
  return (
    <>
      <Results r={{ error: r.error, data: list }} none={find ? 'No model with that name.' : 'This branch has no 3D models.'}>
        {(m) => {
          const address = gh.addressOf({ repo, ref: branch, path: m.path })
          return (
            <div class="row" key={m.path}>
              <button class="main" onClick={() => openModel(address)}><Box size={17} /><span><strong>{st.base(m.path)}</strong><small>{m.path.includes('/') ? `${m.path.slice(0, m.path.lastIndexOf('/'))}, ` : ''}{bytes(m.size)}</small></span></button>
              {st.model.value && <button class="ghosty line" title="Compare it with the open model" onClick={() => { closeGitHub(); st.compare(address) }}>Compare</button>}
            </div>
          )
        }}
      </Results>
      {r.data?.cut && <p class="note">This repository is too big to list completely. To open a model that is missing here, paste its GitHub link.</p>}
    </>
  )
}

const STATE = { open: 'Open', merged: 'Merged', closed: 'Closed', draft: 'Draft' }
function Pulls({ repo, find }: { repo: gh.RepoItem; find: string }) {
  const r = useLoad(repo.name + ' pulls', () => gh.pulls(repo.name))
  return (
    <Results r={{ ...r, data: r.data?.filter((p) => holds(`#${p.number} ${p.title} ${p.author}`, find)) }} none={find ? 'No pull request like that.' : 'No pull requests yet.'}>
      {(p) => <button class="row" key={p.number} onClick={() => go({ at: 'pull', repo, pull: p })}><GitPullRequest size={17} class={`pr-${p.state}`} /><span><strong>{p.title}</strong><small>#{p.number} by {p.author}, {STATE[p.state].toLowerCase()}, {ago(p.updated)}</small></span></button>}
    </Results>
  )
}

const KIND = { added: 'New model', removed: 'Removed', changed: 'Changed', renamed: 'Renamed' }
/** Shows one model of a pull request: new against old, or the only side there is. */
async function review(repo: string, p: gh.PullItem, base: string, c: gh.ChangeItem) {
  gh.nameRef(p.head, `#${p.number}`); gh.nameRef(base, `Before #${p.number}`)
  const next = gh.addressOf({ repo, ref: p.head, path: c.path }), old = gh.addressOf({ repo, ref: base, path: c.from })
  closeGitHub()
  if (c.status === 'removed') { await st.openFile(old); return }
  await st.openFile(next)
  if (c.status !== 'added' && st.file.value === next) st.compare(old)
}

function Pull({ page }: { page: Extract<Page, { at: 'pull' }> }) {
  const { repo, pull } = page
  const r = useLoad(`${repo.name} ${pull.head}`, () => gh.changesIn(repo.name, pull))
  return (
    <>
      <div class="within"><small>{STATE[pull.state]}, by {pull.author}, {ago(pull.updated)}</small><button class="ghosty line" onClick={() => host.openUrl(`https://github.com/${repo.name}/pull/${pull.number}`)}>View on GitHub</button></div>
      <div class="list">
        <Results r={{ error: r.error, data: r.data?.list }} none="This pull request changes no 3D models.">
          {(c) => <button class="row" key={c.path} onClick={() => review(repo.name, pull, r.data!.base, c)}><Box size={17} /><span><strong>{st.base(c.path)}</strong><small>{KIND[c.status]}{c.status === 'renamed' ? ` from ${c.from}` : c.path.includes('/') ? ` in ${c.path.slice(0, c.path.lastIndexOf('/'))}` : ''}</small></span></button>}
        </Results>
      </div>
    </>
  )
}
