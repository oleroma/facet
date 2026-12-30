// Models in their folders, as rows of the panel on the left, and the other rows there.
import { useState } from 'preact/hooks'
import { signal } from '@preact/signals'
import { Box, ChevronRight, Folder as FolderIcon, X } from 'lucide-preact'
import type { ComponentChildren } from 'preact'
import * as st from '../store'
import { inZip } from '../archive'
import { addressIn, folderTree, holdsPath, matchIn, nameOf, type Folder } from '../tree'

/** A list with up to this many models starts with every folder open; a bigger one shows only the way to the open file. */
const OPEN_ALL = 200

const CHANGE = { new: 'Not committed yet', changed: 'Changed since the last commit' }

/** The folders that were opened or closed by hand, by what they are in. */
export const chosen = signal<Record<string, Record<string, boolean> | undefined>>({})

const closePanel = () => { if (st.SMALL.matches) st.panel.value = { ...st.panel.value, tree: false } }
/** Opens a model from the panel, which on a small screen makes room for it. */
export function openModel(address: string) {
  closePanel()
  if (address !== st.file.value) st.openFile(address)
}

export function Models({ root, paths, depth = 0, openAll, marked, at }: { root: string; paths: string[]; depth?: number; /** These are found ones, so none may hide in a folder. */ openAll?: boolean; marked?: string; at?: string }) {
  /** Folders closed by hand among the found ones. */
  const [shut, setShut] = useState<string[]>([])
  const byHand = chosen.value[root] ?? {}
  const current = at ?? paths.find((p) => addressIn(root, p) === st.file.value)
  const isOpen = (f: Folder) => (openAll ? !shut.includes(f.path) : byHand[f.path] ?? (paths.length <= OPEN_ALL || (!!current && holdsPath(f.path, current))))
  const fold = (f: Folder) => {
    if (openAll) setShut(isOpen(f) ? [...shut, f.path] : shut.filter((x) => x !== f.path))
    else chosen.value = { ...chosen.value, [root]: { ...byHand, [f.path]: !isOpen(f) } }
  }
  const changes = st.changes.value?.root === root ? st.changes.value.files : {}
  // Only a zip holds other versions of the open model.
  const same = inZip(root) && st.openPath.value && !current ? matchIn(paths, st.openPath.value).sure : null
  const inside = (f: Folder, d: number): ComponentChildren => (
    <ul>
      {f.folders.map((x) => (
        <li key={x.path}>
          <button class="leaf" style={{ '--depth': d }} aria-expanded={isOpen(x)} title={x.path} onClick={() => fold(x)}><ChevronRight class="turn" size={14} /><FolderIcon size={15} /><span>{x.name}</span></button>
          {isOpen(x) && inside(x, d + 1)}
        </li>
      ))}
      {f.models.map((p) => {
        const address = addressIn(root, p), old = st.oldId.value === address
        return (
          <li key={p} class={old || p === same ? 'tagged' : undefined}>
            <button class={`leaf ${p === marked ? 'marked' : ''}`} style={{ '--depth': d }} aria-current={p === current ? 'true' : undefined} title={changes[p] ? `${p}\n${CHANGE[changes[p]]}` : p} onClick={() => openModel(address)}><i /><Box size={15} /><span class={changes[p]}>{nameOf(p)}</span></button>
            <Versus old={old} compare={p === same ? () => { closePanel(); st.compare(address) } : undefined} />
          </li>
        )
      })}
    </ul>
  )
  return <>{inside(folderTree(paths), depth)}</>
}

/** The mark of the old side of a comparison, or the button that starts one. */
function Versus({ old, compare }: { old?: boolean; compare?: () => void }) {
  if (old) return <em class="versus">Old</em>
  return compare ? <button class="versus" title="Compare it with the open model" onClick={compare}>Compare</button> : null
}

/** A row with a second line: a release, a build, a zip or a pull request. */
export function Row(p: {
  depth: number; open?: boolean; icon: ComponentChildren; title: string; about?: string; onClick: () => void
  /** How much of a download is here, from 0 to 1. */
  busy?: number
  stop?: () => void; bad?: boolean; off?: boolean; current?: boolean; old?: boolean; compare?: () => void
}) {
  return (
    <div class={p.old || p.compare ? 'line tagged' : 'line'}>
      <button class="leaf two" style={{ '--depth': p.depth }} disabled={p.off} aria-expanded={p.open} aria-current={p.current ? 'true' : undefined} title={p.title} onClick={p.onClick}>
        {p.open === undefined ? <i /> : <ChevronRight class="turn" size={14} />}{p.icon}
        <span><strong>{p.title}</strong>{p.about && <small class={p.bad ? 'bad' : ''}>{p.about}</small>}{p.busy !== undefined && <i class="load" style={{ '--p': Math.min(1, p.busy) }} />}</span>
      </button>
      <Versus old={p.old} compare={p.compare} />
      {p.stop && <button class="ico" aria-label="Stop the download" title="Stop the download" onClick={p.stop}><X size={16} /></button>}
    </div>
  )
}
