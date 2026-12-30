// The small pictures of versions: found in the cache, or made by a few workers. The versions on screen come
// first; after them, all the versions of a repository that someone asked to have ready in advance.
import { computed, signal } from '@preact/signals'
import { host, type Revision } from './host'
import { onGitHub } from './github'
import { files } from './files'
import { addressIn } from './tree'
import { buffersOf, loadShape, readsAlone, Z_UP } from './engine/load'
import PainterWorker from './workers/painter?worker'
import ThumbWorker from './workers/thumbs?worker'
import type { Answer, Facts, Order, Version } from './workers/thumbs'

export interface Thumb { url?: string; facts?: Facts; /** Why there is no picture. */ note?: string }

/** The pictures of the open model, by commit. */
export const thumbs = signal<Record<string, Thumb>>({})

const MB = 1024 * 1024
/** Bigger versions wait until someone selects them. Those on GitHub have to be downloaded first. */
const LIMIT = 80 * MB, REMOTE_LIMIT = 20 * MB
const TOO_LARGE = 'Large file. Select it to load.'
/** Files being worked on together stay below this, because a worker needs many times the size of its files. */
const IN_FLIGHT = 160 * MB
const CORES = navigator.hardwareConcurrency || 4
const WORKERS = host.platform === 'android' ? 1 : Math.min(4, Math.max(1, Math.floor(CORES / 2)))
/** Workers give their memory back after this long without work, in ms. */
const IDLE = 15_000
/** How many of the next versions to search for one that a worker has half ready. */
const LOOK_AHEAD = 12

// ---- One picture ----

/** Raise the number whenever pictures should look different, or hold other facts. */
const LOOK = 't6'
const keyOf = (r: Revision, prev: Revision | undefined, smooth: boolean) => `${LOOK}${smooth ? 's' : ''}-${r.blob}-${prev?.blob.slice(0, 16) ?? 'first'}`

/** A cached picture is the length of its facts, the facts as JSON, and the image. */
export function pack(facts: Facts, picture: ArrayBuffer): Uint8Array {
  const f = new TextEncoder().encode(JSON.stringify(facts)), out = new Uint8Array(4 + f.length + picture.byteLength)
  new DataView(out.buffer).setUint32(0, f.length)
  out.set(f, 4); out.set(new Uint8Array(picture), 4 + f.length)
  return out
}
export function unpack(d: Uint8Array): { facts: Facts; picture: Uint8Array } {
  const end = 4 + new DataView(d.buffer, d.byteOffset).getUint32(0)
  return { facts: JSON.parse(new TextDecoder().decode(d.subarray(4, end))), picture: d.subarray(end) }
}

type Result = { facts: Facts; picture: ArrayBuffer } | { note: string }

interface Job {
  key: string; root: string; now: Revision; old: Revision | undefined; smooth: boolean
  /** For a picture in advance: never download anything. */
  local: boolean
  done: (r: Result) => void
}

const urgent: Job[] = [], later: Job[] = []
interface Hand { worker: Worker; busy: Job | null; holds: string[]; timer: number }
const hands: Hand[] = []
let painter: Worker | null = null
let inFlight = 0, orders = 0

function hire() {
  painter ??= new PainterWorker()
  const worker = new ThumbWorker(), { port1, port2 } = new MessageChannel()
  painter.postMessage(port1, [port1]); worker.postMessage({ painter: port2 }, [port2])
  hands.push({ worker, busy: null, holds: [], timer: 0 })
}
function discard(h: Hand) {
  h.worker.terminate()
  const i = hands.indexOf(h); if (i >= 0) hands.splice(i, 1)
  if (!hands.length) { painter?.terminate(); painter = null }
}

/** Says whether the person is doing something that needs the whole computer. Set by the app. */
let occupied: () => boolean = () => false
export const setOccupied = (f: () => boolean) => { occupied = f }

const weight = (j: Job) => j.now.size + (j.old?.size ?? 0)

/** The next job for a worker, best one that needs a version it already holds. */
function choose(l: Job[], h: Hand): Job | null {
  const fits = (j: Job) => !inFlight || inFlight + weight(j) <= IN_FLIGHT
  const near = l.slice(0, LOOK_AHEAD), at = (j: Job | undefined) => (j ? l.splice(l.indexOf(j), 1)[0] : null)
  return at(near.find((j) => fits(j) && (h.holds.includes(j.now.blob) || h.holds.includes(j.old?.blob ?? ''))) ?? near.find(fits))
}

let retry = 0
function next() {
  if (!urgent.length && !later.length) return
  // The first worker and the painter take a moment to start, so don't wait with that.
  if (!hands.length) hire()
  if (occupied()) { clearTimeout(retry); retry = window.setTimeout(next, 150); return }
  while (hands.length < WORKERS && hands.every((h) => h.busy)) hire()
  for (const h of [...hands]) {
    if (h.busy) continue
    const j = choose(urgent, h) ?? (urgent.length ? null : choose(later, h))
    if (j) { run(h, j); next(); return }
  }
}

async function run(h: Hand, j: Job) {
  clearTimeout(h.timer)
  h.busy = j; inFlight += weight(j)
  try {
    const id = ++orders
    const old = j.old && j.old.size <= limitOf(j.root) ? j.old : undefined
    const [now, before] = await Promise.all([version(h, j, j.now), old ? version(h, j, old).catch(() => null) : null])
    const order: Order = { id, now, old: before, smooth: j.smooth, keep: [j.now.blob, ...(old ? [old.blob] : [])] }
    const a = await new Promise<Answer>((ok) => {
      h.worker.onmessage = (e) => ok(e.data)
      h.worker.onerror = (e) => { discard(h); ok({ id, err: e.message || 'The picture could not be drawn' }) }
      h.worker.postMessage(order, [now, before].flatMap((v) => (v?.buf ? [v.buf] : v?.flat ? buffersOf(v.flat) : [])))
    })
    if ('err' in a) throw new Error(a.err)
    h.holds = order.keep
    if (j.old && !before) a.facts.kind = 'failed'
    j.done(a)
  } catch (e) {
    h.holds = []
    j.done({ note: tidy(e) })
  }
  h.busy = null; inFlight -= weight(j)
  h.timer = window.setTimeout(() => discard(h), IDLE)
  next()
}
const tidy = (e: unknown) => ((e as Error)?.message ?? 'No preview').replace(/^Error invoking remote method '\w+': (Error: )?/, '')

/** What a worker needs to know of a version: nothing but its name if it still has it. */
async function version(h: Hand, j: Job, r: Revision): Promise<Version> {
  const ext = r.path.split('.').pop()!.toLowerCase(), v: Version = { key: r.blob, ext, up: Z_UP.has(ext) ? 'z' : 'y' }
  if (h.holds.includes(r.blob)) return v
  const data = await files.blob(j.root, r.blob, j.local)
  if (!data.length) throw new Error('This file is empty')
  if (data.length > limitOf(j.root)) throw new Error(TOO_LARGE)
  const buf = (data.byteOffset === 0 && data.byteLength === data.buffer.byteLength ? data.buffer : data.slice().buffer) as ArrayBuffer
  if (readsAlone(ext, buf)) return { ...v, buf }
  // The other formats need the page to read them. Not while the view is being turned, because that would stop it.
  while (occupied()) await new Promise((ok) => setTimeout(ok, 100))
  return { ...v, flat: await loadShape(ext, buf, (rel) => files.blobSibling(j.root, r.hash, r.path, rel)) }
}

const limitOf = (root: string) => (onGitHub(root) ? REMOTE_LIMIT : LIMIT)

const LOCAL = '~local'
/** Makes one picture and keeps it, unless that is already going on. */
const making = new Map<string, Promise<Result>>()
function make(list: Job[], j: Omit<Job, 'done'>) {
  const id = j.key + (j.local ? LOCAL : '')
  let p = making.get(id)
  if (p) return p
  p = new Promise((done) => { list.push({ ...j, done }); next() })
  making.set(id, p)
  p.then((r) => { making.delete(id); if ('facts' in r) return host.cachePut(j.key, pack(r.facts, r.picture)) }).catch(() => {})
  return p
}

// ---- The versions on screen ----

let round = 0
let fresh: Record<string, Thumb> | null = null
const asked = new Set<string>()

/** Another model was opened: forget the pictures of the last one. Those being drawn are finished for the cache. */
export function clearThumbs() {
  round++
  for (const t of [...Object.values(thumbs.value), ...Object.values(fresh ?? {})]) if (t.url) URL.revokeObjectURL(t.url)
  thumbs.value = {}; fresh = null
  asked.clear()
  for (const j of urgent.splice(0)) j.done({ note: '' })
}

function show(hash: string, t: Thumb) {
  // Several arrive together from the cache; one redraw is enough for them.
  if (!fresh) { fresh = {}; const my = round; queueMicrotask(() => setTimeout(() => { if (my === round && fresh) { thumbs.value = { ...thumbs.value, ...fresh }; fresh = null } })) }
  fresh[hash] = t
}
const urlOf = (picture: BlobPart) => URL.createObjectURL(new Blob([picture], { type: 'image/webp' }))

/** Makes a picture before all those in advance. If it is one of those, it is not drawn twice. */
async function soon(j: Omit<Job, 'done'>): Promise<Result> {
  const i = later.findIndex((x) => x.key === j.key)
  if (i >= 0) {
    const [same] = later.splice(i, 1), p = make(urgent, j)
    p.then(same.done)
    return p
  }
  const started = await making.get(j.key + LOCAL)
  return started && 'facts' in started ? started : make(urgent, j)
}

/** Asks for the picture of a version; called when its card comes near the screen. */
export async function wantThumb(root: string, now: Revision, old: Revision | undefined, smooth: boolean) {
  if (asked.has(now.hash)) return
  asked.add(now.hash)
  const my = round, key = keyOf(now, old, smooth)
  const kept = await host.cacheGet(key).catch(() => null)
  if (my !== round) return
  if (kept?.length) { try { const { facts, picture } = unpack(kept); show(now.hash, { facts, url: urlOf(picture as BlobPart) }); return } catch { /* damaged: draw it again */ } }
  if (now.size > limitOf(root)) { show(now.hash, { note: TOO_LARGE }); return }
  const r = await soon({ key, root, now, old, smooth, local: false })
  if (my !== round) return
  show(now.hash, 'facts' in r ? { facts: r.facts, url: urlOf(r.picture) } : { note: r.note || 'No preview' })
}

/** The address of a picture of one model alone, or null if it can't be drawn. Whoever asks gives the address back. */
export async function picture(root: string, now: Revision, smooth: boolean): Promise<string | null> {
  const key = keyOf(now, undefined, smooth), have = await host.cacheGet(key).catch(() => null)
  if (have?.length) { try { return urlOf(unpack(have).picture as BlobPart) } catch { /* damaged: draw it again */ } }
  if (now.size > limitOf(root)) return null
  const r = await soon({ key, root, now, old: undefined, smooth, local: false })
  return 'facts' in r ? urlOf(r.picture) : null
}

// ---- A whole repository in advance ----

export interface Advance { root: string; state: 'running' | 'done' | 'stopped'; /** Models whose versions are known. */ models: number; of: number; /** Versions. */ done: number; total: number; /** Versions without a picture: too large, unreadable or not downloaded. */ left: number }
export const advance = signal<Advance | null>(null)
export const advancing = computed(() => advance.value?.state === 'running')
/** Models whose histories are read at the same time. */
const READING = 2
/** Pictures waiting to be drawn. More would only take memory. */
const WAITING = 24

export function stopAdvance() {
  if (advance.value?.state === 'running') advance.value = { ...advance.value, state: 'stopped' }
  for (const j of later.splice(0)) j.done({ note: 'Stopped' })
}

/** Draws every version of every model that has no picture yet. Can be stopped, and goes on where it was. */
export async function prepareRepo(root: string, paths: string[], smooth: boolean) {
  stopAdvance()
  const tally: Advance = { root, state: 'running', models: 0, of: paths.length, done: 0, total: 0, left: 0 }
  let mine = (advance.value = { ...tally })
  const on = () => advance.value === mine && mine.state === 'running'
  // Counting is cheap, drawing the count is not.
  let shown = 0
  const tell = (last = false) => { if (on() && (last || performance.now() - shown > 200)) { shown = performance.now(); advance.value = mine = { ...tally } } }
  const rest = [...paths]
  let waiting = 0
  const sleeping: (() => void)[] = []
  const settled = () => { waiting--; tell(); for (const wake of sleeping.splice(0)) wake() }
  const aChange = () => new Promise<void>((ok) => { sleeping.push(ok) })
  const one = async (path: string) => {
    const h = await host.history(addressIn(root, path)).catch(() => null)
    const l = h?.revisions ?? []
    tally.models++; tally.total += l.length; tell()
    const keys = l.map((r, i) => keyOf(r, l[i + 1], smooth)), have = await host.cacheHas(keys).catch(() => keys.map(() => false))
    for (const [i, now] of l.entries()) {
      if (have[i]) { tally.done++; continue }
      if (now.size > LIMIT) { tally.done++; tally.left++; continue }
      while (on() && waiting >= WAITING) await aChange()
      if (!on()) return
      waiting++
      make(later, { key: keys[i], root: h!.repo.root, now, old: l[i + 1], smooth, local: true }).then((r) => { tally.done++; if (!('facts' in r)) tally.left++; settled() })
    }
    tell()
  }
  await Promise.all(Array.from({ length: READING }, async () => { while (rest.length && on()) await one(rest.shift()!) }))
  while (on() && waiting) await aChange()
  if (on()) { tally.state = 'done'; advance.value = { ...tally } }
}
