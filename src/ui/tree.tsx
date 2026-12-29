// The panel on the left: the models of the open file's repository, in their folders.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks'
import { signal } from '@preact/signals'
import { Box, ChevronRight, Folder as FolderIcon, ImageDown } from 'lucide-preact'
import * as st from '../store'
import { advance, stopAdvance, type Advance } from '../thumbs'
import { onGitHub } from '../github'
import { Find, int } from './bits'
import { addressIn, findModels, folderTree, holdsPath, modelsIn, nameOf, repoName, type Folder } from '../tree'

/** A repository with up to this many models starts with every folder open; a bigger one shows only the way to the open file. */
const OPEN_ALL = 200
/** A search shows this many models at most, so that typing stays quick in a repository of any size. */
const MOST_FOUND = 200

const CHANGE = { new: 'Not committed yet', changed: 'Changed since the last commit' }

/** The folders that were opened or closed by hand, in the repository at `root`. */
const chosen = signal<{ root: string; open: Record<string, boolean> }>({ root: '', open: {} })

/** What is searched for, in the repository at `root`. */
const search = signal({ root: '', text: '' })
/** The search field while the panel shows, and whether to go to it as soon as it does. */
const field: { current: HTMLInputElement | null } = { current: null }
let finding = false

/** Moves the keyboard to the search. At once if it can, or the first letters typed would act as shortcuts. */
export function goFind() {
  finding = !field.current
  field.current?.focus()
  field.current?.select()
}

export function TreePanel() {
  const { root, paths, cut } = st.tree.value!
  const at = st.treeAt.value ?? ''
  const changes = st.changes.value?.root === root ? st.changes.value.files : {}
  const list = useRef<HTMLDivElement>(null)
  const text = search.value.root === root ? search.value.text : '', searching = !!text.trim()
  const found = useMemo(() => (searching ? findModels(paths, text.trim()) : paths), [paths, text])
  const all = useMemo(() => folderTree(searching ? found.slice(0, MOST_FOUND) : found), [found])
  const order = useMemo(() => (searching ? modelsIn(all) : []), [all])
  /** The found model that Enter opens. */
  const [mark, setMark] = useState(0)
  const marked = order[Math.min(mark, order.length - 1)]
  /** Folders closed by hand among the found ones. A new search opens them all. */
  const [shut, setShut] = useState<string[]>([])
  const find = (t: string) => { search.value = { root, text: t }; setMark(0); setShut([]) }
  const byHand = chosen.value.root === root ? chosen.value.open : {}
  const isOpen = (f: Folder) => (searching ? !shut.includes(f.path) : byHand[f.path] ?? (paths.length <= OPEN_ALL || holdsPath(f.path, at)))
  const fold = (f: Folder) => {
    if (searching) setShut(isOpen(f) ? [...shut, f.path] : shut.filter((x) => x !== f.path))
    else chosen.value = { root, open: { ...byHand, [f.path]: !isOpen(f) } }
  }
  // A model opened from elsewhere must not stay hidden in a closed folder.
  useEffect(() => { chosen.value = { root, open: Object.fromEntries(Object.entries(byHand).filter(([f, open]) => open || !holdsPath(f, at))) } }, [root, at])
  useEffect(() => { list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' }) }, [root, at, searching])
  useEffect(() => { list.current?.querySelector('.marked')?.scrollIntoView({ block: 'nearest' }) }, [marked])
  useLayoutEffect(() => { if (finding) goFind() }, [])
  const open = (p: string) => { if (p !== at) st.openFile(addressIn(root, p)) }
  const move = (d: number) => { setShut([]); setMark(Math.max(0, Math.min(order.length - 1, order.indexOf(marked) + d))) }
  const typed = (e: KeyboardEvent) => {
    const act: Record<string, () => void> = { ArrowDown: () => move(1), ArrowUp: () => move(-1), Escape: () => (text ? find('') : field.current!.blur()) }
    if (act[e.key]) { e.preventDefault(); act[e.key]() }
  }

  const job = advance.value?.root === root ? advance.value : null, running = job?.state === 'running'

  const inside = (f: Folder, depth: number) => (
    <ul>
      {f.folders.map((x) => (
        <li key={x.path}>
          <button class="leaf" style={{ '--depth': depth }} aria-expanded={isOpen(x)} title={x.path} onClick={() => fold(x)}><ChevronRight class="turn" size={14} /><FolderIcon size={15} /><span>{x.name}</span></button>
          {isOpen(x) && inside(x, depth + 1)}
        </li>
      ))}
      {f.models.map((p) => (
        <li key={p}><button class={`leaf ${p === marked ? 'marked' : ''}`} style={{ '--depth': depth }} aria-current={p === at ? 'true' : undefined} title={changes[p] ? `${p}\n${CHANGE[changes[p]]}` : p} onClick={() => open(p)}><i /><Box size={15} /><span class={changes[p]}>{nameOf(p)}</span></button></li>
      ))}
    </ul>
  )
  return (
    <aside class="tree" aria-label="Models in this repository">
      <div class="tabs"><b title={root}>{repoName(root)}</b><small>{searching ? `${int(found.length)} of ${int(paths.length)}` : int(paths.length)}</small>
        {!onGitHub(root) && !running && <button class="ico end" aria-label="Render all previews" title="Render the previews of every version in this repository now, so that they show at once later" onClick={() => st.prepareRepo()}><ImageDown size={16} /></button>}
      </div>
      {job && <Ahead job={job} />}
      {/* Enter gives the keyboard back to the picture, whose keys are single letters. */}
      <Find value={text} on={find} hint="Find a model" title="Find a model by its name or folder (Ctrl+F)" field={field} onKeyDown={typed} go={() => { if (marked) { open(marked); field.current!.blur() } }} />
      <div class="list" ref={list}>
        {inside(all, 0)}
        {searching && !found.length && <p class="note">No model with that name.</p>}
        {searching && found.length > MOST_FOUND && <p class="note">Showing the first {MOST_FOUND}. Type more to narrow it down.</p>}
        {cut && <p class="note">This repository is too big for GitHub to list completely.</p>}
      </div>
    </aside>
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
