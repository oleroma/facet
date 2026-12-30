// Models inside zips: on disk, attached to a GitHub release, or made by a build. A model in one has an address,
// zip://source/path, which works wherever the app takes a file path. A model attached on its own counts as a zip of one.
import { signal } from '@preact/signals'
import { host, type History, type RepoModels } from './host'
import { beside, byName, explain, MODEL } from './github'
import { listZip, readEntry, type Entry, type Reader } from './zip'

const PREFIX = 'zip://'
/** Begins the source of what GitHub holds; the rest is the path of its API that downloads it. */
const GITHUB = 'github:'
/** How a download ends that was stopped by hand; both hosts say this. */
const STOPPED = 'Stopped'
/** Macs add these next to every file. */
const NOISE = /(^|\/)(__MACOSX\/|\._)/

/** A file to look into. */
export interface Archive {
  /** Its path on disk, or `github:` and the path of GitHub's API. */
  source: string
  file: string
  size: number
  /** What to call the version that its models are, such as "v2.1". */
  label: string
}

export const isZip = (path: string) => /\.zip$/i.test(path) && !inZip(path)
export const inZip = (address: string) => address.startsWith(PREFIX)
export const rootOf = (source: string) => PREFIX + encodeURIComponent(source)
export function zipPlace(address: string): { source: string; path: string } {
  const [source, ...path] = address.slice(PREFIX.length).split('/')
  return { source: decodeURIComponent(source), path: path.join('/') }
}
export const onDisk = (file: string): Archive => { const name = file.split(/[\\/]/).pop()!; return { source: file, file: name, size: 0, label: name } }
export const releaseFile = (repo: string, id: number) => `${GITHUB}/repos/${repo}/releases/assets/${id}`
export const buildFile = (repo: string, id: number) => `${GITHUB}/repos/${repo}/actions/artifacts/${id}/zip`
/** The repository on GitHub that a zip comes from. */
export const repoOf = (address: string): string | null => /^github:\/repos\/([^/]+\/[^/]+)\//.exec(zipPlace(address).source)?.[1] ?? null

export type Opened = { state: 'loading'; got: number } | { state: 'failed'; error: string } | { state: 'open'; paths: string[] }
/** Every zip that was asked for since Facet started, by its source. */
export const opened = signal<Record<string, Opened | undefined>>({})
const known = new Map<string, Archive>()
const entries = new Map<string, Promise<Entry[]>>()
const note = (source: string, o: Opened | undefined) => { opened.value = { ...opened.value, [source]: o } }

export const labelOf = (address: string) => { const { source } = zipPlace(address); return known.get(source)?.label ?? onDisk(source).label }
export const fileOf = (address: string) => { const { source } = zipPlace(address); return known.get(source)?.file ?? onDisk(source).file }

const reader = (source: string): Reader => (start, length) => host.part(source, start, length)
const apiPath = (source: string) => source.slice(GITHUB.length)

let listening = false
function listen() {
  if (listening) return
  listening = true
  host.onDownload((path, got) => { if (opened.peek()[GITHUB + path]?.state === 'loading') note(GITHUB + path, { state: 'loading', got }) })
}

/** Looks into a zip, downloading it first if it is on GitHub and not here yet. Gives the paths of its models. */
export async function openArchive(a: Archive): Promise<string[]> {
  known.set(a.source, a)
  const now = opened.peek()[a.source]
  if (now?.state === 'open') return now.paths
  let list = entries.get(a.source)
  if (!list) {
    note(a.source, { state: 'loading', got: 0 })
    list = look(a)
    entries.set(a.source, list)
    list.then((l) => note(a.source, { state: 'open', paths: modelPaths(l) }), (e) => {
      entries.delete(a.source)
      const why = (e as Error).message
      note(a.source, why === STOPPED ? undefined : { state: 'failed', error: why })
    })
  }
  return modelPaths(await list)
}
async function look(a: Archive): Promise<Entry[]> {
  if (a.source.startsWith(GITHUB)) { listen(); await host.download(apiPath(a.source)).catch((e) => { throw explain(e) }) }
  if (/\.zip$/i.test(a.file)) return listZip(reader(a.source))
  const { size } = await host.part(a.source, 0, 0)
  return [{ path: a.file, size, packed: size, at: 0, method: 0, locked: false, crc: 0 }]
}
const modelPaths = (l: Entry[]) => l.map((e) => e.path).filter((p) => MODEL.test(p) && !NOISE.test(p)).sort(byName)
export const stopArchive = (source: string) => host.stopDownload(apiPath(source))
/** Forgets what a zip held, to look into it again. */
export const forgetArchive = (source: string) => { entries.delete(source); note(source, undefined) }

async function entry(address: string, find: (path: string) => boolean): Promise<Entry> {
  const { source } = zipPlace(address)
  const e = (await entries.get(source))?.find((x) => find(x.path))
  if (!e) throw new Error(`That is not in ${fileOf(address)}`)
  return e
}
async function content(address: string, e: Entry): Promise<Uint8Array> {
  const { source } = zipPlace(address)
  if (/\.zip$/i.test(fileOf(address))) return readEntry(reader(source), e)
  return (await host.part(source, 0, e.size)).data
}
/** Names the content of a file in a zip, wherever that zip is. */
const idOf = (address: string, e: Entry) => (e.crc ? `z${e.crc.toString(16)}-${e.size}` : `z${zipPlace(address).source.replace(/\W+/g, '-').slice(-80)}`)

/** What a preview needs to know of a model in a zip. */
export async function versionIn(address: string) {
  const { path } = zipPlace(address), e = await entry(address, (p) => p === path)
  return { hash: path, blob: idOf(address, e), path, size: e.size, author: '', date: '', subject: '', body: '', refs: [], status: 'A', from: null }
}

export const zipped = {
  async read(address: string) {
    const { path } = zipPlace(address), e = await entry(address, (p) => p === path)
    return { data: await content(address, e), mtime: 0, size: e.size, id: idOf(address, e) }
  },
  async readSibling(address: string, rel: string) {
    const p = beside(zipPlace(address).path, rel).toLowerCase()
    return content(address, await entry(address, (x) => x.toLowerCase() === p))
  },
  history: async (address: string): Promise<History> => ({ repo: { ok: false, reason: 'zip', root: '', rel: '', branch: '' }, revisions: [], dirty: false }),
  async models(address: string): Promise<RepoModels> {
    const { source } = zipPlace(address)
    return { root: rootOf(source), paths: modelPaths((await entries.get(source)) ?? []) }
  },
  changes: async () => null,
  async blob(root: string, id: string) {
    const e = (await entries.get(zipPlace(root).source))?.find((x) => idOf(root, x) === id)
    if (!e) throw new Error(`That is not in ${fileOf(root)}`)
    return content(root, e)
  },
  blobSibling: (root: string, _rev: string, path: string, rel: string) => zipped.readSibling(`${root}/${path}`, rel),
  async folder(address: string) {
    const { path } = zipPlace(address), dir = path.slice(0, path.lastIndexOf('/') + 1), { root, paths } = await zipped.models(address)
    return paths.filter((p) => p.startsWith(dir) && !p.slice(dir.length).includes('/')).map((p) => `${root}/${p}`)
  },
}
