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
  /** Opposite half-edge of each half-edge; -1 at a border, -2 where more than two faces meet. */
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
      const k = hash3(idx[h], idx[EdgeMap.nxt(h)], 7) & this.mask
      this.next[h] = this.head[k]
      this.head[k] = h
    }
  }
  static nxt(h: number) { return h % 3 === 2 ? h - 2 : h + 1 }
  static prv(h: number) { return h % 3 === 0 ? h + 2 : h - 1 }
  /** First half-edge u→v, or -1. Pass the last result as `after` for the next one. */
  find(u: number, v: number, after = -1) {
    let h = after < 0 ? this.head[hash3(u, v, 7) & this.mask] : this.next[after]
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
  const size = tableSize(n)
  const mask = size - 1
  const table = new Int32Array(size).fill(-1)
  const map = new Uint32Array(n)
  const out = new Float32Array(pos.length)
  let nV = 0
  for (let i = 0; i < n; i++) {
    // "+ 0" turns -0 into 0 so both hash the same.
    const x = pos[i * 3] + 0, y = pos[i * 3 + 1] + 0, z = pos[i * 3 + 2] + 0
    f32[0] = x; f32[1] = y; f32[2] = z
    let k = hash3(u32[0], u32[1], u32[2]) & mask
    let id = -1
    while ((id = table[k]) >= 0) {
      if (out[id * 3] === x && out[id * 3 + 1] === y && out[id * 3 + 2] === z) break
      k = (k + 1) & mask
    }
    if (id < 0) {
      id = nV++
      table[k] = id
      out[id * 3] = x; out[id * 3 + 1] = y; out[id * 3 + 2] = z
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
  for (let h = 0; h < idx.length; h++) {
    const u = idx[h], v = idx[EdgeMap.nxt(h)]
    const t = edges.find(v, u)
    if (t < 0) twin[h] = -1
    else if (edges.find(v, u, t) >= 0) twin[h] = -2
    else twin[h] = t
  }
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

/** Is the edge at half-edge h a visible one: a border, a non-manifold edge, or a crease? */
export function isFeature(t: Topo, h: number, cos: number) {
  const o = t.twin[h]
  if (o < 0) return true
  const f = Math.floor(h / 3) * 3, g = Math.floor(o / 3) * 3
  return t.faceN[f] * t.faceN[g] + t.faceN[f + 1] * t.faceN[g + 1] + t.faceN[f + 2] * t.faceN[g + 2] < cos
}

export function featureEdges(t: Topo, angle = 28): Float32Array {
  const cos = Math.cos((angle * Math.PI) / 180)
  const out: number[] = []
  for (let h = 0; h < t.idx.length; h++) {
    const o = t.twin[h]
    if (o >= 0 && o < h) continue
    const u = t.idx[h], v = t.idx[EdgeMap.nxt(h)]
    if (o === -2 && u > v) continue
    if (isFeature(t, h, cos)) out.push(t.pos[u * 3], t.pos[u * 3 + 1], t.pos[u * 3 + 2], t.pos[v * 3], t.pos[v * 3 + 1], t.pos[v * 3 + 2])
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
  for (let h = 0; h < t.twin.length; h++) if (t.twin[h] < 0) open++
  return {
    vertices: t.nV, triangles: t.nT, min: t.min, max: t.max,
    size: [t.max[0] - t.min[0], t.max[1] - t.min[1], t.max[2] - t.min[2]],
    area, volume: Math.abs(vol / 6), watertight: open === 0 && t.nT > 0, openEdges: open, shells: shells(t).count,
  }
}
