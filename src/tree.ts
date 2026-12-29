// The folders of a repository that lead to models, for the panel on the left.
import { byName, onGitHub, placeOf } from './github'

export interface Folder {
  /** A folder that holds nothing but one other folder shares a row with it, as in "parts/left". */
  name: string
  /** From the root of the repository. */
  path: string
  folders: Folder[]
  /** Paths from the root of the repository. */
  models: string[]
}

export const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1)

/** Only folders with a model somewhere inside are there, because only paths of models come in. */
export function folderTree(paths: string[]): Folder {
  const root: Folder = { name: '', path: '', folders: [], models: [] }
  const known = new Map([['', root]])
  const folder = (path: string): Folder => {
    const there = known.get(path)
    if (there) return there
    const made: Folder = { name: nameOf(path), path, folders: [], models: [] }
    known.set(path, made)
    folder(parent(path)).folders.push(made)
    return made
  }
  for (const p of paths) folder(parent(p)).models.push(p)
  return { ...root, folders: tidy(root.folders), models: root.models.sort(byPath) }
}

const parent = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf('/')))
const byPath = (a: string, b: string) => byName(nameOf(a), nameOf(b))
const tidy = (folders: Folder[]): Folder[] => folders.map(shorten).sort((a, b) => byName(a.name, b.name))

function shorten(f: Folder): Folder {
  let end = f, name = f.name
  while (!end.models.length && end.folders.length === 1) { end = end.folders[0]; name += `/${end.name}` }
  return { name, path: end.path, folders: tidy(end.folders), models: end.models.sort(byPath) }
}

/** Every model inside a folder, in the order the panel shows them. */
export const modelsIn = (f: Folder): string[] => [...f.folders.flatMap(modelsIn), ...f.models]

/** Does the text have every word of the search somewhere, in any order? */
export const holds = (text: string, find: string) => find.toLowerCase().split(/\s+/).every((w) => text.toLowerCase().includes(w))

/** The paths that a search finds, by the names of files and folders. A path may be typed the Windows way. */
export const findModels = (paths: string[], find: string) => paths.filter((p) => holds(p, find.replaceAll('\\', '/')))

/** Is `path` somewhere inside `folder`? */
export const holdsPath = (folder: string, path: string) => path.startsWith(`${folder}/`)

/** What to open for a path in the repository at `root`. */
export function addressIn(root: string, path: string): string {
  const windows = root.includes('\\')
  return root.replace(/[\\/]$/, '') + (windows ? `\\${path.replaceAll('/', '\\')}` : `/${path}`)
}

/** The name of the repository at `root`. */
export const repoName = (root: string) => (onGitHub(root) ? placeOf(root).repo.split('/')[1] : root.split(/[\\/]/).filter(Boolean).pop() ?? root)
