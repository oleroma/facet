// Geometry preparation: welding, adjacency, normals, feature edges and statistics.
// Everything here is plain typed arrays so it can run in a worker.

export interface Flat {
  /** World-space vertex positions, xyz. */
  pos: Float32Array
  /** Triangle corners. */
  index: Uint32Array
  /** Normals from the file, per vertex, if it has them. */
  nrm: Float32Array | null
}

export interface Topo {
  nV: number
  nT: number
  /** Unique positions. */
  pos: Float32Array
  /** Unique vertex of each triangle corner. */
  idx: Uint32Array
  /** Opposite half-edge of each half-edge; -1 at a border, -2 where more than two faces meet, -3 in a triangle collapsed to a line or point. */
  twin: Int32Array
  faceN: Float32Array
  faceArea: Float32Array
  edges: EdgeMap
  min: [number, number, number]
  max: [number, number, number]
  diag: number
}

export interface Stats {
  vertices: number
  triangles: number
  size: [number, number, number]
  min: [number, number, number]
  max: [number, number, number]
  area: number
  volume: number
  watertight: boolean
  openEdges: number
  shells: number
}

const f32 = new Float32Array(3)
const u32 = new Uint32Array(f32.buffer)

export function hash3(a: number, b: number, c: number) {
  let h = Math.imul(a, 0x9e3779b1) ^ Math.imul(b, 0x85ebca77) ^ Math.imul(c, 0xc2b2ae3d)
  h ^= h >>> 15
  h = Math.imul(h, 0x2c1b3c6d)
  h ^= h >>> 13
  return h >>> 0
}

export function tableSize(n: number) {
  let s = 16
  while (s < n * 2) s *= 2
  return s
}

/** Directed half-edge lookup: which triangles have the edge u→v? Half-edge h runs from corner h to the next corner. */
export class EdgeMap {
  private head: Int32Array
  private next: Int32Array
  private mask: number
  constructor(private idx: Uint32Array) {
    const n = idx.length
    const size = tableSize(n)
    this.mask = size - 1
    this.head = new Int32Array(size).fill(-1)
    this.next = new Int32Array(n)
    for (let h = 0; h < n; h++) {
      const k = EdgeMap.hash(idx[h], idx[EdgeMap.nxt(h)]) & this.mask
      this.next[h] = this.head[k]
      this.head[k] = h
    }
  }
  /** Keeps edges that are near each other in the file near each other in memory, which a scrambling hash does not. */
  static hash(u: number, v: number) { return Math.imul(u, 11) + Math.imul(v, 3) }
  static nxt(h: number) { return h % 3 === 2 ? h - 2 : h + 1 }
  static prv(h: number) { return h % 3 === 0 ? h + 2 : h - 1 }
  /** First half-edge u→v, or -1. Pass the last result as `after` for the next one. */
  find(u: number, v: number, after = -1) {
    let h = after < 0 ? this.head[EdgeMap.hash(u, v) & this.mask] : this.next[after]
    while (h >= 0) {
      if (this.idx[h] === u && this.idx[EdgeMap.nxt(h)] === v) return h
      h = this.next[h]
    }
    return -1
  }
}

export function weld(flat: Flat): { pos: Float32Array; idx: Uint32Array; nV: number } {
  const { pos, index } = flat
  const n = pos.length / 3
  // Most formats repeat each vertex about six times, so start small and grow: a table that fits the cache is much faster.
  let size = tableSize(n / 8), mask = size - 1
  let table = new Int32Array(size).fill(-1)
  const map = new Uint32Array(n)
  const out = new Float32Array(pos.length), bits = new Uint32Array(out.buffer)
  let nV = 0
  for (let i = 0; i < n; i++) {
    const o = nV * 3
    // "+ 0" turns -0 into 0 so both hash the same.
    out[o] = pos[i * 3] + 0; out[o + 1] = pos[i * 3 + 1] + 0; out[o + 2] = pos[i * 3 + 2] + 0
    const x = bits[o], y = bits[o + 1], z = bits[o + 2]
    let k = hash3(x, y, z) & mask, id = -1
    while ((id = table[k]) >= 0) {
      if (bits[id * 3] === x && bits[id * 3 + 1] === y && bits[id * 3 + 2] === z) break
      k = (k + 1) & mask
    }
    if (id < 0) {
      id = nV++
      table[k] = id
      if (nV * 2 > size) {
        size *= 2; mask = size - 1
        table = new Int32Array(size).fill(-1)
        for (let j = 0; j < nV; j++) { let q = hash3(bits[j * 3], bits[j * 3 + 1], bits[j * 3 + 2]) & mask; while (table[q] >= 0) q = (q + 1) & mask; table[q] = j }
      }
    }
    map[i] = id
  }
  const idx = new Uint32Array(index.length)
  for (let c = 0; c < idx.length; c++) idx[c] = map[index[c]]
  return { pos: out.slice(0, nV * 3), idx, nV }
}

export function topo(flat: Flat): Topo {
  const { pos, idx, nV } = weld(flat)
  const nT = idx.length / 3
  const edges = new EdgeMap(idx)
  const twin = new Int32Array(idx.length)
  const gone = new Uint8Array(nT)
  for (let f = 0; f < nT; f++) { const a = idx[f * 3], b = idx[f * 3 + 1], c = idx[f * 3 + 2]; if (a === b || b === c || c === a) gone[f] = 1 }
  for (let h = 0; h < idx.length; h++) {
    if (gone[(h / 3) | 0]) { twin[h] = -3; continue }
    const u = idx[h], v = idx[EdgeMap.nxt(h)]
    let t = -1
    for (let o = edges.find(v, u); o >= 0; o = edges.find(v, u, o)) if (!gone[(o / 3) | 0]) { if (t >= 0) { t = -2; break } t = o }
    twin[h] = t
  }
  // Two faces on one side and one on the other: none of them is a pair.
  for (let h = 0; h < twin.length; h++) if (twin[h] >= 0 && twin[twin[h]] !== h) twin[h] = -2
  const faceN = new Float32Array(nT * 3)
  const faceArea = new Float32Array(nT)
  const min: [number, number, number] = [Infinity, Infinity, Infinity]
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < pos.length; i += 3)
    for (let k = 0; k < 3; k++) {
      const v = pos[i + k]
      if (v < min[k]) min[k] = v
      if (v > max[k]) max[k] = v
    }
  for (let t = 0; t < nT; t++) {
    const a = idx[t * 3] * 3, b = idx[t * 3 + 1] * 3, c = idx[t * 3 + 2] * 3
    const ux = pos[b] - pos[a], uy = pos[b + 1] - pos[a + 1], uz = pos[b + 2] - pos[a + 2]
    const vx = pos[c] - pos[a], vy = pos[c + 1] - pos[a + 1], vz = pos[c + 2] - pos[a + 2]
    const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx
    const l = Math.sqrt(x * x + y * y + z * z)
    faceArea[t] = l / 2
    if (l > 0) { faceN[t * 3] = x / l; faceN[t * 3 + 1] = y / l; faceN[t * 3 + 2] = z / l }
  }
  if (!nV) { min.fill(0); max.fill(0) }
  const diag = Math.hypot(max[0] - min[0], max[1] - min[1], max[2] - min[2]) || 1
  return { nV, nT, pos, idx, twin, faceN, faceArea, edges, min, max, diag }
}

/** Unshared corner positions, the layout every inspection mode draws. */
export function soup(flat: Flat): Float32Array {
  const out = new Float32Array(flat.index.length * 3)
  for (let c = 0; c < flat.index.length; c++) {
    const v = flat.index[c] * 3
    out[c * 3] = flat.pos[v]; out[c * 3 + 1] = flat.pos[v + 1]; out[c * 3 + 2] = flat.pos[v + 2]
  }
  return out
}

/** Per-corner normals packed as normalized int16 xyzw. Smooths across edges flatter than `crease` degrees. */
export function cornerNormals(flat: Flat, t: Topo, crease = 32): Int16Array {
  const n = flat.index.length
  const out = new Int16Array(n * 4)
  const put = (c: number, x: number, y: number, z: number) => {
    const l = Math.sqrt(x * x + y * y + z * z) || 1
    out[c * 4] = (x / l) * 32767; out[c * 4 + 1] = (y / l) * 32767; out[c * 4 + 2] = (z / l) * 32767
  }
  if (flat.nrm) {
    for (let c = 0; c < n; c++) {
      const v = flat.index[c] * 3
      const x = flat.nrm[v], y = flat.nrm[v + 1], z = flat.nrm[v + 2]
      const f = Math.floor(c / 3) * 3
      if (x || y || z) put(c, x, y, z)
      else put(c, t.faceN[f], t.faceN[f + 1], t.faceN[f + 2])
    }
    return out
  }
  // Corners grouped by welded vertex.
  const start = new Uint32Array(t.nV + 1)
  for (let c = 0; c < n; c++) start[t.idx[c] + 1]++
  for (let i = 0; i < t.nV; i++) start[i + 1] += start[i]
  const fill = start.slice(0, t.nV)
  const list = new Uint32Array(n)
  for (let c = 0; c < n; c++) list[fill[t.idx[c]]++] = c
  const cos = Math.cos((crease * Math.PI) / 180)
  const N = t.faceN
  for (let c = 0; c < n; c++) {
    const f = Math.floor(c / 3)
    const nx = N[f * 3], ny = N[f * 3 + 1], nz = N[f * 3 + 2]
    let x = 0, y = 0, z = 0
    const v = t.idx[c]
    // A vertex with a huge fan (a cone tip) would make this quadratic.
    const e = Math.min(start[v + 1], start[v] + 256)
    for (let i = start[v]; i < e; i++) {
      const g = Math.floor(list[i] / 3)
      const gx = N[g * 3], gy = N[g * 3 + 1], gz = N[g * 3 + 2]
      if (gx * nx + gy * ny + gz * nz >= cos) { const w = t.faceArea[g]; x += gx * w; y += gy * w; z += gz * w }
    }
    if (x || y || z) put(c, x, y, z)
    else put(c, nx, ny, nz)
  }
  return out
}

export const sliverSize = (t: Topo) => Math.max(t.diag * 1e-4, Math.max(...t.min.map(Math.abs), ...t.max.map(Math.abs)) * 1e-6)

/** Is this face so thin that its normal is mostly rounding noise? */
function isSliver(t: Topo, f: number, size: number) {
  const { pos: p, idx, faceArea } = t
  // Nearly every face is far from being one, and that shows without a square root.
  const a = idx[f * 3] * 3, b = idx[f * 3 + 1] * 3, c = idx[f * 3 + 2] * 3
  const l = Math.max((p[a] - p[b]) ** 2 + (p[a + 1] - p[b + 1]) ** 2 + (p[a + 2] - p[b + 2]) ** 2, (p[b] - p[c]) ** 2 + (p[b + 1] - p[c + 1]) ** 2 + (p[b + 2] - p[c + 2]) ** 2, (p[c] - p[a]) ** 2 + (p[c + 1] - p[a + 1]) ** 2 + (p[c + 2] - p[a + 2]) ** 2)
  const d = 4 * faceArea[f] * faceArea[f]
  if (d > size * size * l * 1.001 || d > 0.0004 * l * l * 1.001) return false
  let long = 0
  for (let k = 0; k < 3; k++) {
    const a = idx[f * 3 + k] * 3, b = idx[f * 3 + ((k + 1) % 3)] * 3
    long = Math.max(long, Math.hypot(p[a] - p[b], p[a + 1] - p[b + 1], p[a + 2] - p[b + 2]))
  }
  const height = long > 0 ? (2 * faceArea[f]) / long : 0
  return height <= size && height <= long * 0.02
}

/** The face whose normal to draw face f with: itself, or for a sliver the proper face beside it. */
export function properFace(t: Topo, f: number, size: number) {
  const P = t.pos
  let g = f
  for (let step = 0; step < 6 && isSliver(t, g, size); step++) {
    let best = -1, long = -1
    for (let h = g * 3; h < g * 3 + 3; h++) {
      const a = t.idx[h] * 3, b = t.idx[EdgeMap.nxt(h)] * 3, l = Math.hypot(P[a] - P[b], P[a + 1] - P[b + 1], P[a + 2] - P[b + 2])
      if (l > long && t.twin[h] >= 0 && Math.floor(t.twin[h] / 3) !== f) { long = l; best = t.twin[h] }
    }
    if (best < 0) break
    g = Math.floor(best / 3)
  }
  return g
}

/** The normal of each face, for every corner, packed like cornerNormals. Slivers take theirs from the face beside them. */
export function facetNormals(t: Topo): Int16Array {
  const out = new Int16Array(t.nT * 12), size = sliverSize(t), N = t.faceN
  for (let f = 0, o = 0; f < t.nT; f++, o += 12) {
    const g = properFace(t, f, size) * 3
    const x = N[g] * 32767, y = N[g + 1] * 32767, z = N[g + 2] * 32767
    out[o] = out[o + 4] = out[o + 8] = x; out[o + 1] = out[o + 5] = out[o + 9] = y; out[o + 2] = out[o + 6] = out[o + 10] = z
  }
  return out
}

/**
 * Which edges are visible ones: real borders and creases sharper than `angle` degrees.
 *
 * Exported and boolean-cut meshes are full of edges that look like borders or creases on paper only:
 * slivers whose normal is rounding noise, seams whose two sides differ in the last digit, seams split
 * at different points on each side, neighbours wound the other way, doubled faces. An edge that fails
 * the plain test is therefore checked again by shape: if the surface carries straight on past it, it is not drawn.
 */
export class Features {
  private cos: number
  private sliver: number
  private gap: number
  private seams: SeamGrid | null = null
  constructor(private t: Topo, angle = 28) {
    this.cos = Math.cos((angle * Math.PI) / 180)
    const far = Math.max(...t.min.map(Math.abs), ...t.max.map(Math.abs))
    this.sliver = sliverSize(t)
    this.gap = Math.max(t.diag * 2e-5, far * 5e-7)
  }

  has(h: number) {
    const t = this.t, o = t.twin[h]
    if (o >= 0) {
      const f = Math.floor(h / 3) * 3, g = Math.floor(o / 3) * 3, N = t.faceN
      if (N[f] * N[g] + N[f + 1] * N[g + 1] + N[f + 2] * N[g + 2] >= this.cos) return false
      if (!this.isSliver(f / 3) && !this.isSliver(g / 3)) return true
    }
    return !this.carriesOn(h)
  }

  private isSliver(f: number) { return isSliver(this.t, f, this.sliver) }

  /** Half-edges on the other side of h, whichever way they are wound. */
  private across(h: number): number[] {
    const { twin, idx, edges } = this.t
    if (twin[h] >= 0) return [twin[h]]
    const u = idx[h], v = idx[EdgeMap.nxt(h)], out: number[] = []
    for (let o = edges.find(v, u); o >= 0; o = edges.find(v, u, o)) out.push(o)
    for (let o = edges.find(u, v); o >= 0; o = edges.find(u, v, o)) if (o !== h) out.push(o)
    return out
  }

  /** Unit direction from the line through h into the first proper face behind half-edge `from`, passing over slivers. */
  private into(h: number, from: number): [number, number, number] | null {
    const { pos: p, idx } = this.t
    const a = idx[h] * 3, b = idx[EdgeMap.nxt(h)] * 3
    let ex = p[b] - p[a], ey = p[b + 1] - p[a + 1], ez = p[b + 2] - p[a + 2]
    const el = Math.hypot(ex, ey, ez)
    if (!el) return null
    ex /= el; ey /= el; ez /= el
    for (let step = 0; step < 12; step++) {
      if (!this.isSliver(Math.floor(from / 3))) {
        const c = idx[EdgeMap.prv(from)] * 3
        const x = p[c] - p[a], y = p[c + 1] - p[a + 1], z = p[c + 2] - p[a + 2]
        const d = x * ex + y * ey + z * ez
        const px = x - ex * d, py = y - ey * d, pz = z - ez * d, l = Math.hypot(px, py, pz)
        return l > 0 ? [px / l, py / l, pz / l] : null
      }
      // Leave the sliver by the longer of its other two edges.
      const i = EdgeMap.nxt(from), j = EdgeMap.prv(from)
      const out = this.length(i) >= this.length(j) ? i : j
      let next = this.across(out)
      if (!next.length) next = this.seam(out, 0.5)
      if (!next.length) return null
      from = next[0]
    }
    return null
  }

  private length(h: number) {
    const { pos: p, idx } = this.t
    const a = idx[h] * 3, b = idx[EdgeMap.nxt(h)] * 3
    return Math.hypot(p[a] - p[b], p[a + 1] - p[b + 1], p[a + 2] - p[b + 2])
  }

  private seam(h: number, at: number) {
    this.seams ??= new SeamGrid(this.t, this.gap)
    return this.seams.find(h, at)
  }

  private carriesOn(h: number) {
    if (this.length(h) <= this.gap) return true
    const here = this.into(h, h)
    if (!here) return false
    const straight = (others: number[]) => {
      let on = false
      for (const o of others) {
        const d = this.into(h, o)
        if (!d) return false
        const dot = d[0] * here[0] + d[1] * here[1] + d[2] * here[2]
        if (dot <= -this.cos) on = true
        else if (dot < this.cos) return false
      }
      return on
    }
    const direct = this.across(h)
    if (direct.length) return straight(direct)
    // No face shares both ends: look for the other side of a seam all along the edge.
    return [0.5, 0.15, 0.85].every((at) => straight(this.seam(h, at)))
  }
}

/** Finds border edges that run along another border edge without sharing its vertices. */
class SeamGrid {
  private cell: number
  private cells = new Map<number, number[]>()
  /** Comparisons left before giving up. Only a tangle of loose triangles gets there, and those are all borders anyway. */
  private budget = 12_000_000
  constructor(private t: Topo, private gap: number) {
    const { pos: p, idx, twin } = t
    const open: number[] = []
    let sum = 0
    const len = (h: number) => {
      const a = idx[h] * 3, b = idx[EdgeMap.nxt(h)] * 3
      return Math.hypot(p[a] - p[b], p[a + 1] - p[b + 1], p[a + 2] - p[b + 2])
    }
    for (let h = 0; h < twin.length; h++) if (twin[h] === -1) { open.push(h); sum += len(h) }
    this.cell = Math.max(gap * 4, t.diag / 1024, sum / (open.length || 1) / 2)
    for (const h of open) {
      const a = idx[h] * 3, b = idx[EdgeMap.nxt(h)] * 3
      const n = Math.ceil(len(h) / this.cell)
      let last = NaN
      for (let i = 0; i <= n; i++) {
        const s = n ? i / n : 0
        const k = this.key(this.at(p[a] + (p[b] - p[a]) * s), this.at(p[a + 1] + (p[b + 1] - p[a + 1]) * s), this.at(p[a + 2] + (p[b + 2] - p[a + 2]) * s))
        if (k === last) continue
        last = k
        const list = this.cells.get(k)
        if (list) list.push(h); else this.cells.set(k, [h])
      }
    }
  }
  private at(x: number) { return Math.floor(x / this.cell) }
  private key(x: number, y: number, z: number) { return hash3(x, y, z) }

  /** Border half-edges, other than h, that pass within the gap of the point `at` along h, in line with it. */
  find(h: number, at: number) {
    if (this.budget <= 0) return []
    const { pos: p, idx } = this.t
    const a = idx[h] * 3, b = idx[EdgeMap.nxt(h)] * 3
    const hx = p[b] - p[a], hy = p[b + 1] - p[a + 1], hz = p[b + 2] - p[a + 2], hl = Math.hypot(hx, hy, hz)
    const x = p[a] + hx * at, y = p[a + 1] + hy * at, z = p[a + 2] + hz * at
    const X = this.at(x), Y = this.at(y), Z = this.at(z)
    const out: number[] = []
    for (let i = -1; i <= 1; i++) for (let j = -1; j <= 1; j++) for (let k = -1; k <= 1; k++) {
      const list = this.cells.get(this.key(X + i, Y + j, Z + k))
      if (!list) continue
      this.budget -= list.length
      for (const o of list) {
        if (o === h || out.includes(o)) continue
        const c = idx[o] * 3, d = idx[EdgeMap.nxt(o)] * 3
        const ox = p[d] - p[c], oy = p[d + 1] - p[c + 1], oz = p[d + 2] - p[c + 2], ol = Math.hypot(ox, oy, oz)
        if (!ol || Math.abs(ox * hx + oy * hy + oz * hz) < 0.98 * ol * hl) continue
        const s = Math.max(0, Math.min(1, ((x - p[c]) * ox + (y - p[c + 1]) * oy + (z - p[c + 2]) * oz) / (ol * ol)))
        if (Math.hypot(p[c] + ox * s - x, p[c + 1] + oy * s - y, p[c + 2] + oz * s - z) <= this.gap) out.push(o)
      }
    }
    return out
  }
}

export function featureEdges(t: Topo, angle = 28): Float32Array {
  const features = new Features(t, angle)
  const out: number[] = []
  for (let h = 0; h < t.idx.length; h++) {
    const o = t.twin[h]
    if ((o >= 0 && o < h) || o === -3) continue
    const u = t.idx[h], v = t.idx[EdgeMap.nxt(h)]
    if (o === -2 && u > v) continue
    if (features.has(h)) out.push(t.pos[u * 3], t.pos[u * 3 + 1], t.pos[u * 3 + 2], t.pos[v * 3], t.pos[v * 3 + 1], t.pos[v * 3 + 2])
  }
  return new Float32Array(out)
}

export class UnionFind {
  p: Int32Array
  constructor(n: number) { this.p = new Int32Array(n); for (let i = 0; i < n; i++) this.p[i] = i }
  find(a: number) { const p = this.p; while (p[a] !== a) { p[a] = p[p[a]]; a = p[a] } return a }
  join(a: number, b: number) { a = this.find(a); b = this.find(b); if (a !== b) this.p[Math.max(a, b)] = Math.min(a, b) }
}

/** Label connected pieces. Returns the label of each triangle. */
export function shells(t: Topo): { label: Int32Array; count: number } {
  const uf = new UnionFind(t.nV)
  for (let i = 0; i < t.idx.length; i += 3) { uf.join(t.idx[i], t.idx[i + 1]); uf.join(t.idx[i], t.idx[i + 2]) }
  const id = new Int32Array(t.nV).fill(-1)
  const label = new Int32Array(t.nT)
  let count = 0
  for (let f = 0; f < t.nT; f++) {
    const r = uf.find(t.idx[f * 3])
    if (id[r] < 0) id[r] = count++
    label[f] = id[r]
  }
  return { label, count }
}

export function stats(t: Topo): Stats {
  let area = 0, vol = 0, open = 0
  const p = t.pos, ox = t.min[0], oy = t.min[1], oz = t.min[2]
  for (let f = 0; f < t.nT; f++) {
    area += t.faceArea[f]
    const a = t.idx[f * 3] * 3, b = t.idx[f * 3 + 1] * 3, c = t.idx[f * 3 + 2] * 3
    const ax = p[a] - ox, ay = p[a + 1] - oy, az = p[a + 2] - oz
    const bx = p[b] - ox, by = p[b + 1] - oy, bz = p[b + 2] - oz
    const cx = p[c] - ox, cy = p[c + 1] - oy, cz = p[c + 2] - oz
    vol += ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)
  }
  for (let h = 0; h < t.twin.length; h++) if (t.twin[h] === -1 || t.twin[h] === -2) open++
  return {
    vertices: t.nV, triangles: t.nT, min: t.min, max: t.max,
    size: [t.max[0] - t.min[0], t.max[1] - t.min[1], t.max[2] - t.min[2]],
    area, volume: Math.abs(vol / 6), watertight: open === 0 && t.nT > 0, openEdges: open, shells: shells(t).count,
  }
}
