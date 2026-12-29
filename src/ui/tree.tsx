// The panel on the left: a repository's models in their folders, its pull requests, releases and builds, or what is in a zip.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks'
import { signal } from '@preact/signals'
import { ChevronDown, FileArchive, FolderGit2, GitBranch, ImageDown } from 'lucide-preact'
import * as st from '../store'
import { advance, stopAdvance, type Advance } from '../thumbs'
import * as gh from '../github'
import { inZip } from '../archive'
import { isLocal } from '../files'
import { Find, int } from './bits'
import { addressIn, findModels, folderTree, holdsPath, modelsIn, repoName } from '../tree'
import { Bundles, Pulls } from './bundles'
import { addRepository, Loading, Problem, Repositories, signIns, useLoad } from './github'
import { chosen, Models, openModel } from './models'

/** A search shows this many models at most, so that typing stays quick in a repository of any size. */
const MOST_FOUND = 200
const TABS: [st.Tab, string, string][] = [['files', 'Files', 'Find a model'], ['pulls', 'Pulls', 'Find a pull request'], ['releases', 'Releases', 'Find in releases'], ['builds', 'Builds', 'Find in builds']]

/** What is searched for, and in which list. */
const search = signal({ where: '', text: '' })
/** The search field while the panel shows, and whether to go to it as soon as it does. */
const field: { current: HTMLInputElement | null } = { current: null }
let finding = false

/** Moves the keyboard to the search. At once if it can, or the first letters typed would act as shortcuts. */
export function goFind() {
  choosing.value = false
  finding = !field.current
  field.current?.focus()
  field.current?.select()
}

/** Whether the panel shows the repositories to choose from. */
export const choosing = signal(false)

export function TreePanel({ pick }: { pick: () => void }) {
  const t = st.tree.value, way = st.opening.value
  // Without anything to show in it, the panel is the place to choose something.
  const choose = choosing.value || (!t && !way)
  const done = () => { choosing.value = false }
  const name = way?.name ?? (t ? repoName(t.root) : 'Repositories'), zip = !way && !!t && inZip(t.root)
  return (
    <aside class="tree" aria-label={zip ? 'Models in this zip' : 'Models in this repository'}>
      <div class="who">
        <button class={`name ${choose ? 'on' : ''}`} aria-expanded={choose} title={t && !way ? `${t.root}\nChoose another repository` : undefined} onClick={() => { choosing.value = !choose }}>{zip ? <FileArchive size={16} /> : <FolderGit2 size={16} />}<b>{name}</b><ChevronDown size={14} /></button>
        {!choose && t && !way && <Beside root={t.root} count={t.paths.length} />}
      </div>
      {choose ? <div class="list"><Repositories chosen={done} add={() => { done(); addRepository() }} pick={() => { done(); pick() }} /></div>
        : way ? <div class="list">{way.error ? <><Problem text={way.error} /><p class="note"><button class="ghosty line" onClick={way.again}>Try again</button><button class="ghosty line" onClick={() => addRepository(way.repo ?? '', true)}>Use another token</button></p></> : <Loading />}</div>
        : <Shown key={`${t!.root} ${signIns.value}`} />}
    </aside>
  )
}

/** Beside the name: the branch on GitHub, or how many models there are and the button that draws their previews. */
function Beside({ root, count }: { root: string; count: number }) {
  if (gh.onGitHub(root) && st.tab.value === 'files') return <Branch root={root} />
  if (!isLocal(root)) return null
  const running = advance.value?.root === root && advance.value.state === 'running'
  return (
    <><small>{int(count)}</small>
      {!running && <button class="ico end" aria-label="Render all previews" title="Render the previews of every version in this repository now, so that they show at once later" onClick={() => st.prepareRepo()}><ImageDown size={16} /></button>}</>
  )
}

function Branch({ root }: { root: string }) {
  const { repo, ref } = gh.placeOf(root)
  const r = useLoad(repo, () => gh.branches(repo))
  return <label class="branch"><GitBranch size={13} /><span>{gh.refName(ref)}</span><ChevronDown size={13} /><select aria-label="Branch" value={ref} onChange={(e) => st.openRepo(repo, { ref: e.currentTarget.value })}>{[...new Set([ref, ...(r.data ?? [])])].map((b) => <option value={b}>{gh.refName(b)}</option>)}</select></label>
}

/** The lists of what is in the panel. */
function Shown() {
  const { root } = st.tree.value!, repo = st.slug.value
  const tab = repo ? st.tab.value : 'files', where = `${tab} ${root}`
  const text = search.value.where === where ? search.value.text : ''
  const find = (x: string) => { search.value = { where, text: x } }
  const hint = TABS.find(([k]) => k === tab)![2]
  useLayoutEffect(() => { if (finding) goFind() }, [])
  return (
    <>
      {repo && <div class="seg" role="tablist">{TABS.map(([k, n]) => <button role="tab" aria-selected={tab === k} aria-checked={tab === k} onClick={() => { st.tab.value = k }}>{n}</button>)}</div>}
      {tab === 'files' ? <Files text={text} find={find} hint={hint} /> : (
        <>
          <Find value={text} on={find} hint={hint} field={field} onKeyDown={(e) => { if (e.key !== 'Escape') return; e.preventDefault(); if (text) find(''); else field.current!.blur() }} />
          <div class="list">{tab === 'pulls' ? <Pulls repo={repo!} find={text.trim()} /> : <Bundles key={tab} repo={repo!} kind={tab} find={text.trim()} />}</div>
        </>
      )}
    </>
  )
}

function Files({ text, find, hint }: { text: string; find: (t: string) => void; hint: string }) {
  const { root, paths, cut } = st.tree.value!
  const at = st.treeAt.value ?? ''
  const list = useRef<HTMLDivElement>(null)
  const searching = !!text.trim()
  const found = useMemo(() => (searching ? findModels(paths, text.trim()) : paths), [paths, text])
  const some = useMemo(() => (searching ? found.slice(0, MOST_FOUND) : found), [found])
  const order = useMemo(() => (searching ? modelsIn(folderTree(some)) : []), [some])
  /** The found model that Enter opens. */
  const [mark, setMark] = useState(0)
  const marked = order[Math.min(mark, order.length - 1)]
  const type = (t: string) => { find(t); setMark(0) }
  // A model opened from elsewhere must not stay hidden in a closed folder.
  useEffect(() => { chosen.value = { ...chosen.value, [root]: Object.fromEntries(Object.entries(chosen.value[root] ?? {}).filter(([f, open]) => open || !holdsPath(f, at))) } }, [root, at])
  useEffect(() => { list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' }) }, [root, at, searching])
  useEffect(() => { list.current?.querySelector('.marked')?.scrollIntoView({ block: 'nearest' }) }, [marked])
  const move = (d: number) => setMark(Math.max(0, Math.min(order.length - 1, order.indexOf(marked) + d)))
  const typed = (e: KeyboardEvent) => {
    const act: Record<string, () => void> = { ArrowDown: () => move(1), ArrowUp: () => move(-1), Escape: () => (text ? type('') : field.current!.blur()) }
    if (act[e.key]) { e.preventDefault(); act[e.key]() }
  }
  const job = advance.value?.root === root ? advance.value : null
  return (
    <>
      {job && <Ahead job={job} />}
      {/* Enter gives the keyboard back to the picture, whose keys are single letters. */}
      <Find value={text} on={type} hint={hint} title="Find a model by its name or folder (Ctrl+F)" field={field} onKeyDown={typed} go={() => { if (marked) { openModel(addressIn(root, marked)); field.current!.blur() } }} />
      <div class="list" ref={list}>
        {/* A new search opens the folders that were closed in the last one. */}
        <Models key={text} root={root} paths={some} openAll={searching} marked={marked} at={at || undefined} />
        {searching && found.length > 0 && <p class="tally">{int(found.length)} of {int(paths.length)}</p>}
        {searching && !found.length && <p class="note">No model with that name.</p>}
        {!searching && !paths.length && <p class="note">This branch has no 3D models.</p>}
        {searching && found.length > MOST_FOUND && <p class="note">Showing the first {MOST_FOUND}. Type more to narrow it down.</p>}
        {cut && <p class="note">This repository is too big for GitHub to list completely.</p>}
      </div>
    </>
  )
}
/** How far the previews of the whole repository are. */
function Ahead({ job }: { job: Advance }) {
  const { state, models, of, done, total, left } = job
  // Until every history is read, the number of versions is a guess that only grows.
  const share = of ? (models / of) * (total ? done / total : models === of ? 1 : 0) : 1
  const text = state === 'done' ? (total ? `${int(done - left)} ${done - left === 1 ? 'preview is' : 'previews are'} ready` : 'No versions to render') : state === 'stopped' ? `Stopped at ${int(done)} of ${int(total)}` : `Rendering previews, ${int(done)} of ${int(total)}${models < of ? '+' : ''}`
  return (
    <div class="ahead" role="status">
      <span title={left ? 'These versions are too large, cannot be read, or are not on this computer' : undefined}>{text}{left > 0 && `, ${int(left)} left out`}</span>
      <button onClick={() => (state === 'running' ? stopAdvance() : state === 'stopped' ? st.prepareRepo() : (advance.value = null))}>{state === 'running' ? 'Stop' : state === 'stopped' ? 'Continue' : 'Hide'}</button>
      {state !== 'done' && <i style={{ '--p': share }} />}
    </div>
  )
}
