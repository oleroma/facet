import { MeshBVH } from 'three-mesh-bvh'
import { soup, type Flat, type Topo } from '../engine/mesh'
import { align, apply, diff, makeBVH, Probe } from '../engine/diff'
import { parse, prepare } from '../engine/prepare'

interface Entry { flat: Flat; topo: Topo; nrm: Int16Array; probe: Probe | null }
const cache = new Map<string, Entry>()
const LIMIT = 6

function touch(key: string) {
  const e = cache.get(key)
  if (!e) throw new Error('evicted')
  cache.delete(key); cache.set(key, e)
  return e
}
const probe = (e: Entry) => (e.probe ??= new Probe(e.topo, makeBVH(e.topo)))

function prep(key: string, flat: Flat) {
  const { flat: f, topo: t, shape } = prepare(flat)
  cache.set(key, { flat: f, topo: t, nrm: shape.normals, probe: null })
  while (cache.size > LIMIT) cache.delete(cache.keys().next().value!)
  const out = {
    ...shape, normals: shape.normals.slice(),
    topo: { nV: t.nV, nT: t.nT, pos: t.pos.slice(), idx: t.idx.slice(), twin: t.twin.slice(), faceN: t.faceN.slice(), faceArea: t.faceArea.slice(), min: t.min, max: t.max, diag: t.diag },
  }
  const { topo: o } = out
  return [out, [out.soup, out.normals, out.facets, out.edges, o.pos, o.idx, o.twin, o.faceN, o.faceArea].map((x) => x.buffer as ArrayBuffer)] as const
}

/** Positions and one normal per face, without welding. */
function firstLook(flat: Flat) {
  const p = soup(flat), n = new Int16Array((p.length / 3) * 4)
  const min = [Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity]
  for (let i = 0, o = 0; i < p.length; i += 9, o += 12) {
    const ux = p[i + 3] - p[i], uy = p[i + 4] - p[i + 1], uz = p[i + 5] - p[i + 2], vx = p[i + 6] - p[i], vy = p[i + 7] - p[i + 1], vz = p[i + 8] - p[i + 2]
    const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx, l = 32767 / (Math.sqrt(x * x + y * y + z * z) || 1)
    for (let c = 0; c < 12; c += 4) { n[o + c] = x * l; n[o + c + 1] = y * l; n[o + c + 2] = z * l }
    for (let k = 0; k < 9; k++) { const v = p[i + k], a = k % 3; if (v < min[a]) min[a] = v; if (v > max[a]) max[a] = v }
  }
  return { soup: p, normals: n, min, max }
}

const ops: Record<string, (m: any, progress: (x: any, t?: Transferable[]) => void) => readonly [any, Transferable[]]> = {
  /** Parse a triangle format and prepare it in one go. */
  load({ key, ext, buf, early }, progress) {
    const { flat, obj: r } = parse(ext, buf)
    const extra = r && (r.mtllib || r.color) ? { pos: flat.pos, index: flat.index, nrm: flat.nrm, uv: r.uv, color: r.color, groups: r.groups, mtllib: r.mtllib } : null
    // Big files: send what can be drawn right away, and work out the rest after.
    if (early && flat.index.length > 900_000) { const f = firstLook(flat); progress(f, [f.soup.buffer, f.normals.buffer]) }
    const [o, tr] = prep(key, flat)
    return [{ ...o, extra }, tr]
  },
  prep({ key, flat }) { return prep(key, flat) },
  has({ key }) { return [cache.has(key), []] },
  bvh({ key }) {
    const s = MeshBVH.serialize(probe(touch(key)).bvh, { cloneBuffers: true } as any) as any
    s.index = null
    return [s, [...s.roots, ...(s.indirectBuffer ? [s.indirectBuffer.buffer] : [])]]
  },
  diff({ a, b, tol, budget, clean }, progress) {
    const A = touch(a), B = touch(b)
    const r = diff(A.topo, B.topo, A.nrm, B.nrm, { tol, budget, clean, progress }, { a: A.probe, b: B.probe })
    const tr = [r.a, r.b].flatMap((s) => Object.values(s).map((v) => (v as Float32Array).buffer as ArrayBuffer))
    return [r, tr]
  },
  align({ a, b }) { return [align(touch(a).topo, probe(touch(b))), []] },
  /** A moved copy of a prepared model, under a new key. */
  move({ from, key, m }) {
    const f = touch(from).flat
    const pos = new Float32Array(f.pos.length), nrm = f.nrm && new Float32Array(f.nrm.length)
    const r = [...m.slice(0, 12), 0, 0, 0, 1]
    for (let i = 0; i < pos.length; i += 3) {
      pos.set(apply(m, f.pos[i], f.pos[i + 1], f.pos[i + 2]), i)
      if (nrm) nrm.set(apply(r, f.nrm![i], f.nrm![i + 1], f.nrm![i + 2]), i)
    }
    return prep(key, { pos, index: f.index, nrm })
  },
}

self.onmessage = (e: MessageEvent) => {
  const { id, op, ...m } = e.data
  try {
    const [out, tr] = ops[op](m, (p, t = []) => (self as any).postMessage({ id, p }, t))
    ;(self as any).postMessage({ id, out }, [...new Set(tr)])
  } catch (err) {
    self.postMessage({ id, err: (err as Error).message })
  }
}
