import { MeshBVH } from 'three-mesh-bvh'
import { cornerNormals, facetNormals, featureEdges, soup, stats, topo, type Flat, type Topo } from '../engine/mesh'
import { align, apply, diff, makeBVH, Probe } from '../engine/diff'
import { parseOBJ, parseOFF, parseSTL } from '../engine/parse'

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

function prep(key: string, flat: Flat, lite: boolean) {
  // Anything times zero is zero, except infinity and what is not a number.
  let bad = 0
  for (let i = 0; i < flat.pos.length; i++) bad += flat.pos[i] * 0
  if (bad !== 0) flat.pos = flat.pos.map((x) => (Number.isFinite(x) ? x : 0))
  const t = topo(flat)
  if (!t.nT) throw new Error('This file has no triangles to show')
  const nrm = cornerNormals(flat, t)
  cache.set(key, { flat, topo: t, nrm, probe: null })
  while (cache.size > LIMIT) cache.delete(cache.keys().next().value!)
  const out = {
    soup: soup(flat), normals: nrm.slice(), facets: facetNormals(t), edges: t.nT < 3_000_000 ? featureEdges(t) : new Float32Array(0), stats: stats(t),
    topo: lite ? null : { nV: t.nV, nT: t.nT, pos: t.pos.slice(), idx: t.idx.slice(), twin: t.twin.slice(), faceN: t.faceN.slice(), faceArea: t.faceArea.slice(), min: t.min, max: t.max, diag: t.diag },
  }
  const tr = [out.soup.buffer, out.normals.buffer, out.facets.buffer, out.edges.buffer]
  if (out.topo) tr.push(out.topo.pos.buffer, out.topo.idx.buffer, out.topo.twin.buffer, out.topo.faceN.buffer, out.topo.faceArea.buffer)
  return [out, tr] as const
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
  load({ key, ext, buf, lite, early }, progress) {
    let extra: any = null, flat: Flat
    if (ext === 'stl') flat = parseSTL(buf)
    else if (ext === 'off') flat = parseOFF(buf)
    else {
      const r = parseOBJ(buf)
      flat = r.flat
      if (r.mtllib || r.color) extra = { pos: flat.pos, index: flat.index, nrm: flat.nrm, uv: r.uv, color: r.color, groups: r.groups, mtllib: r.mtllib }
    }
    // Big files: send what can be drawn right away, and work out the rest after.
    if (early && flat.index.length > 900_000) { const f = firstLook(flat); progress(f, [f.soup.buffer, f.normals.buffer]) }
    const [o, tr] = prep(key, flat, lite)
    return [{ ...o, extra }, tr]
  },
  prep({ key, flat, lite }) { return prep(key, flat, lite) },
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
    return prep(key, { pos, index: f.index, nrm }, false)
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
