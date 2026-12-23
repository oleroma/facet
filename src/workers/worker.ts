import { MeshBVH } from 'three-mesh-bvh'
import { cornerNormals, featureEdges, soup, stats, topo, type Flat, type Topo } from '../engine/mesh'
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
  for (const v of flat.pos) if (!Number.isFinite(v)) { flat.pos = flat.pos.map((x) => (Number.isFinite(x) ? x : 0)); break }
  const t = topo(flat)
  if (!t.nT) throw new Error('This file has no triangles to show')
  const nrm = cornerNormals(flat, t)
  cache.set(key, { flat, topo: t, nrm, probe: null })
  while (cache.size > LIMIT) cache.delete(cache.keys().next().value!)
  const out = {
    soup: soup(flat), normals: nrm.slice(), edges: t.nT < 3_000_000 ? featureEdges(t) : new Float32Array(0), stats: stats(t),
    topo: lite ? null : { nV: t.nV, nT: t.nT, pos: t.pos.slice(), idx: t.idx.slice(), twin: t.twin.slice(), faceN: t.faceN.slice(), faceArea: t.faceArea.slice() },
  }
  const tr = [out.soup.buffer, out.normals.buffer, out.edges.buffer]
  if (out.topo) tr.push(out.topo.pos.buffer, out.topo.idx.buffer, out.topo.twin.buffer, out.topo.faceN.buffer, out.topo.faceArea.buffer)
  return [out, tr] as const
}

const ops: Record<string, (m: any, progress: (x: number) => void) => readonly [any, Transferable[]]> = {
  /** Parse a triangle format and prepare it in one go. */
  load({ key, ext, buf, lite }) {
    let extra: any = null, flat: Flat
    if (ext === 'stl') flat = parseSTL(buf)
    else if (ext === 'off') flat = parseOFF(buf)
    else {
      const r = parseOBJ(buf)
      flat = r.flat
      if (r.mtllib || r.color) extra = { pos: flat.pos, index: flat.index, nrm: flat.nrm, uv: r.uv, color: r.color, groups: r.groups, mtllib: r.mtllib }
    }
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
  diff({ a, b, tol, budget }, progress) {
    const A = touch(a), B = touch(b)
    const r = diff(A.topo, B.topo, A.nrm, B.nrm, { tol, budget, progress }, { get a() { return probe(A) }, get b() { return probe(B) } })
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
    const [out, tr] = ops[op](m, (p) => self.postMessage({ id, p }))
    ;(self as any).postMessage({ id, out }, [...new Set(tr)])
  } catch (err) {
    self.postMessage({ id, err: (err as Error).message })
  }
}
