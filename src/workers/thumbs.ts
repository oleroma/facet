// One of the workers that make the small pictures: reads two versions, compares them, and has the painter draw the newer one.
import { diff, noiseFloor, regions } from '../engine/diff'
import { loadShape } from '../engine/load'
import { parse, prepare, type Prepared } from '../engine/prepare'
import type { Commission } from './painter'
import type { Flat } from '../engine/mesh'

/** Triangles to spend on a comparison; more would not show at this size. */
const BUDGET = 8_000

export interface Version { key: string; up: 'y' | 'z'; ext: string; /** Left out where the worker still has it. */ buf?: ArrayBuffer; flat?: Flat }
export interface Order { id: number; now: Version; old: Version | null; smooth: boolean; /** The versions to keep after this. */ keep: string[] }
export interface Facts { add: number; del: number; moved: number; places: number; kind: 'first' | 'same' | 'topo' | 'changed' | 'failed' }
export type Answer = { id: number; facts: Facts; picture: ArrayBuffer } | { id: number; err: string }

const known = new Map<string, Prepared & { up: Version['up'] }>()
/** Versions that the painter has got from here. */
const painted = new Set<string>()
let painter: MessagePort

const noSiblings = () => Promise.reject(new Error('Not in this file'))

async function version(v: Version): Promise<Prepared & { up: Version['up'] }> {
  const have = known.get(v.key)
  if (have) return have
  const flat = v.flat ?? (['stl', 'off', 'obj'].includes(v.ext) ? parse(v.ext, v.buf!).flat : await loadShape(v.ext, v.buf!, noSiblings))
  const p = { ...prepare(flat), up: v.up }
  known.set(v.key, p)
  return p
}

/** Gives a version to the painter for good, except the normals, which the next comparison needs. */
function hand(key: string, p: Prepared & { up: Version['up'] }, give: Set<Transferable>): Commission['now'] {
  if (painted.has(key)) return { key }
  painted.add(key)
  const { soup, normals, facets, edges, stats } = p.shape
  for (const x of [soup, facets, edges]) give.add(x.buffer as ArrayBuffer)
  return { key, subject: { soup, normals, facets, edges, stats, up: p.up } }
}

async function make({ now, old, smooth, keep }: Order): Promise<{ facts: Facts; picture: ArrayBuffer }> {
  const drop = (wanted: string[]) => { for (const k of known.keys()) if (!wanted.includes(k)) { known.delete(k); painted.delete(k) } }
  drop([now.key, old?.key ?? ''])
  const b = await version(now)
  // The older version may not load; then the picture shows this one alone.
  const a = old && (await version(old).catch(() => null))
  const d = a && diff(a.topo, b.topo, a.shape.normals, b.shape.normals, { tol: Math.hypot(...b.shape.stats.size) * 1e-5, budget: BUDGET })
  const tol = d ? noiseFloor(d) : 0, places = d ? regions(d, tol) : []
  const facts: Facts = { add: d?.shown.added ?? 0, del: d?.shown.removed ?? 0, moved: d?.shown.moved ?? 0, places: places.length, kind: !old ? 'first' : !d ? 'failed' : d.identical ? 'same' : places.length ? 'changed' : 'topo' }
  const give = new Set<Transferable>()
  const work: Commission = { now: hand(now.key, b, give), change: null, smooth, keep }
  if (d && !d.identical) {
    work.change = { old: hand(old.key, a, give), sides: { a: d.a, b: d.b }, place: places[0], tol, maxDev: d.maxDev }
    for (const s of [d.a, d.b]) for (const x of Object.values(s)) give.add(x.buffer)
  }
  const picture = await new Promise<ArrayBuffer>((ok, no) => {
    painter.onmessage = (e) => ('err' in e.data ? no(new Error(e.data.err)) : ok(e.data.picture))
    painter.postMessage(work, [...give])
  })
  drop(keep)
  return { facts, picture }
}

self.onmessage = async (e: MessageEvent<Order | { painter: MessagePort }>) => {
  if ('painter' in e.data) { painter = e.data.painter; return }
  const { id } = e.data, answer = (a: Answer, t: Transferable[] = []) => (self as any).postMessage(a, t)
  try {
    const r = await make(e.data)
    answer({ id, ...r }, [r.picture])
  } catch (err) { answer({ id, err: (err as Error).message }) }
}
