// Application state and the actions that change it. The interface only reads signals and calls these.
import { batch, computed, effect, signal } from '@preact/signals'
import { Matrix4, Group, Vector3 } from 'three'
import { host, type History, type Repo, type RepoModels, type Revision } from './host'
import { files, MODEL, onGitHub, placeOf, refName } from './github'
import { addressIn } from './tree'
import { attachBVH, disposeModel, loadModel, materialChanges } from './engine/load'
import { Pipe } from './engine/pool'
import type { Model } from './engine/model'
import { noiseFloor, Probe, regions as findRegions, type DiffResult, type Region } from './engine/diff'
import type { Viewer, ViewSettings } from './view/viewer'

export const WORK = 'work'
export const base = (p: string) => p.split(/[\\/]/).pop()!
/** A short name for one side of a comparison. */
export const sideName = (id: string) => (id === WORK ? currentName() : revisions.value.find((r) => r.hash === id)?.hash.slice(0, 7) ?? (onGitHub(id) ? refName(placeOf(id).ref) : base(id)))
const currentName = () => (onGitHub(file.value ?? '') ? refName(placeOf(file.value!).ref) : 'Current file')

/** What a comparison needs and nothing else. It is also the fastest to draw: one pass, no shadows. */
export const CLEAN = { msaa: 4, samples: 1, scale: 1, ao: 0, shadow: false, diffPoints: false, travel: false, pins: false, xrayChanges: false }
export const DETAILED = { msaa: 4, samples: 24, scale: 1, ao: 0.7, shadow: true, diffPoints: true, travel: true, pins: true, xrayChanges: true }

export const DEFAULTS: ViewSettings = {
  shade: 'studio', mode: 'changes', edges: true, edgeWidth: 1.1, wire: false, points: false, smooth: false, grid: true, ortho: false, inertia: false, turnKeys: ['shift'], padSpeed: 1, fov: 32,
  ...CLEAN, aoRadius: 0.12, env: 'studio', envRot: 0, exposure: 1, light: 1, tone: 'neutral', bg: 'auto', color: '#b4bac4', backfaces: false,
  section: 'off', sectionAt: 0.5, sectionFlip: false, bounds: false,
  tol: 0, range: 1, blend: 0.5, exaggerate: 1, fade: 1, ghost: true, diffEdges: true, tinyPins: true, meshNoise: false, topo: false, heatSigned: true,
  palette: 'git', blinkMs: 650, dark: true,
}
/** Reset with each file; the rest is remembered between sessions. */
const TRANSIENT: (keyof ViewSettings)[] = ['section', 'sectionAt', 'sectionFlip', 'tol', 'range', 'exaggerate', 'blend', 'fade', 'mode', 'bounds', 'backfaces', 'wire']

const LOOK = 2
const saved = (() => {
  try {
    const s = JSON.parse(localStorage.getItem('view') ?? '{}')
    // Settings kept by a version from before the clean look would bring the old one back.
    if (s.look !== LOOK) for (const k in CLEAN) delete s[k]
    delete s.look
    return s
  } catch { return {} }
})()
export const settings = signal<ViewSettings>({ ...DEFAULTS, ...saved })
export const set = (p: Partial<ViewSettings>) => { settings.value = { ...settings.value, ...p } }
effect(() => {
  const s: any = { ...settings.value, look: LOOK }
  for (const k of TRANSIENT) delete s[k]
  try { localStorage.setItem('view', JSON.stringify(s)) } catch { /* private profile */ }
})

addEventListener('storage', (e) => { if (e.key === 'view' && e.newValue && !file.peek()) { const { look, ...v } = JSON.parse(e.newValue); set(v) } })

export const file = signal<string | null>(null)
export const model = signal<Model | null>(null)
export const repo = signal<Repo | null>(null)
export const revisions = signal<Revision[]>([])
export const dirty = signal(false)
export const truncated = signal(false)
/** The two sides of the comparison: a revision hash, WORK, or a file path. */
export const oldId = signal<string | null>(null)
export const newId = signal<string>(WORK)
export const oldModel = signal<Model | null>(null)
export const diff = signal<DiffResult | null>(null)
export const regs = signal<Region[]>([])
export const picked = signal(-1)
export const aligned = signal(false)
export const matDiff = signal<{ name: string; what: string }[]>([])
export const busy = signal<{ text: string; p: number } | null>(null)
export const toast = signal<{ text: string; bad?: boolean } | null>(null)
export const tool = signal<'none' | 'measure'>('none')
export const holdOld = signal(false)
export const samples = signal<[number, number]>([0, 0])
export interface Panels { tree: boolean; history: boolean; view: boolean }
/** Screens without room for the picture and a panel on each side. */
export const SMALL = matchMedia('(max-width: 760px), (max-height: 500px)')
export const panel = signal<Panels>((() => {
  const first = { tree: !SMALL.matches, history: true, view: false }
  try { return { ...first, ...JSON.parse(localStorage.getItem('panels') ?? '{}') } } catch { return first }
})())
effect(() => { try { localStorage.setItem('panels', JSON.stringify(panel.value)) } catch { /* fine */ } })
/** The models of the open file's repository, or null when it is in none. */
export const tree = signal<RepoModels | null>(null)
/** The open file's path in the tree. */
export const treeAt = computed(() => tree.value?.paths.find((p) => addressIn(tree.value!.root, p) === file.value) ?? repo.value?.rel)
export const siblings = signal<string[]>([])
export const comparing = computed(() => !!diff.value)
export const thumbs = signal<Record<string, Thumb>>({})
export interface Thumb { url?: string; add: number; del: number; moved: number; places: number; kind: 'first' | 'same' | 'topo' | 'changed' | 'skipped' | 'failed'; note?: string }

export let viewer: Viewer
export const setViewer = (v: Viewer) => { viewer = v; effect(() => v.apply(settings.value)) }

const main = new Pipe()
let bg: Pipe | null = null

let toastTimer = 0
export function say(text: string, bad = false) {
  toast.value = { text, bad }
  clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => { toast.value = null }, bad ? 9000 : 3500)
}

// ---- Opening files ---------------------------------------------------------

const models = new Map<string, Promise<Model>>()
let workKey = ''
let ticket = 0
let asked = ''

export async function openFile(path: string, reload = false) {
  if (!MODEL.test(path)) { say(`Facet cannot open ${base(path)}`, true); return }
  const my = ++ticket
  asked = path
  busy.value = { text: `Opening ${base(path)}`, p: 0 }
  const reading = files.read(path, true)
  const past = files.history(path)
  past.catch(() => {})
  const around = files.models(path).catch(() => null)
  try {
    const f = await reading
    if (my !== ticket) return
    const key = `${path}|${f.id ?? f.mtime}|${f.size}`
    let shown = false
    const early = (e: Model) => {
      if (my !== ticket || reload) return
      shown = true
      compareTicket++
      clearCompare()
      viewer.setModel(e)
      requestAnimationFrame(() => requestAnimationFrame(() => host.shown()))
    }
    const m = await loadModel(main, { key, name: base(path), data: f.data, sibling: (r) => files.readSibling(path, r), renderer: viewer.r, early })
    if (my !== ticket) { disposeModel(m); return }
    const keepOld = reload ? oldId.value : null, keepNew = newId.value
    if (reload && model.value) m.up = model.value.up
    compareTicket++
    batch(() => {
      clearCompare()
      for (const [k, p] of models) if (!reload || k === workKey) { models.delete(k); p.then(disposeModel, () => {}) }
      models.set(key, Promise.resolve(m))
      workKey = key
      file.value = path
      model.value = m
      newId.value = WORK
      if (!reload) {
        repo.value = null; revisions.value = []; dirty.value = false; thumbs.value = {}; queue.length = 0
        set({ section: 'off', sectionAt: 0.5, wire: false, shade: m.textured ? 'original' : settings.value.shade === 'original' ? 'studio' : settings.value.shade })
      }
    })
    viewer.setModel(m, reload || shown)
    busy.value = null
    // One frame to draw it, then tell the window it can appear.
    requestAnimationFrame(() => requestAnimationFrame(() => host.shown()))
    around.then((t) => { if (my === ticket) tree.value = t })
    const history = loadHistory(past, my)
    attachBVH(main, m).catch(() => {})
    if (!reload) files.folder(path).then((l) => { if (my === ticket) siblings.value = l }).catch(() => {})
    if (keepOld) compare(keepOld, keepNew)
    await history
    if (reload && !keepOld && my === ticket) { say('Reloaded: the file changed on disk') }
  } catch (e) {
    if (my === ticket) { busy.value = null; say(clean(e), true); host.shown() }
  }
}
const clean = (e: unknown) => ((e as Error)?.message ?? 'Something went wrong while drawing').replace(/^Error invoking remote method '\w+': (Error: )?/, '')

async function loadHistory(past: Promise<History>, my: number) {
  let h: History
  try { h = await past } catch (e) { h = { repo: { ok: false, reason: 'no-repo', detail: clean(e), root: '', rel: '', branch: '' }, revisions: [], dirty: false } }
  if (my !== ticket) return
  batch(() => { repo.value = h.repo; revisions.value = h.revisions; dirty.value = h.dirty; truncated.value = !!h.truncated })
}

/** Lists the models again, for those that were added or removed since. */
export async function refreshTree() {
  const path = file.value, my = ticket
  if (!path || onGitHub(path)) return
  const past = files.history(path)
  const t = await files.models(path).catch(() => tree.value)
  if (my === ticket) tree.value = t
  const h = await past.catch(() => null)
  if (h && my === ticket && (h.dirty !== dirty.value || h.repo.branch !== repo.value?.branch || h.revisions[0]?.hash !== revisions.value[0]?.hash)) loadHistory(Promise.resolve(h), my)
}

/** Move to the next or previous model in the same folder. */
export function step(d: number) {
  const l = siblings.value, i = l.indexOf(asked)
  if (l.length > 1 && i >= 0) openFile(l[(i + d + l.length) % l.length])
}

function getModel(id: string): Promise<Model> {
  const key = id === WORK ? workKey : id
  let p = models.get(key)
  if (p) { models.delete(key); models.set(key, p); return p }
  p = (async () => {
    const r = revisions.value.find((x) => x.hash === id)
    if (r) {
      const root = repo.value!.root
      const data = await files.blob(root, r.blob)
      if (id !== oldId.value && id !== newId.value) throw new Error('No longer wanted')
      return loadModel(main, { key, name: base(r.path), data, sibling: (rel) => files.blobSibling(root, r.hash, r.path, rel), renderer: viewer.r })
    }
    const at = id === WORK ? file.value! : id
    const f = await files.read(at, false)
    return loadModel(main, { key, name: base(at), data: f.data, sibling: (rel) => files.readSibling(at, rel), renderer: viewer.r })
  })()
  models.set(key, p)
  p.catch(() => models.delete(key))
  // Keep a handful of versions ready for flipping back and forth.
  const inUse = new Set([workKey, oldId.value, newId.value, id])
  for (const k of [...models.keys()]) { if (models.size <= 6) break; if (!inUse.has(k)) { models.get(k)!.then(disposeModel, () => {}); models.delete(k) } }
  return p
}

// ---- Comparing ---------------------------------------------------------------

export function clearCompare() {
  batch(() => { oldId.value = null; oldModel.value = null; diff.value = null; regs.value = []; picked.value = -1; aligned.value = false; matDiff.value = [] })
  probes = {}
}

export function stopCompare() {
  const my = ++compareTicket
  const m = model.value
  clearCompare()
  busy.value = null
  viewer.setDiff(null, null)
  newId.value = WORK
  if (m) getModel(WORK).then((w) => { if (my !== compareTicket || model.value === w) return; w.up = m.up; model.value = w; viewer.setModel(w, true) }, (e) => say(clean(e), true))
}

let compareTicket = 0
const evicted = (e: unknown) => /evicted/.test((e as Error)?.message ?? '')

/** Compare `old` with `next`, which is the file on disk unless told otherwise. */
export async function compare(old: string, next: string = WORK, opt: { align?: boolean; fresh?: boolean } = {}): Promise<void> {
  const my = ++compareTicket
  oldId.value = old
  newId.value = next
  if (opt.fresh) { models.get(old)?.then(disposeModel, () => {}); models.delete(old) }
  const slow = window.setTimeout(() => { if (my === compareTicket && !busy.value) busy.value = { text: 'Loading that version', p: 0 } }, 120)
  try {
    let [a, b] = await Promise.all([getModel(old), getModel(next)])
    if (my !== compareTicket) return
    const run = async (retry = true): Promise<DiffResult> => {
      try {
        if (opt.align) {
          const m: number[] = diff.value?.rigid?.matrix ?? (await main.call('align', { a: a.key, b: b.key }))
          a = await moved(a, m)
        }
        const diag = Math.hypot(...b.stats.size) || 1
        return await main.call('diff', { a: a.key, b: b.key, tol: diag * 1e-5, clean: !settings.value.meshNoise }, [], (p) => { if (my === compareTicket && (busy.value || p < 0.8)) busy.value = { text: 'Comparing', p } })
      } catch (e) {
        // The worker drops old geometry to save memory; load it again once.
        if (!retry || !evicted(e)) throw e
        models.delete(old === WORK ? workKey : old); models.delete(next === WORK ? workKey : next)
        ;[a, b] = await Promise.all([getModel(old), getModel(next)])
        return run(false)
      }
    }
    const d = await run()
    if (my !== compareTicket) return
    const tol = noiseFloor(d)
    probes = {}
    a.up = b.up = model.value?.up ?? b.up
    batch(() => {
      if (model.value !== b) { model.value = b; viewer.setModel(b, true) }
      const s = settings.value
      if (s.shade === 'original' && !['swipe', 'side', 'blink'].includes(s.mode)) set({ shade: 'studio' })
      set({ tol, range: Math.max(d.maxDev, tol * 2), exaggerate: 1 })
      oldModel.value = a; aligned.value = !!opt.align
      matDiff.value = a.materials.length || b.materials.length ? materialChanges(a.materials, b.materials) : []
      diff.value = d; regs.value = findRegions(d, tol); picked.value = -1
    })
    viewer.setDiff(a, d)
    // Same geometry but other materials: show the materials, or the change would be invisible.
    if (matDiff.value.length && d.maxDev <= tol && a.scene && b.scene) set({ shade: 'original', mode: 'swipe' })
    attachBVH(main, a).catch(() => {}); attachBVH(main, b).catch(() => {})
  } catch (e) {
    if (my === compareTicket) { stopCompare(); say(clean(e), true) }
  } finally {
    clearTimeout(slow)
    if (my === compareTicket) busy.value = null
  }
}

async function moved(m: Model, mat: number[]): Promise<Model> {
  const key = m.key + '~moved'
  const o = await main.call('move', { from: m.key, key, m: mat })
  let scene = null
  if (m.scene) { scene = new Group(); const c = m.scene.clone(); scene.applyMatrix4(new Matrix4().fromArray(mat)); scene.add(c) }
  return { ...m, key, soup: o.soup, normals: o.normals, facets: o.facets, edges: o.edges, stats: o.stats, topo: o.topo, scene, bvh: null }
}

let regTimer = 0
export function setTolerance(tol: number) {
  const d = diff.value
  if (!d) return
  set({ tol, range: Math.max(d.maxDev, tol * 1.01) })
  clearTimeout(regTimer)
  regTimer = window.setTimeout(() => { if (diff.value) { regs.value = findRegions(diff.value, tol); picked.value = -1 } }, 120)
}

export function goRegion(i: number) {
  const l = regs.value
  if (!l.length) return
  picked.value = (i + l.length) % l.length
  viewer.focus(l[picked.value])
}

let probes: { a?: Probe; b?: Probe } = {}
/** Exact distance from a point on one version to the other version. */
export function measureAt(p: Vector3, on: Model): number | null {
  const a = oldModel.value, b = model.value
  if (!a || !b || !diff.value) return null
  const k = on.key === a.key ? 'b' : 'a'
  const m = k === 'a' ? a : b
  if (!m.bvh || !m.topo) return null
  const pr = (probes[k] ??= new Probe(m.topo as any, m.bvh))
  return pr.at(p.x, p.y, p.z)
}

// ---- Thumbnails ----------------------------------------------------------------

const queue: number[] = []
let working = false
const THUMB_LIMIT = 80 * 1024 * 1024
/** Versions on GitHub have to be downloaded first. */
const REMOTE_THUMB_LIMIT = 20 * 1024 * 1024

/** Ask for the picture of a revision; called when its card scrolls into view. */
export function wantThumb(i: number) {
  const r = revisions.value[i]
  if (!r || thumbs.value[r.hash] || queue.includes(i)) return
  queue.push(i)
  if (!working) work()
}

async function work() {
  working = true
  const my = ticket
  bg ??= new Pipe()
  const held = new Map<string, Model>()
  while (queue.length && my === ticket) {
    // Let the person's own request go first.
    while (busy.value) await new Promise((r) => setTimeout(r, 80))
    await viewer.quiet()
    const i = queue.shift()!
    const r = revisions.value[i], prev: Revision | undefined = revisions.value[i + 1]
    if (!r) continue
    const put = (t: Thumb) => { if (my === ticket) thumbs.value = { ...thumbs.value, [r.hash]: t } }
    const key = `t5${settings.value.smooth ? 's' : ''}-${r.blob}-${prev?.blob.slice(0, 16) ?? 'first'}`
    try {
      const [img, meta] = await Promise.all([host.cacheGet(key + '.webp'), host.cacheGet(key + '.json')])
      if (img && meta) { put({ ...JSON.parse(new TextDecoder().decode(meta)), url: URL.createObjectURL(new Blob([img as BlobPart], { type: 'image/webp' })) }); continue }
      const limit = onGitHub(file.value ?? '') ? REMOTE_THUMB_LIMIT : THUMB_LIMIT
      if (r.size > limit) { put({ add: 0, del: 0, moved: 0, places: 0, kind: 'skipped', note: 'Large file. Select it to load.' }); continue }
      const root = repo.value!.root
      const get = async (x: Revision) => {
        let m = held.get(x.blob)
        if (!m) { await viewer.quiet(); m = await loadModel(bg!, { key: x.blob, name: base(x.path), data: await files.blob(root, x.blob), sibling: (rel) => files.blobSibling(root, x.hash, x.path, rel), lite: true }); held.set(x.blob, m) }
        return m
      }
      const m = await get(r)
      let d: DiffResult | null = null, p: Model | null = null, places: Region[] = []
      if (prev && prev.size <= limit) {
        try {
          p = await get(prev)
          d = await bg.call<DiffResult>('diff', { a: p.key, b: m.key, tol: Math.hypot(...m.stats.size) * 1e-5, budget: 30_000 })
          await viewer.quiet()
          places = findRegions(d, noiseFloor(d))
        } catch { p = null; d = null /* the older version may not load; show this one alone */ }
      }
      if (my !== ticket) break
      const blob = await viewer.thumbnail(m, p, d, places)
      const t: Thumb = {
        add: d?.shown.added ?? 0, del: d?.shown.removed ?? 0, moved: d?.shown.moved ?? 0, places: places.length,
        kind: !prev ? 'first' : !d ? 'failed' : d.identical ? 'same' : places.length ? 'changed' : 'topo',
      }
      const data = new Uint8Array(await blob.arrayBuffer())
      host.cachePut(key + '.webp', data).then(() => host.cachePut(key + '.json', new TextEncoder().encode(JSON.stringify(t)))).catch(() => {})
      put({ ...t, url: URL.createObjectURL(blob) })
    } catch (e) {
      put({ add: 0, del: 0, moved: 0, places: 0, kind: 'failed', note: clean(e) })
    }
    // Only neighbours are reused, so two or three models are enough.
    while (held.size > 3) { const k = held.keys().next().value!; disposeModel(held.get(k)!); held.delete(k) }
  }
  for (const m of held.values()) disposeModel(m)
  working = false
  if (queue.length) work()
}

// ---- Pictures --------------------------------------------------------------------

export async function snapshot(copy: boolean, scale = 2, clear = false) {
  const c = viewer.canvas
  const w = Math.min(8192, Math.round(c.width * scale)), h = Math.round((w * c.height) / c.width)
  try {
    const b = await viewer.capture(w, h, clear)
    const data = new Uint8Array(await b.arrayBuffer())
    if (copy) { await host.copyImage(data); say('Picture copied') } else {
      const p = await host.saveImage(base(file.value ?? 'model').replace(/\.\w+$/, '') + '.png', data)
      if (p) say(`Saved ${base(p)}`)
    }
  } catch (e) { say(clean(e), true) }
}
