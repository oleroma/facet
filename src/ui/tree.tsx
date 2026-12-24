// The panel on the left: the models of the open file's repository, in their folders.
import { useEffect, useMemo, useRef } from 'preact/hooks'
import { signal } from '@preact/signals'
import { Box, ChevronRight, Folder as FolderIcon } from 'lucide-preact'
import * as st from '../store'
import { addressIn, folderTree, holdsPath, nameOf, repoName, type Folder } from '../tree'

/** A repository with up to this many models starts with every folder open; a bigger one shows only the way to the open file. */
const OPEN_ALL = 200

/** The folders that were opened or closed by hand, in the repository at `root`. */
const chosen = signal<{ root: string; open: Record<string, boolean> }>({ root: '', open: {} })

export function TreePanel() {
  const { root, paths, cut } = st.tree.value!
  const at = st.treeAt.value ?? ''
  const list = useRef<HTMLDivElement>(null)
  const all = useMemo(() => folderTree(paths), [paths])
  const byHand = chosen.value.root === root ? chosen.value.open : {}
  const isOpen = (f: Folder) => byHand[f.path] ?? (paths.length <= OPEN_ALL || holdsPath(f.path, at))
  const fold = (f: Folder) => { chosen.value = { root, open: { ...byHand, [f.path]: !isOpen(f) } } }
  // A model opened from elsewhere must not stay hidden in a closed folder.
  useEffect(() => { chosen.value = { root, open: Object.fromEntries(Object.entries(byHand).filter(([f, open]) => open || !holdsPath(f, at))) } }, [root, at])
  useEffect(() => { list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' }) }, [root, at])

  const inside = (f: Folder, depth: number) => (
    <ul>
      {f.folders.map((x) => (
        <li key={x.path}>
          <button class="leaf" style={{ '--depth': depth }} aria-expanded={isOpen(x)} title={x.path} onClick={() => fold(x)}><ChevronRight class="turn" size={14} /><FolderIcon size={15} /><span>{x.name}</span></button>
          {isOpen(x) && inside(x, depth + 1)}
        </li>
      ))}
      {f.models.map((p) => (
        <li key={p}><button class="leaf" style={{ '--depth': depth }} aria-current={p === at ? 'true' : undefined} title={p} onClick={() => { if (p !== at) st.openFile(addressIn(root, p)) }}><i /><Box size={15} /><span>{nameOf(p)}</span></button></li>
      ))}
    </ul>
  )
  return (
    <aside class="tree" aria-label="Models in this repository">
      <div class="tabs"><b title={root}>{repoName(root)}</b><small>{paths.length}</small></div>
      <div class="list" ref={list}>
        {inside(all, 0)}
        {cut && <p class="note">This repository is too big for GitHub to list completely.</p>}
      </div>
    </aside>
  )
}
