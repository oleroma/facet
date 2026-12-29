// GitHub sign-in and the repositories that were added: the window that adds one, and the list to choose from.
import { useEffect, useState } from 'preact/hooks'
import type { ComponentChildren } from 'preact'
import { signal } from '@preact/signals'
import { ArrowLeft, Check, CircleAlert, FolderGit2, FolderOpen, LogOut, Plus, X } from 'lucide-preact'
import { host } from '../host'
import * as gh from '../github'
import * as st from '../store'
import { shelf } from '../shelf'
import { openPull } from './bundles'

type Page = { at: 'list' } | { at: 'add'; repo: string; /** The sign-in there is does not reach far enough. */ token: boolean }

/** Pages from the first to the one shown, or null while the window is closed. */
export const pages = signal<Page[] | null>(null)
export const signedIn = signal<boolean | null>(null)
/** Counts sign-ins, because what an earlier one could not read may be there now. */
export const signIns = signal(0)
export const askSignedIn = async () => { signedIn.value = await host.githubSignedIn() }

export function openGitHub() {
  pages.value = [shelf.value.length ? { at: 'list' } : { at: 'add', repo: '', token: false }]
  askSignedIn()
}
/** Opens the page that adds a repository. With `token`, it asks for a token even when there is one. */
export function addRepository(repo = '', token = false) {
  pages.value = [{ at: 'add', repo, token }]
  askSignedIn()
}
export const closeGitHub = () => { pages.value = null }
/** One page back, or closes the window from the first. */
export function back() { const l = pages.value!; pages.value = l.length > 1 ? l.slice(0, -1) : null }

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

export function GitHubWindow() {
  const l = pages.value
  if (!l) return null
  const p = l.at(-1)!
  return (
    <div class="veil" onClick={(e) => { if (e.target === e.currentTarget) closeGitHub() }}>
      <section class="github" role="dialog" aria-modal="true" aria-label="GitHub">
        <div class="tabs">
          {(l.length > 1 || host.phone) && <button class="ico" aria-label="Back" title="Back" onClick={back}><ArrowLeft size={16} /></button>}
          <b>{p.at === 'list' ? 'GitHub' : 'Add a repository'}</b>
          {!host.phone && <button class="ico end" aria-label="Close" title="Close (Esc)" onClick={closeGitHub}><X size={16} /></button>}
        </div>
        {p.at === 'list' ? <div class="list"><Repositories chosen={closeGitHub} add={() => { pages.value = [...l, { at: 'add', repo: '', token: false }] }} /></div> : <Add page={p} />}
      </section>
    </div>
  )
}

/** The repositories that were added, with what else can be opened. */
export function Repositories({ chosen, add, pick }: { chosen: () => void; add: () => void; /** Opens a file from this device. */ pick?: () => void }) {
  useEffect(() => { askSignedIn() }, [])
  const here = st.slug.value
  return (
    <>
      {shelf.value.map((x) => {
        const on = x.name === here
        return (
          <div class={`row ${on ? 'on' : ''}`} key={x.name}>
            <button class="main" onClick={() => { chosen(); if (!on) st.openRepo(x.name) }}><FolderGit2 size={18} /><span><strong>{x.name.split('/')[1]}</strong><small>{x.name}{on && ', open now'}</small></span></button>
            {on ? <Check size={18} aria-label="Open now" /> : <button class="ico" aria-label={`Remove ${x.name} from this list`} title="Remove from this list" onClick={() => st.forgetRepo(x.name)}><X size={16} /></button>}
          </div>
        )
      })}
      {shelf.value.length > 0 && <hr />}
      <button class="row" onClick={add}><Plus size={18} /><span><strong>Add a repository</strong></span></button>
      {pick && <button class="row" onClick={pick}><FolderOpen size={18} /><span><strong>Open a file or zip</strong><small>From this {host.phone ? 'phone' : 'computer'}</small></span></button>}
      {signedIn.value && <button class="row" onClick={async () => { await host.githubSignOut(); signedIn.value = false }}><LogOut size={18} /><span><strong>Sign out of GitHub</strong></span></button>}
    </>
  )
}

/** The page on GitHub that makes a token which only reads, with everything but the repository filled in. */
const tokenPage = (owner: string) => `https://github.com/settings/personal-access-tokens/new?name=Facet&description=Lets+Facet+read+models+and+their+history&contents=read&pull_requests=read&actions=read${owner ? `&target_name=${encodeURIComponent(owner)}` : ''}`

/** Opens what a pasted address names: a repository, a branch, a model or a pull request. */
async function follow(link: gh.Link): Promise<void> {
  const l = await gh.settle(link)
  const { name } = await gh.repository(l.repo), pull = l.pull ? await gh.pull(name, l.pull) : null
  closeGitHub()
  st.tab.value = pull ? 'pulls' : 'files'
  if (pull) openPull(pull)
  await st.openRepo(name, { ref: l.ref, path: l.path })
}

function Add({ page }: { page: Extract<Page, { at: 'add' }> }) {
  const [text, setText] = useState(page.repo), [token, setToken] = useState('')
  const [wantsToken, setWantsToken] = useState(page.token)
  const [error, setError] = useState(''), [busy, setBusy] = useState(false)
  const link = gh.readLink(text)
  const run = async (signIn?: () => Promise<void>) => {
    if (!link) return
    setBusy(true); setError('')
    try {
      if (signIn) { await signIn(); signedIn.value = true; signIns.value++; setToken('') }
      await follow(link)
    } catch (e) {
      const why = gh.explain(e)
      if (why.status === 401) signedIn.value = false
      if ([401, 403, 404].includes(why.status)) setWantsToken(true)
      setError(why.status === 404 ? `GitHub cannot find ${link.repo}, or keeps it from this sign-in. If it is private, use a token that can read it.` : why.message)
      setBusy(false)
    }
  }
  const asks = wantsToken || signedIn.value === false
  return (
    <form class="signin" onSubmit={(e) => { e.preventDefault(); run(token.trim() ? () => host.githubSignIn(token) : undefined) }}>
      <label for="repository">Repository</label>
      <input id="repository" type="text" autocomplete="off" autocapitalize="off" spellcheck={false} placeholder="owner/name" value={text} onInput={(e) => setText(e.currentTarget.value)} />
      <p>Type owner/name, or paste its GitHub link. Facet opens it now and every time you start the app.</p>
      {asks && <>
        <hr />
        <label for="token">Token, for private repositories, history and builds</label>
        <ol>
          <li><button type="button" class="link" onClick={() => host.openUrl(tokenPage(link?.repo.split('/')[0] ?? ''))}>Make a token on GitHub</button>. Under Repository access choose <b>Only select repositories</b>, and pick this one.</li>
          <li>Paste it here.</li>
        </ol>
        <input id="token" type="password" autocomplete="off" placeholder="github_pat_…" value={token} onInput={(e) => setToken(e.currentTarget.value)} />
        <small>Facet only reads. The token is kept encrypted on this {host.phone ? 'phone' : 'computer'}.</small>
      </>}
      {error && <Problem text={error} />}
      <button class="primary" disabled={busy || !link}>{busy ? 'Adding' : 'Add'}</button>
      {asks && !host.phone && <button type="button" class="ghosty line" disabled={busy || !link} onClick={() => run(() => host.githubSignIn())}>Add with git's sign-in</button>}
    </form>
  )
}
