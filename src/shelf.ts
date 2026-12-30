// The repositories on GitHub that were added to Facet. The first is the one it opens next time.
import { signal } from '@preact/signals'

export interface Kept { name: string; ref: string; /** The model that was open last. */ path?: string }

const KEY = 'repositories'
function read(): Kept[] {
  try { return JSON.parse(localStorage.getItem(KEY) ?? '[]') } catch { return [] }
}
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()

/** The list with this repository first. Without a path it keeps the one it had on the same branch. */
export function withFirst(list: Kept[], k: Kept): Kept[] {
  const had = list.find((x) => same(x.name, k.name))
  const path = k.path ?? (had?.ref === k.ref ? had.path : undefined)
  return [{ name: k.name, ref: k.ref, ...(path ? { path } : {}) }, ...list.filter((x) => x !== had)]
}

export const shelf = signal<Kept[]>(read())
// Another window may have changed it, so what is stored counts.
const change = (f: (l: Kept[]) => Kept[]) => {
  shelf.value = f(read())
  try { localStorage.setItem(KEY, JSON.stringify(shelf.value)) } catch { /* private profile */ }
}
export const keep = (k: Kept) => change((l) => withFirst(l, k))
export const drop = (name: string) => change((l) => l.filter((x) => !same(x.name, name)))
export const kept = (name: string) => shelf.value.find((x) => same(x.name, name))
/** Another window has changed the list. */
export const reread = () => { shelf.value = read() }
