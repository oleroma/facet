// Application state and the actions that change it. The interface only reads signals and calls these.
import { batch, computed, effect, signal } from '@preact/signals'
import { Matrix4, Group, Vector3 } from 'three'
import { host, type History, type Repo, type RepoChanges, type RepoModels, type Revision } from './host'
import { addressOf, explain, MODEL, onGitHub, placeOf, refName, repository } from './github'
import { files, isLocal, repoOf } from './files'
import { inZip, isZip, labelOf, onDisk, openArchive, rootOf, versionIn, zipPlace, type Archive } from './archive'
import { drop, keep, kept, shelf } from './shelf'
import { addressIn, matchIn } from './tree'
import * as thumbs from './thumbs'
import { attachBVH, disposeModel, loadModel, materialChanges } from './engine/load'
import { Pipe } from './engine/pool'
import type { Model } from './engine/model'
import { noiseFloor, Probe, regions as findRegions, type DiffResult, type Region } from './engine/diff'
import type { Viewer, ViewSettings } from './view/viewer'

export const WORK = 'work'
export const base = (p: string) => p.split(/[\\/]/).pop()!
/** A short name for one side of a comparison. */
export const sideName = (id: string) => (id === WORK ? currentName() : revisions.value.find((r) => r.hash === id)?.hash.slice(0, 7) ?? placeName(id) ?? base(id))
const currentName = () => placeName(file.value ?? '') ?? 'Current file'
/** What to call a version by where it is, unless it is a file of its own. */
const placeName = (id: string) => (onGitHub(id) ? refName(placeOf(id).ref) : inZip(id) ? labelOf(id) : null)

/** What a comparison needs and nothing else. It is also the fastest to draw: no shadows, and a few passes once the view is still. */
export const CLEAN = { msaa: 4, samples: 8, scale: 1, ao: 0, shadow: false, diffPoints: false, travel: false, pins: false, xrayChanges: false }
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

const LOOK = 3
const saved = (() => {
  try {
    const s = JSON.parse(localStorage.getItem('view') ?? '{}')
    // Settings kept by a version from before the clean look would bring the old one back.
    if (!(s.look >= 2)) for (const k in CLEAN) delete s[k]
    // Until 3, the clean look did not refine a still picture.
    if (s.look === 2 && s.samples === 1) delete s.samples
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
/** Windows without room for the picture and three panels. */
export const NARROW = matchMedia('(max-width: 1100px)')
export const panel = signal<Panels>((() => {
  const first = { tree: !SMALL.matches, history: true, view: false }
  try { return { ...first, ...JSON.parse(localStorage.getItem('panels') ?? '{}') } } catch { return first }
})())
effect(() => { try { localStorage.setItem('panels', JSON.stringify(panel.value)) } catch { /* fine */ } })
/** The models of the open file's repository, or null when it is in none. */
export const tree = signal<RepoModels | null>(null)
/** A repository or a zip that is on its way into the panel, or could not get there. */
export const opening = signal<{ name: string; /** Its name on GitHub. */ repo?: string; error?: string; again?: () => void } | null>(null)
/** The clone that the panel shows, and its name on GitHub. */
const clone = signal<{ root: string; name: string } | null>(null)
/** The name on GitHub of the repository in the panel. */
export const slug = computed(() => { const t = tree.value; return !t ? null : onGitHub(t.root) ? placeOf(t.root).repo : clone.value?.root === t.root ? clone.value.name : null })
export type Tab = 'files' | 'pulls' | 'releases' | 'builds'
export const tab = signal<Tab>('files')
/** The open file's path in the tree. */
export const treeAt = computed(() => tree.value?.paths.find((p) => addressIn(tree.value!.root, p) === file.value) ?? (repo.value?.root === tree.value?.root ? repo.value?.rel : undefined))
/** Which of them are not as they were last committed. It comes after the list, because git may have to read big files for it. */
export const changes = signal<RepoChanges | null>(null)
export const siblings = signal<string[]>([])
export const comparing = computed(() => !!diff.value)

export let viewer: Viewer
export const setViewer = (v: Viewer) => { viewer = v; thumbs.setOccupied(() => v.controls.busy || !!busy.peek()); effect(() => v.apply(settings.value)) }

const main = new Pipe()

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
/** Counts what was asked to show in the panel. */
let treeTicket = 0
const WEB = 'https://github.com/'

export async function openFile(path: string, reload = false) {
  if (!MODEL.test(path)) { say(`Facet cannot open ${base(path)}`, true); return }
  const my = ++ticket
  asked = path
  busy.value = { text: `Opening ${base(path)}`, p: 0 }
  const reading = files.read(path, true)
  const past = files.history(path)
  past.catch(() => {})
  // Models of releases, builds and pull requests leave the panel on the repository they belong to.
  const stays = !!slug.value && repoOf(path) === slug.value, mine = stays ? treeTicket : ++treeTicket
  const around = stays ? null : files.models(path).catch(() => null)
  if (!stays) opening.value = null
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
        repo.value = null; revisions.value = []; dirty.value = false; thumbs.clearThumbs()
        set({ section: 'off', sectionAt: 0.5, wire: false, shade: m.textured ? 'original' : settings.value.shade === 'original' ? 'studio' : settings.value.shade })
      }
    })
    viewer.setModel(m, reload || shown)
    busy.value = null
    // One frame to draw it, then tell the window it can appear.
    requestAnimationFrame(() => requestAnimationFrame(() => host.shown()))
    around?.then((t) => { if (mine === treeTicket) tree.value = t })
    if (!isLocal(path)) host.showing(base(path)).catch(() => {})
    loadChanges(path)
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
  try { h = await past } catch (e) { h = { repo: { ok: false, reason: 'failed', detail: clean(e), root: '', rel: '', branch: '' }, revisions: [], dirty: false } }
  if (my !== ticket) return
  if (h.repo.ok && h.repo.web && !onGitHub(h.repo.root)) clone.value = { root: h.repo.root, name: h.repo.web.slice(WEB.length) }
  batch(() => { repo.value = h.repo; revisions.value = h.revisions; dirty.value = h.dirty; truncated.value = !!h.truncated })
}

let changesTicket = 0
async function loadChanges(path: string) {
  if (!isLocal(path)) return
  const my = ++changesTicket
  const c = await files.changes(path).catch(() => null)
  if (my === changesTicket) changes.value = c
}

/** Lists the models again, for those that were added or removed since. */
export async function refreshTree() {
  const path = file.value, my = ticket
  if (!path || !isLocal(path) || !tree.value || !isLocal(tree.value.root)) return
  loadChanges(path)
  const past = files.history(path)
  const t = await files.models(path).catch(() => tree.value)
  if (my === ticket && t) tree.value = t
  const h = await past.catch(() => null)
  if (h && my === ticket && (h.dirty !== dirty.value || h.repo.branch !== repo.value?.branch || h.revisions[0]?.hash !== revisions.value[0]?.hash)) loadHistory(Promise.resolve(h), my)
}

// ---- Repositories on GitHub and zips ------------------------------------------

/** What the app remembers of the repository in the panel: its branch and the model that was open in it. */
effect(() => {
  const t = tree.value
  if (!t || !onGitHub(t.root)) return
  const { repo: name, ref } = placeOf(t.root), path = treeAt.value
  // Reading the list here would run this again after every change to it.
  queueMicrotask(() => keep({ name, ref, path }))
})

/** Opens a side panel. Without room for both, the repository and the settings take turns. */
export function showPanel(k: 'tree' | 'view') {
  const other = k === 'tree' ? 'view' : 'tree', p = panel.value
  panel.value = { ...p, [k]: true, [other]: p[other] && !NARROW.matches && !SMALL.matches }
}
const showTree = () => showPanel('tree')

/** Shows a repository in the panel, with this model of it or the one that was open there last. */
export async function openRepo(name: string, at: { ref?: string; path?: string } = {}): Promise<boolean> {
  const mine = ++treeTicket, was = kept(name)
  opening.value = { name: name.split('/')[1], repo: name }
  try {
    let ref = at.ref ?? was?.ref ?? (await repository(name)).branch
    let t = await files.models(addressOf({ repo: name, ref, path: '' })).catch(async (e) => {
      // The branch may have been deleted since.
      if (at.ref || !was || explain(e).status !== 404) throw e
      ref = (await repository(name)).branch
      return files.models(addressOf({ repo: name, ref, path: '' }))
    })
    if (mine !== treeTicket) return false
    const path = at.path ?? (was?.ref === ref ? was.path : undefined)
    batch(() => { tree.value = t; opening.value = null })
    if (path && (at.path || t!.paths.includes(path))) await openFile(addressOf({ repo: name, ref, path })); else showTree()
    return true
  } catch (e) {
    if (mine !== treeTicket) return false
    showTree()
    opening.value = { name: name.split('/')[1], repo: name, error: explain(e).message, again: () => openRepo(name, at) }
    return false
  }
}
export const forgetRepo = drop

/** At the start, back to the repository that was open last, unless something else was opened meanwhile. */
export function goHome(name = shelf.value[0]?.name) { if (name && !file.value && !asked && !opening.value && !tree.value) return openRepo(name) }

/** Opens a model, or a zip of them, from this device. */
export const open = (path: string) => (isZip(path) ? openZip(path) : openFile(path))

/** Shows what is in a zip on this device. The open model stays, to compare it with one of these. */
async function openZip(path: string) {
  const zip = onDisk(path), mine = ++treeTicket
  opening.value = { name: zip.file }
  try {
    const paths = await openArchive(zip)
    if (mine !== treeTicket) return
    if (!paths.length) throw new Error('This zip has no 3D models')
    batch(() => { tree.value = { root: rootOf(zip.source), paths }; opening.value = null; tab.value = 'files'; showTree() })
    if (paths.length === 1 && !model.value) openFile(addressIn(rootOf(zip.source), paths[0]))
  } catch (e) { if (mine === treeTicket) { opening.value = null; say(clean(e), true) } }
}

/** The open model's path, for finding it in a zip. */
export const openPath = computed(() => { const f = file.value; return !f ? null : treeAt.value ?? (onGitHub(f) ? placeOf(f).path : inZip(f) ? zipPlace(f).path : base(f)) })
/** A zip in which the open model has to be pointed out, and the models that may be it. */
export const choosing = signal<{ zip: Archive; paths: string[]; close: string[] } | null>(null)

/** Compares the open model with the one in a zip that has its name, or asks which one it is. */
export async function compareIn(zip: Archive) {
  try {
    const paths = await openArchive(zip)
    if (!paths.length) throw new Error('This zip has no 3D models')
    const { sure, close } = matchIn(paths, openPath.value!)
    if (sure) compare(addressIn(rootOf(zip.source), sure)); else choosing.value = { zip, paths, close }
  } catch (e) { say(clean(e), true) }
}
/** Compares the open model with a file on this device, or with the same model in a zip. */
export const compareWith = (path: string) => (isZip(path) ? compareIn(onDisk(path)) : compare(path, WORK, { fresh: true }))

/** A picture of a model in a zip. */
export const zipPicture = async (address: string) => thumbs.picture(rootOf(zipPlace(address).source), await versionIn(address), settings.value.smooth)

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

/** Ask for the picture of a revision; called when its card comes near the screen. */
export function wantThumb(i: number) {
  const l = revisions.value
  if (l[i]) thumbs.wantThumb(repo.value!.root, l[i], l[i + 1], settings.value.smooth)
}

/** Have the pictures of every version of every model in this repository ready before they are needed. */
export function prepareRepo() {
  const t = tree.value
  if (!t || !isLocal(t.root)) return
  // The open model first: its versions are the most likely to be looked at next.
  const at = treeAt.value
  thumbs.prepareRepo(t.root, at ? [at, ...t.paths.filter((p) => p !== at)] : t.paths, settings.value.smooth)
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
