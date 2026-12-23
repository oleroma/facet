// The mesh diff.
//
// Two questions are answered separately, because they have different answers:
//
//   1. Topology: which vertex and face of the old mesh is which of the new one?
//      Vertices pair up by position; edited ones are then found by walking outward
//      from paired neighbours, so a dragged vertex is "moved", not "deleted + added".
//   2. Shape: how far is each point of one surface from the other surface?
//      Faces that did not pair up unchanged are finely subdivided and measured, so a
//      hole in the middle of one big triangle shows as a hole, and a re-triangulated
//      flat face shows as no change at all.
import { BufferAttribute, BufferGeometry, Vector3 } from 'three'
import { MeshBVH } from 'three-mesh-bvh'
import { EdgeMap, facetNormals, Features, hash3, shells, tableSize, type Topo } from './mesh'

export const KIND = { fresh: 0, moved: 1, topo: 2 } as const

export interface Side {
  /** Corners (soup order) of faces that are identical in both versions. */
  same: Uint32Array
  /** Subdivided triangles of every other face, unshared corners. */
  pos: Float32Array
  nrm: Float32Array
  /** Normal of the original triangle. */
  face: Float32Array
  /** Signed distance to the other surface: above 0 is outside it. */
  dev: Float32Array
  /** Where this point is on the other version. */
  to: Float32Array
  /** 1 where the face has a counterpart that only moved. */
  paired: Uint8Array
  /** Changed edges: two points each, with the size of the change at the edge. */
  edges: Float32Array
  edgeTo: Float32Array
  edgeVal: Float32Array
  /** Changed vertices. */
  points: Float32Array
  pointTo: Float32Array
  pointVal: Float32Array
  pointKind: Uint8Array
}

export interface Counts {
  vSame: number; vMoved: number; vAdded: number; vRemoved: number
  fSame: number; fMoved: number; fAdded: number; fRemoved: number
}

export interface DiffResult {
  a: Side
  b: Side
  counts: Counts
  /** Largest surface distance in either direction. */
  maxDev: number
  /** Largest distance between a vertex and its counterpart. */
  maxMove: number
  diag: number
  /** Size of a voxel when grouping changes into places. */
  cell: number
  /** Set when the whole model was only moved or turned. */
  rigid: { move: [number, number, number]; angle: number; matrix: number[] } | null
  /** Faces that differ in shape, leaving out those that only got other triangles, and the share of the new surface that is unchanged. */
  shown: { added: number; removed: number; moved: number; same: number }
  /** Set when the model was meshed again: differences below this may come from the triangles alone. */
  noise: number
  identical: boolean
  /** Nothing paired up at all: these are probably different models. */
  unrelated: boolean
  ms: number
}

export function makeBVH(t: Topo) {
  const g = new BufferGeometry()
  g.setAttribute('position', new BufferAttribute(t.pos, 3))
  g.setIndex(new BufferAttribute(t.idx, 1))
  return new MeshBVH(g, { indirect: true, maxLeafSize: 8 } as any)
}

/** Closest point and signed distance to a mesh. */
export class Probe {
  bvh: MeshBVH
  private vn: Float32Array
  private p = new Vector3()
  private hit = { point: new Vector3(), distance: 0, faceIndex: 0 }
  x = 0; y = 0; z = 0
  /** Facet error per vertex, if it matters, and its value at the last closest point. */
  slack: Float32Array | null = null
  s = 0
  constructor(public t: Topo, bvh?: MeshBVH) {
    this.bvh = bvh ?? makeBVH(t)
    // Angle-weighted vertex normals give the right sign next to corners.
    const vn = (this.vn = new Float32Array(t.nV * 3))
    const P = t.pos
    for (let c = 0; c < t.idx.length; c++) {
      const a = t.idx[c] * 3, b = t.idx[EdgeMap.nxt(c)] * 3, d = t.idx[EdgeMap.prv(c)] * 3
      const ux = P[b] - P[a], uy = P[b + 1] - P[a + 1], uz = P[b + 2] - P[a + 2]
      const vx = P[d] - P[a], vy = P[d + 1] - P[a + 1], vz = P[d + 2] - P[a + 2]
      const l = Math.hypot(ux, uy, uz) * Math.hypot(vx, vy, vz)
      if (!l) continue
      const w = Math.acos(Math.max(-1, Math.min(1, (ux * vx + uy * vy + uz * vz) / l)))
      const f = Math.floor(c / 3) * 3
      vn[a] += t.faceN[f] * w; vn[a + 1] += t.faceN[f + 1] * w; vn[a + 2] += t.faceN[f + 2] * w
    }
  }
  /** Signed distance; the closest point is left in x, y, z. */
  at(x: number, y: number, z: number, limit = Infinity): number {
    const p = this.p.set(x, y, z)
    let r = this.bvh.closestPointToPoint(p, this.hit as any, 0, limit)
    if (!r) r = this.bvh.closestPointToPoint(p, this.hit as any)
    this.s = 0
    if (!r) { this.x = x; this.y = y; this.z = z; return 0 }
    const q = r.point
    this.x = q.x; this.y = q.y; this.z = q.z
    const d = r.distance
    if (d === 0) return 0
    const S = this.slack
    const t = this.t, P = t.pos, f = r.faceIndex
    const ia = t.idx[f * 3], ib = t.idx[f * 3 + 1], ic = t.idx[f * 3 + 2]
    const a = ia * 3, b = ib * 3, c = ic * 3
    const e0x = P[b] - P[a], e0y = P[b + 1] - P[a + 1], e0z = P[b + 2] - P[a + 2]
    const e1x = P[c] - P[a], e1y = P[c + 1] - P[a + 1], e1z = P[c + 2] - P[a + 2]
    const qx = q.x - P[a], qy = q.y - P[a + 1], qz = q.z - P[a + 2]
    const d00 = e0x * e0x + e0y * e0y + e0z * e0z, d01 = e0x * e1x + e0y * e1y + e0z * e1z, d11 = e1x * e1x + e1y * e1y + e1z * e1z
    const d20 = qx * e0x + qy * e0y + qz * e0z, d21 = qx * e1x + qy * e1y + qz * e1z
    const den = d00 * d11 - d01 * d01
    let nx = t.faceN[f * 3], ny = t.faceN[f * 3 + 1], nz = t.faceN[f * 3 + 2]
    if (den > 0) {
      const v = (d11 * d20 - d01 * d21) / den, w = (d00 * d21 - d01 * d20) / den, u = 1 - v - w
      const E = 1e-4
      if (S) this.s = Math.max(0, S[ia] * u + S[ib] * v + S[ic] * w)
      const zu = u < E, zv = v < E, zw = w < E
      const vert = zv && zw ? ia : zu && zw ? ib : zu && zv ? ic : -1
      if (vert >= 0) { nx = this.vn[vert * 3]; ny = this.vn[vert * 3 + 1]; nz = this.vn[vert * 3 + 2] }
      else if (zu || zv || zw) {
        const o = t.twin[f * 3 + (zw ? 0 : zu ? 1 : 2)]
        if (o >= 0) { const g = Math.floor(o / 3) * 3; nx += t.faceN[g]; ny += t.faceN[g + 1]; nz += t.faceN[g + 2] }
      }
    }
    return (x - q.x) * nx + (y - q.y) * ny + (z - q.z) * nz >= 0 ? d : -d
  }
}

/** How many facet errors two surfaces may be apart and still count as the same curve. */
const FACET = 2

/**
 * How far the flat triangles around each vertex are from the smooth surface they stand for.
 *
 * Exporting a curved surface again gives other triangles, and the two sets differ by about this much
 * everywhere although the design did not change. Sharp edges are not taken for curves, so flat faces have none.
 */
export function facetError(t: Topo): Float32Array {
  const out = new Float32Array(t.nV), curved: number[] = []
  const cos = Math.cos((40 * Math.PI) / 180), N = t.faceN, P = t.pos
  for (let h = 0; h < t.idx.length; h++) {
    const o = t.twin[h]
    if (o < h) continue
    const f = Math.floor(h / 3), g = Math.floor(o / 3)
    const dot = N[f * 3] * N[g * 3] + N[f * 3 + 1] * N[g * 3 + 1] + N[f * 3 + 2] * N[g * 3 + 2]
    if (dot > 0.9999999 || dot < cos) continue
    const u = t.idx[h], v = t.idx[EdgeMap.nxt(h)]
    const l = Math.hypot(P[u * 3] - P[v * 3], P[u * 3 + 1] - P[v * 3 + 1], P[u * 3 + 2] - P[v * 3 + 2])
    // The narrower face is the one that follows the curve; the other may be a flat face it runs into.
    const w = l > 0 ? (2 * Math.min(t.faceArea[f], t.faceArea[g])) / l : 0
    const sag = (w / 2) * Math.tan(Math.acos(Math.min(1, dot)) / 4)
    if (sag > out[u]) out[u] = sag
    if (sag > out[v]) out[v] = sag
    curved.push(u, v)
  }
  // Slivers along a cut are narrower than the curve they lie on, so take the largest value nearby.
  for (let ring = 0; ring < 3; ring++) {
    const last = out.slice()
    for (let i = 0; i < curved.length; i += 2) {
      const u = curved[i], v = curved[i + 1]
      if (last[u] > out[v]) out[v] = last[u]
      if (last[v] > out[u]) out[u] = last[v]
    }
  }
  return out
}

/** Unique positions looked up with a small tolerance. */
class PointGrid {
  private head: Int32Array
  private next: Int32Array
  private mask: number
  constructor(private pos: Float32Array, private o: number[], private cell: number) {
    const n = pos.length / 3
    const size = tableSize(n)
    this.mask = size - 1
    this.head = new Int32Array(size).fill(-1)
    this.next = new Int32Array(n)
    for (let i = 0; i < n; i++) {
      const k = this.key(this.c(pos[i * 3], 0), this.c(pos[i * 3 + 1], 1), this.c(pos[i * 3 + 2], 2))
      this.next[i] = this.head[k]; this.head[k] = i
    }
  }
  private c(v: number, k: number) { return Math.floor((v - this.o[k]) / this.cell) }
  private key(a: number, b: number, c: number) { return hash3(a, b, c) & this.mask }
  nearest(x: number, y: number, z: number, eps: number): number {
    const P = this.pos
    const x0 = this.c(x - eps, 0), x1 = this.c(x + eps, 0), y0 = this.c(y - eps, 1), y1 = this.c(y + eps, 1), z0 = this.c(z - eps, 2), z1 = this.c(z + eps, 2)
    let best = -1, bd = eps * eps
    for (let i = x0; i <= x1; i++) for (let j = y0; j <= y1; j++) for (let k = z0; k <= z1; k++)
      for (let q = this.head[this.key(i, j, k)]; q >= 0; q = this.next[q]) {
        const dx = P[q * 3] - x, dy = P[q * 3 + 1] - y, dz = P[q * 3 + 2] - z
        const d = dx * dx + dy * dy + dz * dz
        if (d < bd || (d === bd && (best < 0 || q < best))) { bd = d; best = q }
      }
    return best
  }
}

/** Pair vertices of two meshes. Returns for each old vertex its new one, or -1. */
export function pairVertices(A: Topo, B: Topo, eps: number): { ab: Int32Array; ba: Int32Array; exact: Uint8Array } {
  const ab = new Int32Array(A.nV).fill(-1)
  const ba = new Int32Array(B.nV).fill(-1)
  const exact = new Uint8Array(A.nV)
  const link = (a: number, b: number) => { ab[a] = b; ba[b] = a }
  const near = (a: number, b: number) => {
    const x = A.pos[a * 3] - B.pos[b * 3], y = A.pos[a * 3 + 1] - B.pos[b * 3 + 1], z = A.pos[a * 3 + 2] - B.pos[b * 3 + 2]
    return x * x + y * y + z * z <= eps * eps
  }

  // Same faces in the same order: the exporter kept the mesh, so trust the order.
  const byOrder = (fa: ArrayLike<number> | null, fb: ArrayLike<number> | null, n: number) => {
    const m = new Map<number, number>(), r = new Map<number, number>()
    let bad = 0
    const lim = n * 3 * 0.002
    for (let f = 0; f < n; f++) for (let k = 0; k < 3; k++) {
      const a = A.idx[(fa ? fa[f] : f) * 3 + k], b = B.idx[(fb ? fb[f] : f) * 3 + k]
      const x = m.get(a), y = r.get(b)
      if (x === undefined && y === undefined) { m.set(a, b); r.set(b, a) }
      else if (x !== b || y !== a) { if (++bad > lim) return null }
    }
    return m
  }
  const whole = A.nT === B.nT && A.nT > 0 ? byOrder(null, null, A.nT) : null
  if (whole) {
    for (const [a, b] of whole) link(a, b)
    for (let a = 0; a < A.nV; a++) if (ab[a] >= 0 && near(a, ab[a])) exact[a] = 1
    return { ab, ba, exact }
  }

  const grid = new PointGrid(B.pos, B.min, eps * 4)
  for (let a = 0; a < A.nV; a++) {
    const b = grid.nearest(A.pos[a * 3], A.pos[a * 3 + 1], A.pos[a * 3 + 2], eps)
    if (b >= 0 && ba[b] < 0) { link(a, b); exact[a] = 1 }
  }

  // Pieces that touch nothing paired: a part that was moved as a whole. Match by size and order.
  const sa = shells(A), sb = shells(B)
  if (sa.count > 1 || sb.count > 1) {
    const collect = (t: Topo, s: { label: Int32Array; count: number }, m: Int32Array) => {
      const faces: number[][] = Array.from({ length: s.count }, () => [])
      const hit = new Uint32Array(s.count), area = new Float64Array(s.count)
      for (let f = 0; f < t.nT; f++) {
        const l = s.label[f]
        faces[l].push(f); area[l] += t.faceArea[f]
        for (let k = 0; k < 3; k++) if (m[t.idx[f * 3 + k]] >= 0) hit[l]++
      }
      // A moved piece can land on a few of its old points by chance; that does not pin it down.
      faces.forEach((x, i) => { hit[i] = hit[i] > x.length * 3 * 0.3 ? 1 : 0 })
      return { faces, hit, area }
    }
    const ca = collect(A, sa, ab), cb = collect(B, sb, ba)
    const pool = new Map<number, number[]>()
    cb.faces.forEach((f, i) => { if (!cb.hit[i]) pool.set(f.length, [...(pool.get(f.length) ?? []), i]) })
    ca.faces.forEach((f, i) => {
      if (ca.hit[i]) return
      const c = pool.get(f.length)
      if (!c || c.length > 500) return
      for (let j = 0; j < c.length; j++) {
        if (Math.abs(cb.area[c[j]] - ca.area[i]) > 0.02 * ca.area[i]) continue
        const m = byOrder(f, cb.faces[c[j]], f.length)
        if (!m) continue
        for (const [a, b] of m) {
          if (ab[a] >= 0) { ba[ab[a]] = -1; exact[a] = 0 }
          if (ba[b] >= 0) { ab[ba[b]] = -1; exact[ba[b]] = 0 }
          link(a, b)
          if (near(a, b)) exact[a] = 1
        }
        c.splice(j, 1)
        break
      }
    })
  }

  // Walk outward from paired edges: across the same edge, the opposite vertices correspond.
  const grown: number[] = []
  const queue: number[] = []
  for (let h = 0; h < A.idx.length; h++) queue.push(h)
  const maxStep = A.diag * 0.35
  for (let q = 0; q < queue.length; q++) {
    const h = queue[q]
    const u = A.idx[h], v = A.idx[EdgeMap.nxt(h)], w = A.idx[EdgeMap.prv(h)]
    if (ab[w] >= 0) continue
    const u2 = ab[u], v2 = ab[v]
    if (u2 < 0 || v2 < 0) continue
    const g = B.edges.find(u2, v2)
    if (g < 0) continue
    const w2 = B.idx[EdgeMap.prv(g)]
    if (ba[w2] >= 0) continue
    if (Math.hypot(A.pos[w * 3] - B.pos[w2 * 3], A.pos[w * 3 + 1] - B.pos[w2 * 3 + 1], A.pos[w * 3 + 2] - B.pos[w2 * 3 + 2]) > maxStep) continue
    link(w, w2)
    grown.push(w)
    // Revisit the two edges this vertex completes, in this face and its neighbours.
    for (const e of [EdgeMap.nxt(h), EdgeMap.prv(h)]) { queue.push(e); const o = A.twin[e]; if (o >= 0) queue.push(o) }
  }
  if (grown.length) {
    // Keep a guess only if most faces around it exist on both sides.
    const tot = new Uint16Array(A.nV), ok = new Uint16Array(A.nV)
    for (let f = 0; f < A.nT; f++) {
      const a = A.idx[f * 3], b = A.idx[f * 3 + 1], c = A.idx[f * 3 + 2]
      const good = findFace(B, ab[a], ab[b], ab[c]) >= 0 ? 1 : 0
      tot[a]++; tot[b]++; tot[c]++
      ok[a] += good; ok[b] += good; ok[c] += good
    }
    for (const a of grown) if (ok[a] * 2 <= tot[a]) { ba[ab[a]] = -1; ab[a] = -1 }
  }
  return { ab, ba, exact }
}

function findFace(t: Topo, a: number, b: number, c: number): number {
  if (a < 0 || b < 0 || c < 0) return -1
  for (let h = t.edges.find(a, b); h >= 0; h = t.edges.find(a, b, h)) if (t.idx[EdgeMap.prv(h)] === c) return Math.floor(h / 3)
  return -1
}

class F32 {
  a: Float32Array
  n = 0
  constructor(cap = 1 << 14) { this.a = new Float32Array(cap) }
  push(...v: number[]) {
    if (this.n + v.length > this.a.length) { const b = new Float32Array(this.a.length * 2); b.set(this.a); this.a = b }
    for (let i = 0; i < v.length; i++) this.a[this.n++] = v[i]
  }
  done() { return this.a.slice(0, this.n) }
}

/** Differences up to this size are not worth showing: rounding, or the triangles of a model that was meshed again. */
export const noiseFloor = (r: Pick<DiffResult, 'diag' | 'noise'>) => Math.max(r.diag * 1e-5, r.noise)

/** A high value of the facet error on the curved parts, leaving out a few extreme ones. */
function typical(slack: Float32Array) {
  const v = slack.filter((x) => x > 0).sort()
  return v[Math.floor(v.length * 0.9)] ?? 0
}

export interface DiffOptions {
  /** Distances up to this are noise. */
  tol: number
  /** Triangles to spend per side on measuring changed faces. */
  budget?: number
  /** Leave out differences that come from new triangles on an unchanged curve. On unless set to false. */
  clean?: boolean
  progress?: (done: number) => void
}

export function diff(A: Topo, B: Topo, nrmA: Int16Array, nrmB: Int16Array, opt: DiffOptions, probes?: { a?: Probe; b?: Probe }): DiffResult {
  const t0 = performance.now()
  const diag = Math.max(A.diag, B.diag)
  const eps = Math.max(diag * 1e-6, 1e-12)
  const { ab, ba, exact } = pairVertices(A, B, eps)
  opt.progress?.(0.15)
  const exactB = new Uint8Array(B.nV)
  for (let a = 0; a < A.nV; a++) if (exact[a]) exactB[ab[a]] = 1

  // Face status: 0 same, 1 moved with a counterpart, 2 no counterpart.
  const stA = new Uint8Array(A.nT).fill(2), stB = new Uint8Array(B.nT).fill(2)
  for (let f = 0; f < A.nT; f++) {
    const a = A.idx[f * 3], b = A.idx[f * 3 + 1], c = A.idx[f * 3 + 2]
    const g = findFace(B, ab[a], ab[b], ab[c])
    if (g < 0) continue
    const s = exact[a] && exact[b] && exact[c] ? 0 : 1
    stA[f] = s; stB[g] = s
  }
  let moved = 0, lone = 0
  for (const s of stA) { if (s === 1) moved++; else if (s === 2) lone++ }
  for (const s of stB) if (s === 2) lone++
  const none = !moved && !lone
  const pa = none ? null : probes?.a ?? new Probe(A)
  const pb = none ? null : probes?.b ?? new Probe(B)
  // Unless nearly every face kept its counterpart, the model was meshed again, at least in part,
  // and curved surfaces differ by their facets.
  const remeshed = opt.clean !== false && lone > 0 && moved <= lone * 4
  const sa = remeshed ? facetError(A) : null, sb = remeshed ? facetError(B) : null
  if (pa) pa.slack = sa
  if (pb) pb.slack = sb
  if (sa && pb) {
    // A vertex that only slid along the curve is another vertex of the same surface, not one that moved.
    for (let a = 0; a < A.nV; a++) {
      if (ab[a] < 0 || exact[a]) continue
      if (Math.abs(pb.at(A.pos[a * 3], A.pos[a * 3 + 1], A.pos[a * 3 + 2])) <= FACET * (sa[a] + pb.s)) { ba[ab[a]] = -1; ab[a] = -1 }
    }
    const recheck = (t: Topo, st: Uint8Array, m: Int32Array) => { for (let f = 0; f < t.nT; f++) if (st[f] === 1 && (m[t.idx[f * 3]] < 0 || m[t.idx[f * 3 + 1]] < 0 || m[t.idx[f * 3 + 2]] < 0)) st[f] = 2 }
    recheck(A, stA, ab); recheck(B, stB, ba)
  }
  const counts: Counts = { vSame: 0, vMoved: 0, vAdded: 0, vRemoved: 0, fSame: 0, fMoved: 0, fAdded: 0, fRemoved: 0 }
  for (let a = 0; a < A.nV; a++) { if (ab[a] < 0) counts.vRemoved++; else if (exact[a]) counts.vSame++; else counts.vMoved++ }
  for (let b = 0; b < B.nV; b++) if (ba[b] < 0) counts.vAdded++
  for (const s of stA) { if (s === 0) counts.fSame++; else if (s === 1) counts.fMoved++; else counts.fRemoved++ }
  for (const s of stB) if (s === 2) counts.fAdded++

  opt.progress?.(0.3)
  const L = diag / 90
  const a = side(A, nrmA, stA, B, pb, ab, exact, sa, L, opt, (x) => opt.progress?.(0.3 + x * 0.35))
  const b = side(B, nrmB, stB, A, pa, ba, exactB, sb, L, opt, (x) => opt.progress?.(0.65 + x * 0.35))

  let maxDev = 0, maxMove = 0
  for (const s of [a.side, b.side]) for (let i = 0; i < s.dev.length; i++) { const d = Math.abs(s.dev[i]); if (d > maxDev) maxDev = d }
  for (let i = 0; i < A.nV; i++) if (ab[i] >= 0 && !exact[i]) {
    const j = ab[i]
    maxMove = Math.max(maxMove, Math.hypot(A.pos[i * 3] - B.pos[j * 3], A.pos[i * 3 + 1] - B.pos[j * 3 + 1], A.pos[i * 3 + 2] - B.pos[j * 3 + 2]))
  }
  return {
    a: a.side, b: b.side, counts, shown: { added: b.fresh, removed: a.fresh, moved: b.moved, same: b.same }, maxDev, maxMove, diag,
    cell: Math.max(a.L, b.L) * 1.25,
    rigid: none ? null : findRigid(A, B, ab, exact, diag),
    noise: sa && sb ? typical(sa) + typical(sb) : 0,
    identical: none, unrelated: b.same < 0.2 && counts.vSame + counts.vMoved < 0.02 * Math.min(A.nV, B.nV),
    ms: performance.now() - t0,
  }
}

function side(T: Topo, nrm: Int16Array, st: Uint8Array, O: Topo, probe: Probe | null, map: Int32Array, exact: Uint8Array, slack: Float32Array | null, L0: number, opt: DiffOptions, progress: (x: number) => void) {
  const { tol } = opt
  const budget = opt.budget ?? 60_000
  const P = T.pos
  let nSame = 0, nDiff = 0, area = 0, perim = 0
  for (let f = 0; f < T.nT; f++) {
    if (st[f] === 0) { nSame++; continue }
    nDiff++
    area += T.faceArea[f]
    for (let k = 0; k < 3; k++) { const u = T.idx[f * 3 + k] * 3, v = T.idx[f * 3 + ((k + 1) % 3)] * 3; perim += Math.hypot(P[u] - P[v], P[u + 1] - P[v + 1], P[u + 2] - P[v + 2]) }
  }
  // Coarsen the sampling until it fits the budget.
  let L = L0
  while (nDiff && nDiff + (4 * area) / (L * L) + perim / L > budget && L < L0 * 200) L *= 1.25
  const fine = L0 / 9
  const same = new Uint32Array(nSame * 3)
  const facets = facetNormals(T)
  const pos = new F32(), nor = new F32(), fac = new F32(), dev = new F32(), to = new F32()
  const paired: number[] = []
  const faceMax = new Float32Array(T.nT)

  // Within the facet error of both meshes together, two surfaces count as the same.
  // Just above it the distance rises quickly to its true value, so the border of a change has no steps.
  const quiet = (d: number, own: number) => {
    if (!slack) return d
    const lim = FACET * (own + probe!.s), x = Math.abs(d)
    return x <= lim ? 0 : x < 2 * lim ? Math.sign(d) * 2 * (x - lim) : d
  }
  // Distances at mesh vertices are shared by all faces around them.
  const vd = new Float32Array(T.nV).fill(NaN)
  const vc = new Float32Array(T.nV * 3)
  const vertex = (v: number) => {
    if (vd[v] === vd[v]) return
    const x = P[v * 3], y = P[v * 3 + 1], z = P[v * 3 + 2]
    if (exact[v] || !probe) { vd[v] = 0; vc[v * 3] = x; vc[v * 3 + 1] = y; vc[v * 3 + 2] = z; return }
    let lim = Infinity
    if (map[v] >= 0) { const m = map[v] * 3; lim = Math.hypot(O.pos[m] - x, O.pos[m + 1] - y, O.pos[m + 2] - z) * 1.0001 + 1e-9 }
    vd[v] = quiet(probe.at(x, y, z, lim), slack ? slack[v] : 0)
    vc[v * 3] = probe.x; vc[v * 3 + 1] = probe.y; vc[v * 3 + 2] = probe.z
  }

  let ids = [0, 0, 0]
  // Point layout on the stack: xyz, barycentric, distance, closest xyz.
  type Pt = [number, number, number, number, number, number, number, number, number, number]
  const mid = (a: Pt, b: Pt): Pt => {
    // Order the ends so both faces that share this edge compute the same bits.
    const s = a[0] < b[0] || (a[0] === b[0] && (a[1] < b[1] || (a[1] === b[1] && a[2] <= b[2])))
    const p = s ? a : b, q = s ? b : a
    const x = (p[0] + q[0]) / 2, y = (p[1] + q[1]) / 2, z = (p[2] + q[2]) / 2
    const u = (a[3] + b[3]) / 2, v = (a[4] + b[4]) / 2, w = (a[5] + b[5]) / 2
    // The surface near either end bounds the search, which makes it many times faster.
    const near = Math.sqrt(Math.min((x - a[7]) ** 2 + (y - a[8]) ** 2 + (z - a[9]) ** 2, (x - b[7]) ** 2 + (y - b[8]) ** 2 + (z - b[9]) ** 2))
    const d = quiet(probe!.at(x, y, z, near * 1.0001 + 1e-9), slack ? slack[ids[0]] * u + slack[ids[1]] * v + slack[ids[2]] * w : 0)
    return [x, y, z, u, v, w, d, probe!.x, probe!.y, probe!.z]
  }
  const long = (a: Pt, b: Pt, lim: number) => (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2 > lim * lim
  let out = 0, s = 0, seen = 0
  const stack: Pt[] = []
  for (let f = 0; f < T.nT; f++) {
    const c0 = f * 3
    if (st[f] === 0) { same[s++] = c0; same[s++] = c0 + 1; same[s++] = c0 + 2; continue }
    if ((++seen & 1023) === 0) progress(seen / nDiff)
    const isPaired = st[f] === 1
    ids = [T.idx[c0], T.idx[c0 + 1], T.idx[c0 + 2]]
    for (let k = 0; k < 3; k++) {
      const v = ids[k]
      vertex(v)
      stack.push([P[v * 3], P[v * 3 + 1], P[v * 3 + 2], k === 0 ? 1 : 0, k === 1 ? 1 : 0, k === 2 ? 1 : 0, vd[v], vc[v * 3], vc[v * 3 + 1], vc[v * 3 + 2]])
    }
    const whole = stack.slice(), mark = [pos.n, nor.n, fac.n, dev.n, to.n, paired.length, out]
    const emit = (p: Pt) => {
      pos.push(p[0], p[1], p[2])
      const u = p[3], v = p[4], w = p[5]
      const n0 = c0 * 4
      const x = nrm[n0] * u + nrm[n0 + 4] * v + nrm[n0 + 8] * w, y = nrm[n0 + 1] * u + nrm[n0 + 5] * v + nrm[n0 + 9] * w, z = nrm[n0 + 2] * u + nrm[n0 + 6] * v + nrm[n0 + 10] * w
      const l = Math.hypot(x, y, z) || 1
      nor.push(x / l, y / l, z / l)
      fac.push(facets[n0] / 32767, facets[n0 + 1] / 32767, facets[n0 + 2] / 32767)
      dev.push(p[6])
      if (isPaired) {
        const a = map[ids[0]] * 3, b = map[ids[1]] * 3, c = map[ids[2]] * 3
        for (let k = 0; k < 3; k++) to.push(O.pos[a + k] * u + O.pos[b + k] * v + O.pos[c + k] * w)
      } else to.push(p[7], p[8], p[9])
      paired.push(isPaired ? 1 : 0)
      const d = Math.abs(p[6])
      if (d > faceMax[f]) faceMax[f] = d
    }
    while (stack.length) {
      const c = stack.pop()!, b = stack.pop()!, a = stack.pop()!
      // Triangles on the border between changed and unchanged get split further, so the border is sharp.
      const na = Math.abs(a[6]) > tol, nb = Math.abs(b[6]) > tol, nc = Math.abs(c[6]) > tol
      const lim = (na !== nb || nb !== nc) && out < budget * 4 ? fine : L
      const x = long(a, b, lim), y = long(b, c, lim), z = long(c, a, lim)
      if (!x && !y && !z) { emit(a); emit(b); emit(c); out++; continue }
      const m = x ? mid(a, b) : null, n = y ? mid(b, c) : null, o = z ? mid(c, a) : null
      if (m && n && o) stack.push(a, m, o, m, b, n, o, n, c, m, n, o)
      else if (m && n) stack.push(m, b, n, a, m, n, a, n, c)
      else if (n && o) stack.push(o, n, c, a, b, n, a, n, o)
      else if (o && m) stack.push(a, m, o, m, b, c, m, c, o)
      else if (m) stack.push(a, m, c, m, b, c)
      else if (n) stack.push(a, b, n, a, n, c)
      else stack.push(a, b, o!, o!, b, c)
    }
    // Nothing found on this face: one triangle is enough to draw it.
    if (faceMax[f] <= tol) {
      ;[pos.n, nor.n, fac.n, dev.n, to.n, paired.length, out] = mark
      for (const p of whole) emit(p)
      out++
    }
  }

  // Edges. The border of a hole lies on the old surface, so an edge takes the size of
  // the change beside it; a flat diagonal is triangulation, and counts only if both its ends left the old surface.
  const features = new Features(T)
  const edges = new F32(), edgeTo = new F32(), edgeVal = new F32()
  const near = new Float32Array(T.nV)
  const moveOf = (v: number) => {
    if (exact[v] || map[v] < 0) return 0
    const m = map[v] * 3
    return Math.hypot(O.pos[m] - P[v * 3], O.pos[m + 1] - P[v * 3 + 1], O.pos[m + 2] - P[v * 3 + 2])
  }
  const target = (v: number, dst: F32) => {
    if (map[v] >= 0) { const m = map[v] * 3; dst.push(O.pos[m], O.pos[m + 1], O.pos[m + 2]) }
    else { vertex(v); dst.push(vc[v * 3], vc[v * 3 + 1], vc[v * 3 + 2]) }
  }
  // A big face can hold a change far away from this edge, so look at the surface right beside it.
  const beside = (h: number) => {
    const f = Math.floor(h / 3)
    if (faceMax[f] <= tol || !probe) return faceMax[f]
    const a = T.idx[h] * 3, b = T.idx[EdgeMap.nxt(h)] * 3, c = T.idx[EdgeMap.prv(h)] * 3
    const len = Math.hypot(P[a] - P[b], P[a + 1] - P[b + 1], P[a + 2] - P[b + 2])
    const k = Math.min(1 / 3, len > 0 ? (L / 3) / ((2 * T.faceArea[f]) / len || 1) : 1 / 3)
    const at = (i: number) => ((P[a + i] + P[b + i]) / 2) * (1 - k) + P[c + i] * k
    const own = slack ? ((slack[a / 3] + slack[b / 3]) / 2) * (1 - k) + slack[c / 3] * k : 0
    return Math.abs(quiet(probe.at(at(0), at(1), at(2)), own)) > tol ? faceMax[f] : 0
  }
  for (let h = 0; h < T.idx.length; h++) {
    const f = Math.floor(h / 3), o = T.twin[h]
    const g = o >= 0 ? Math.floor(o / 3) : -1
    if (o >= 0 && o < h) continue
    if (st[f] === 0 && (g < 0 || st[g] === 0)) continue
    const u = T.idx[h], v = T.idx[EdgeMap.nxt(h)]
    if (exact[u] && exact[v] && (O.edges.find(map[u], map[v]) >= 0 || O.edges.find(map[v], map[u]) >= 0)) continue
    const feat = features.has(h)
    let val: number
    if (feat) val = Math.max(beside(h), o >= 0 ? beside(o) : 0, moveOf(u), moveOf(v))
    else { vertex(u); vertex(v); val = Math.min(Math.abs(vd[u]), Math.abs(vd[v])) }
    edges.push(P[u * 3], P[u * 3 + 1], P[u * 3 + 2], P[v * 3], P[v * 3 + 1], P[v * 3 + 2])
    target(u, edgeTo); target(v, edgeTo)
    // Flat edges are stored below zero, so they can be drawn thinner.
    edgeVal.push(feat ? val : -val - 1e-20)
    if (feat) { near[u] = Math.max(near[u], val); near[v] = Math.max(near[v], val) }
  }
  const points = new F32(), pointTo = new F32(), pointVal = new F32(), pointKind: number[] = []
  const touched = new Uint8Array(T.nV)
  for (let f = 0; f < T.nT; f++) if (st[f]) for (let k = 0; k < 3; k++) touched[T.idx[f * 3 + k]] = 1
  for (let v = 0; v < T.nV; v++) {
    if (!touched[v] || exact[v]) continue
    points.push(P[v * 3], P[v * 3 + 1], P[v * 3 + 2])
    target(v, pointTo)
    vertex(v)
    pointVal.push(Math.max(Math.abs(vd[v]), map[v] >= 0 ? moveOf(v) : near[v]))
    pointKind.push(map[v] >= 0 ? KIND.moved : KIND.fresh)
  }
  let fresh = 0, moved = 0, same0 = 0, all = 0
  for (let f = 0; f < T.nT; f++) {
    all += T.faceArea[f]
    if (st[f] === 0) same0 += T.faceArea[f]
    else if (faceMax[f] > tol) { if (st[f] === 1) moved++; else fresh++ }
  }
  for (let i = 0, d = dev.a, p = pos.a; i < dev.n; i += 3) {
    if (Math.max(Math.abs(d[i]), Math.abs(d[i + 1]), Math.abs(d[i + 2])) > tol) continue
    const o = i * 3, ux = p[o + 3] - p[o], uy = p[o + 4] - p[o + 1], uz = p[o + 5] - p[o + 2], vx = p[o + 6] - p[o], vy = p[o + 7] - p[o + 1], vz = p[o + 8] - p[o + 2]
    same0 += Math.hypot(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx) / 2
  }
  progress(1)
  return {
    L, fresh, moved, same: same0 >= all * (1 - 1e-6) ? 1 : same0 / all,
    side: {
      same, pos: pos.done(), nrm: nor.done(), face: fac.done(), dev: dev.done(), to: to.done(), paired: new Uint8Array(paired),
      edges: edges.done(), edgeTo: edgeTo.done(), edgeVal: edgeVal.done(),
      points: points.done(), pointTo: pointTo.done(), pointVal: pointVal.done(), pointKind: new Uint8Array(pointKind),
    } satisfies Side,
  }
}

// ---- Rigid motion -------------------------------------------------------

/** Best rotation and translation from p to q (Horn's quaternion method). Column-major 4x4. */
export function fitRigid(p: Float32Array, q: Float32Array): { m: number[]; rms: number; angle: number } {
  const n = p.length / 3
  const cp = [0, 0, 0], cq = [0, 0, 0]
  for (let i = 0; i < n; i++) for (let k = 0; k < 3; k++) { cp[k] += p[i * 3 + k] / n; cq[k] += q[i * 3 + k] / n }
  const S = [0, 0, 0, 0, 0, 0, 0, 0, 0]
  for (let i = 0; i < n; i++) for (let r = 0; r < 3; r++) for (let c = 0; c < 3; c++) S[r * 3 + c] += (p[i * 3 + r] - cp[r]) * (q[i * 3 + c] - cq[c])
  const [xx, xy, xz, yx, yy, yz, zx, zy, zz] = S
  const N = [
    [xx + yy + zz, yz - zy, zx - xz, xy - yx],
    [yz - zy, xx - yy - zz, xy + yx, zx + xz],
    [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
    [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
  ]
  const { vectors, values } = jacobi(N)
  let best = 0
  for (let i = 1; i < 4; i++) if (values[i] > values[best]) best = i
  const [w, x, y, z] = [0, 1, 2, 3].map((r) => vectors[r][best])
  const R = [
    1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y),
    2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x),
    2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y),
  ]
  const t = [0, 1, 2].map((r) => cq[r] - (R[r * 3] * cp[0] + R[r * 3 + 1] * cp[1] + R[r * 3 + 2] * cp[2]))
  let e = 0
  for (let i = 0; i < n; i++) for (let r = 0; r < 3; r++) {
    const v = R[r * 3] * p[i * 3] + R[r * 3 + 1] * p[i * 3 + 1] + R[r * 3 + 2] * p[i * 3 + 2] + t[r] - q[i * 3 + r]
    e += v * v
  }
  return {
    m: [R[0], R[3], R[6], 0, R[1], R[4], R[7], 0, R[2], R[5], R[8], 0, t[0], t[1], t[2], 1],
    rms: Math.sqrt(e / n), angle: 2 * Math.atan2(Math.hypot(x, y, z), Math.abs(w)),
  }
}

function jacobi(M: number[][]) {
  const n = M.length, A = M.map((r) => r.slice())
  const V: number[][] = A.map((_, i) => A.map((_, j) => (i === j ? 1 : 0)))
  for (let sweep = 0; sweep < 60; sweep++) {
    let off = 0, dg = 0
    for (let i = 0; i < n; i++) { dg += A[i][i] ** 2; for (let j = i + 1; j < n; j++) off += A[i][j] ** 2 }
    if (off <= 1e-30 * dg) break
    for (let p = 0; p < n; p++) for (let q = p + 1; q < n; q++) {
      if (!A[p][q]) continue
      const th = (A[q][q] - A[p][p]) / (2 * A[p][q])
      const t = (th >= 0 ? 1 : -1) / (Math.abs(th) + Math.sqrt(th * th + 1)), c = 1 / Math.sqrt(t * t + 1), s = t * c
      for (let k = 0; k < n; k++) { const a = A[k][p], b = A[k][q]; A[k][p] = c * a - s * b; A[k][q] = s * a + c * b }
      for (let k = 0; k < n; k++) { const a = A[p][k], b = A[q][k]; A[p][k] = c * a - s * b; A[q][k] = s * a + c * b }
      for (let k = 0; k < n; k++) { const a = V[k][p], b = V[k][q]; V[k][p] = c * a - s * b; V[k][q] = s * a + c * b }
    }
  }
  return { vectors: V, values: A.map((_, i) => A[i][i]) }
}

function findRigid(A: Topo, B: Topo, ab: Int32Array, exact: Uint8Array, diag: number): DiffResult['rigid'] {
  let n = 0, still = 0
  for (let i = 0; i < A.nV; i++) if (ab[i] >= 0) { n++; if (exact[i]) still++ }
  if (n < 4 || n < A.nV * 0.95 || n < B.nV * 0.95 || still > n * 0.02) return null
  const p = new Float32Array(n * 3), q = new Float32Array(n * 3)
  for (let i = 0, k = 0; i < A.nV; i++) if (ab[i] >= 0) { for (let j = 0; j < 3; j++) { p[k * 3 + j] = A.pos[i * 3 + j]; q[k * 3 + j] = B.pos[ab[i] * 3 + j] } k++ }
  const r = fitRigid(p, q)
  // A mostly rigid move still counts when a few vertices were also edited.
  if (r.rms > diag * 2e-3) return null
  const c = [0, 1, 2].map((k) => (A.min[k] + A.max[k]) / 2)
  const move = [0, 1, 2].map((k) => r.m[k] * c[0] + r.m[4 + k] * c[1] + r.m[8 + k] * c[2] + r.m[12 + k] - c[k]) as [number, number, number]
  return { move, angle: r.angle, matrix: r.m }
}

/** Line old up with new when nothing pairs up: match centres, then refine on the surface. */
export function align(A: Topo, probe: Probe): number[] {
  const B = probe.t
  const step = Math.max(1, Math.floor(A.nV / 1500))
  const src: number[] = []
  for (let i = 0; i < A.nV; i += step) src.push(A.pos[i * 3], A.pos[i * 3 + 1], A.pos[i * 3 + 2])
  const p0 = new Float32Array(src)
  const run = (init: number[]) => {
    let m = init, rms = Infinity
    for (let it = 0; it < 150; it++) {
      const near: { d: number; i: number; q: [number, number, number] }[] = []
      for (let i = 0; i < p0.length; i += 3) {
        const [x, y, z] = apply(m, p0[i], p0[i + 1], p0[i + 2])
        const d = Math.abs(probe.at(x, y, z))
        near.push({ d, i, q: [probe.x, probe.y, probe.z] })
      }
      near.sort((a, b) => a.d - b.d)
      // The worst part is probably what was edited, so leave it out of the fit.
      const keep = near.slice(0, Math.max(4, Math.floor(near.length * 0.7)))
      const p = new Float32Array(keep.length * 3), q = new Float32Array(keep.length * 3)
      keep.forEach((k, j) => { for (let c = 0; c < 3; c++) { p[j * 3 + c] = p0[k.i + c]; q[j * 3 + c] = k.q[c] } })
      const r = fitRigid(p, q)
      m = r.m
      if (Math.abs(rms - r.rms) < B.diag * 1e-7) { rms = r.rms; break }
      rms = r.rms
    }
    return { m, rms }
  }
  const c = [0, 1, 2].map((k) => (B.min[k] + B.max[k] - A.min[k] - A.max[k]) / 2)
  const I = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
  const tries = [run(I), run([...I.slice(0, 12), c[0], c[1], c[2], 1])]
  return tries.sort((a, b) => a.rms - b.rms)[0].m
}

export function apply(m: number[], x: number, y: number, z: number): [number, number, number] {
  return [m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13], m[2] * x + m[6] * y + m[10] * z + m[14]]
}

// ---- Places -------------------------------------------------------------

export interface Region {
  center: [number, number, number]
  /** Where the change is largest. */
  peak: [number, number, number]
  min: [number, number, number]
  max: [number, number, number]
  radius: number
  maxDev: number
  /** New surface outside the old shape, and new surface cut into it. */
  areaOut: number
  areaIn: number
  kind: 'added' | 'removed' | 'reshaped'
}

/** Group everything that differs by more than `tol` into separate places on the model, largest first. */
export function regions(r: Pick<DiffResult, 'a' | 'b' | 'cell'>, tol: number, limit = 200): Region[] {
  const cell = r.cell
  const ids = new Map<string, number>()
  const cells: { x: number; y: number; z: number; r: number }[] = []
  const tri: { s: 0 | 1; i: number; c: number }[] = []
  ;[r.a, r.b].forEach((s, k) => {
    for (let i = 0; i < s.dev.length; i += 3) {
      if (Math.max(Math.abs(s.dev[i]), Math.abs(s.dev[i + 1]), Math.abs(s.dev[i + 2])) <= tol) continue
      const p = s.pos, o = i * 3
      const x = Math.floor((p[o] + p[o + 3] + p[o + 6]) / 3 / cell), y = Math.floor((p[o + 1] + p[o + 4] + p[o + 7]) / 3 / cell), z = Math.floor((p[o + 2] + p[o + 5] + p[o + 8]) / 3 / cell)
      const key = `${x},${y},${z}`
      let c = ids.get(key)
      if (c === undefined) { c = cells.length; ids.set(key, c); cells.push({ x, y, z, r: c }) }
      tri.push({ s: k as 0 | 1, i, c })
    }
  })
  const find = (a: number) => { while (cells[a].r !== a) { cells[a].r = cells[cells[a].r].r; a = cells[a].r } return a }
  cells.forEach((c, i) => {
    for (let x = -1; x <= 1; x++) for (let y = -1; y <= 1; y++) for (let z = -1; z <= 1; z++) {
      const j = ids.get(`${c.x + x},${c.y + y},${c.z + z}`)
      if (j !== undefined && j < i) { const a = find(i), b = find(j); if (a !== b) cells[Math.max(a, b)].r = Math.min(a, b) }
    }
  })
  const out = new Map<number, Region & { lost: number }>()
  for (const t of tri) {
    const root = find(t.c)
    let g = out.get(root)
    if (!g) {
      g = { center: [0, 0, 0], peak: [0, 0, 0], min: [Infinity, Infinity, Infinity], max: [-Infinity, -Infinity, -Infinity], radius: 0, maxDev: 0, areaOut: 0, areaIn: 0, kind: 'reshaped', lost: 0 }
      out.set(root, g)
    }
    const s = t.s ? r.b : r.a, p = s.pos, o = t.i * 3
    let sum = 0
    for (let c = 0; c < 3; c++) {
      const d = s.dev[t.i + c]
      sum += d
      for (let k = 0; k < 3; k++) { const v = p[o + c * 3 + k]; if (v < g.min[k]) g.min[k] = v; if (v > g.max[k]) g.max[k] = v }
      if (Math.abs(d) > g.maxDev) { g.maxDev = Math.abs(d); g.peak = [p[o + c * 3], p[o + c * 3 + 1], p[o + c * 3 + 2]] }
    }
    const ux = p[o + 3] - p[o], uy = p[o + 4] - p[o + 1], uz = p[o + 5] - p[o + 2], vx = p[o + 6] - p[o], vy = p[o + 7] - p[o + 1], vz = p[o + 8] - p[o + 2]
    const area = Math.hypot(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx) / 2
    // Old surface left outside the new shape means material was taken away, and the reverse.
    if (t.s ? sum > 0 : sum < 0) g.areaOut += area
    else g.areaIn += area
  }
  return [...out.values()].map((g) => {
    const f = g.areaOut / (g.areaOut + g.areaIn || 1)
    g.kind = f > 0.85 ? 'added' : f < 0.15 ? 'removed' : 'reshaped'
    g.center = [0, 1, 2].map((k) => (g.min[k] + g.max[k]) / 2) as Region['center']
    g.radius = Math.hypot(g.max[0] - g.min[0], g.max[1] - g.min[1], g.max[2] - g.min[2]) / 2
    return g
  }).sort((a, b) => b.maxDev - a.maxDev || b.areaIn + b.areaOut - a.areaIn - a.areaOut).slice(0, limit)
}
