// GitHub: signing in, the repositories to choose from, and the window that opens a link.
import { useEffect, useRef, useState } from 'preact/hooks'
import type { ComponentChildren } from 'preact'
import { signal } from '@preact/signals'
import { Check, CircleAlert, FolderGit2, FolderOpen, KeyRound, Link2, X } from 'lucide-preact'
import { host, type Reach } from '../host'
import * as gh from '../github'
import * as st from '../store'
import { shelf } from '../shelf'
import { holds } from '../tree'
import { Find } from './bits'
import { openPull } from './bundles'

/** Whether the window that opens a link is there. */
export const linking = signal(false)
export const openLink = () => { linking.value = true }
export const closeLink = () => { linking.value = false }
/** Whether the panel on the left shows the repositories to choose from. */
export const browsing = signal(false)
/** What the sign-in reaches, false without one, or null until that is known. */
export const signedIn = signal<Reach | false | null>(null)
/** Counts sign-ins, because what an earlier one could not read may be there now. */
export const signIns = signal(0)

/** The repositories that the sign-in is for. */
export const mine = signal<{ list?: gh.RepoItem[]; error?: string }>({})
let asking = 0
/** Asks which repositories there are, unless that is known. */
export async function askMine(): Promise<gh.RepoItem[]> {
  if (mine.value.list) return mine.value.list
  const my = ++asking
  try {
    const reach = await host.githubSignedIn()
    if (my !== asking) return []
    signedIn.value = reach
    if (!reach) return []
    mine.value = {}
    const list = await gh.repositories(reach)
    if (my === asking) mine.value = { list }
    return my === asking ? list : []
  } catch (e) {
    if (my !== asking) return []
    const why = gh.explain(e)
    if (why.status === 401) signedIn.value = false
    mine.value = { error: why.message }
    return []
  }
}
const forgetMine = () => { asking++; mine.value = {} }

/** At the start: the repository that was open last, or the only one that the sign-in is for. */
export async function start() {
  st.viewer.showEmpty()
  st.goHome()
  if (st.SMALL.matches && !shelf.value.length) st.showPanel('tree')
  const list = await askMine()
  if (!shelf.value.length && list.length === 1) st.goHome(list[0].name)
}

/** The repository that a token is asked for, or none for any. */
const tokenFor = signal('')
/** Counts the times a token was asked for, to put the keyboard in its field each time. */
const asked = signal(0)
/** Opens the settings where a token goes, to read this repository with it. */
export function askToken(repo = '') { tokenFor.value = repo; asked.value++; closeLink(); st.showPanel('view') }

/** Runs `get` again whenever `key` changes. */
export function useLoad<T>(key: string, get: () => Promise<T>): { data?: T; error?: string } {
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

export const Problem = ({ text }: { text: string }) => <p class="problem" role="alert"><CircleAlert size={16} />{text}</p>

/** A list that is loading, failed, empty or there. */
export function Results<T>({ r, none, children }: { r: { data?: T[]; error?: string }; none: string; children: (x: T) => ComponentChildren }) {
  if (r.error) return <Problem text={r.error} />
  if (!r.data) return <Loading />
  return r.data.length ? <>{r.data.map(children)}</> : <p class="note">{none}</p>
}
export const Loading = () => <div class="loading" role="status" aria-label="Loading"><i /><i /><i /><i /></div>

export function LinkWindow() {
  if (!linking.value) return null
  return (
    <div class="veil" onClick={(e) => { if (e.target === e.currentTarget) closeLink() }}>
      <section class="github" role="dialog" aria-modal="true" aria-label="Open a repository">
        <div class="tabs"><b>Open a repository</b><button class="ico end" aria-label="Close" title="Close (Esc)" onClick={closeLink}><X size={16} /></button></div>
        <Link />
      </section>
    </div>
  )
}

/** A list longer than this can be searched. */
const FEW = 8
const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()

/** The repositories of the sign-in and those that were opened before, with what else can be opened. */
export function Repositories({ chosen, pick }: { chosen: () => void; /** Opens a file from this device. */ pick: () => void }) {
  const [find, setFind] = useState('')
  useEffect(() => { askMine() }, [])
  const here = st.slug.value, { list, error } = mine.value
  const own = (name: string) => !!list?.some((x) => sameName(x.name, name))
  const names = [...shelf.value.map((x) => x.name), ...(list ?? []).map((x) => x.name).filter((n) => !shelf.value.some((x) => sameName(x.name, n)))]
  return (
    <>
      {names.length > FEW && <Find value={find} on={setFind} hint="Find a repository" />}
      {names.filter((n) => holds(n, find.trim())).map((name) => {
        const on = !!here && sameName(name, here)
        return (
          <div class={`row ${on ? 'on' : ''}`} key={name}>
            <button class="main" onClick={() => { chosen(); if (!on) st.openRepo(name) }}><FolderGit2 size={18} /><span><strong>{name.split('/')[1]}</strong><small>{name}{on && ', open now'}</small></span></button>
            {on ? <Check size={18} aria-label="Open now" /> : list && !own(name) && <button class="ico" aria-label={`Remove ${name} from this list`} title="Remove from this list" onClick={() => st.forgetRepo(name)}><X size={16} /></button>}
          </div>
        )
      })}
      {signedIn.value && !list && (error ? <><Problem text={error} /><p class="note"><button class="ghosty line" onClick={askMine}>Try again</button></p></> : <Loading />)}
      {signedIn.value === 'chosen' && list && !list.length && <p class="note">Your token is not for any repository. Make one on GitHub that is.</p>}
      {(names.length > 0 || signedIn.value) && <hr />}
      {signedIn.value === false && <button class="row" onClick={() => askToken()}><KeyRound size={18} /><span><strong>Sign in to GitHub</strong><small>To see your own repositories</small></span></button>}
      <button class="row" onClick={openLink}><Link2 size={18} /><span><strong>Open a repository by link</strong><small>Any public one</small></span></button>
      <button class="row" onClick={pick}><FolderOpen size={18} /><span><strong>Open a file or zip</strong><small>From this {host.phone ? 'phone' : 'computer'}</small></span></button>
    </>
  )
}

/** The page on GitHub that makes a token which only reads, with everything but the repositories filled in. */
const tokenPage = (owner: string) => `https://github.com/settings/personal-access-tokens/new?name=Facet&description=Lets+Facet+read+models+and+their+history&contents=read&pull_requests=read&actions=read${owner ? `&target_name=${encodeURIComponent(owner)}` : ''}`

/** Opens what a pasted address names: a repository, a branch, a model or a pull request. */
async function follow(link: gh.Link): Promise<void> {
  const l = await gh.settle(link)
  const { name } = await gh.repository(l.repo), pull = l.pull ? await gh.pull(name, l.pull) : null
  closeLink()
  browsing.value = false
  st.tab.value = pull ? 'pulls' : 'files'
  if (pull) openPull(pull)
  await st.openRepo(name, { ref: l.ref, path: l.path })
}

/** What a form is doing, and what went wrong. */
function useTask() {
  const [error, setError] = useState(''), [busy, setBusy] = useState(false)
  const run = async (task: () => Promise<void>, explain = (e: gh.GitHubError) => e.message) => {
    setBusy(true); setError('')
    try { await task() } catch (e) {
      const why = gh.explain(e)
      if (why.status === 401) signedIn.value = false
      setError(explain(why))
    }
    setBusy(false)
  }
  return { error, busy, run }
}

function Link() {
  const [text, setText] = useState(''), link = gh.readLink(text), { error, busy, run } = useTask()
  return (
    <form class="signin" onSubmit={(e) => {
      e.preventDefault()
      if (link) run(() => follow(link), (why) => (why.status === 404 ? `GitHub cannot find ${link.repo}. If it is private, sign in with a token made for it.` : why.message))
    }}>
      <label for="repository">Name or link</label>
      <input id="repository" type="text" autocomplete="off" autocapitalize="off" spellcheck={false} placeholder="owner/name" value={text} onInput={(e) => setText(e.currentTarget.value)} />
      <p>Links to a model, a branch or a pull request work too.</p>
      {error && <Problem text={error} />}
      <button class="primary" disabled={busy || !link}>{busy ? 'Opening' : 'Open'}</button>
      {error && link && <button type="button" class="ghosty line" onClick={() => askToken(link.repo)}>Use a token for it</button>}
    </form>
  )
}

/** Opens the repository the sign-in was asked for, or the only one it is for, or shows those there are. */
async function afterSignIn(repo: string) {
  signIns.value++
  tokenFor.value = ''
  forgetMine()
  if (st.SMALL.matches) st.panel.value = { ...st.panel.value, view: false }
  if (repo) { askMine(); return follow({ repo }) }
  const list = await askMine()
  if (list.length === 1) return follow({ repo: list[0].name })
  browsing.value = true
  st.showPanel('tree')
}

/** The part of the settings that signs in to GitHub and out of it. */
export function Account() {
  useEffect(() => { askMine() }, [])
  if (!signedIn.value || tokenFor.value) return <SignIn repo={tokenFor.value} />
  return (
    <>
      <p class="about">Signed in. Your repositories are in the panel on the left.</p>
      <button class="ghosty wide" onClick={async () => { await host.githubSignOut(); signedIn.value = false; forgetMine() }}>Sign out, or use another token</button>
    </>
  )
}

function SignIn({ repo }: { repo: string }) {
  const [token, setToken] = useState(''), { error, busy, run } = useTask(), field = useRef<HTMLInputElement>(null)
  useEffect(() => { if (asked.value) field.current!.focus() }, [asked.value])
  const signIn = (t?: string) => run(async () => { await host.githubSignIn(t); await afterSignIn(repo) })
  return (
    <form class="token" onSubmit={(e) => { e.preventDefault(); signIn(token) }}>
      <p class="about"><button type="button" class="link" onClick={() => host.openUrl(tokenPage(repo.split('/')[0]))}>Make a token on GitHub</button>. Under Repository access choose <b>Only select repositories</b> and pick {repo ? <b>{repo}</b> : 'those you want to see here'}. Then paste it:</p>
      <input ref={field} type="password" aria-label="GitHub token" autocomplete="off" placeholder="github_pat_…" value={token} onInput={(e) => setToken(e.currentTarget.value)} />
      {error && <Problem text={error} />}
      <button class="ghosty wide" disabled={busy || !token.trim()}>{busy ? 'Signing in' : 'Sign in'}</button>
      {!host.phone && <button type="button" class="ghosty wide" disabled={busy} onClick={() => signIn()}>Use git's sign-in</button>}
      <p class="about">Facet only reads. The token is kept encrypted on this {host.phone ? 'phone' : 'computer'}.</p>
    </form>
  )
}
