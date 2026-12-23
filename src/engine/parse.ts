// Fast parsers for the formats that carry plain triangles. They run in a worker.
import type { Flat } from './mesh'

export function parseSTL(buf: ArrayBuffer): Flat {
  const n = buf.byteLength
  if (n >= 84) {
    const tris = new DataView(buf).getUint32(80, true)
    // Trust the length over the "solid" prefix: many binary files start with it too.
    if (84 + tris * 50 === n || (84 + tris * 50 < n && !looksAscii(buf))) return binarySTL(buf, tris)
  }
  if (!looksAscii(buf)) {
    if (n < 84) throw new Error('This STL file is incomplete')
    return binarySTL(buf, Math.floor((n - 84) / 50))
  }
  return asciiSTL(buf)
}

function looksAscii(buf: ArrayBuffer) {
  const head = new TextDecoder('latin1').decode(new Uint8Array(buf, 0, Math.min(1024, buf.byteLength)))
  return /^\s*solid/.test(head) && (/facet|endsolid/.test(head) || buf.byteLength < 84)
}

function binarySTL(buf: ArrayBuffer, tris: number): Flat {
  const src = new Uint8Array(buf)
  const pos = new Float32Array(tris * 9)
  const dst = new Uint8Array(pos.buffer)
  for (let t = 0, s = 84 + 12, d = 0; t < tris; t++, s += 50, d += 36) for (let i = 0; i < 36; i++) dst[d + i] = src[s + i]
  return { pos, index: iota(tris * 3), nrm: null }
}

function asciiSTL(buf: ArrayBuffer): Flat {
  const b = new Uint8Array(buf)
  const out = new Grow(1 << 16)
  const c = new Cursor(b)
  // Look for "vertex" and read the three numbers behind it.
  for (let i = 0; i < b.length - 6; i++) {
    if ((b[i] | 32) === 118 && (b[i + 1] | 32) === 101 && (b[i + 2] | 32) === 114 && (b[i + 3] | 32) === 116 && (b[i + 5] | 32) === 120) {
      c.i = i + 6
      out.push3(c.num(), c.num(), c.num())
      i = c.i - 1
    }
  }
  const pos = out.done()
  const whole = Math.floor(pos.length / 9) * 9
  return { pos: pos.slice(0, whole), index: iota(whole / 3), nrm: null }
}

export function iota(n: number) { const a = new Uint32Array(n); for (let i = 0; i < n; i++) a[i] = i; return a }

class Grow {
  a: Float32Array
  n = 0
  constructor(cap: number) { this.a = new Float32Array(cap) }
  room(k: number) { if (this.n + k > this.a.length) { const b = new Float32Array(this.a.length * 2 + k); b.set(this.a); this.a = b } }
  push3(x: number, y: number, z: number) { this.room(3); this.a[this.n++] = x; this.a[this.n++] = y; this.a[this.n++] = z }
  done() { return this.a.slice(0, this.n) }
}

class GrowU {
  a = new Uint32Array(1 << 16)
  n = 0
  push(x: number) { if (this.n === this.a.length) { const b = new Uint32Array(this.a.length * 2); b.set(this.a); this.a = b } this.a[this.n++] = x }
  done() { return this.a.slice(0, this.n) }
}

const POW = Array.from({ length: 64 }, (_, i) => 10 ** i)

class Cursor {
  i = 0
  constructor(public b: Uint8Array) {}
  blank() { const b = this.b; while (b[this.i] === 32 || b[this.i] === 9) this.i++ }
  eol() { const c = this.b[this.i]; return c === undefined || c === 10 || c === 13 || c === 35 }
  line() { const b = this.b; while (this.i < b.length && b[this.i] !== 10) this.i++; this.i++ }
  /** Decimal number. Exact to float32 for anything an exporter writes. */
  num(): number {
    const b = this.b
    while (b[this.i] <= 32) this.i++
    const s = this.i
    let neg = false
    if (b[this.i] === 45) { neg = true; this.i++ } else if (b[this.i] === 43) this.i++
    let m = 0, digits = 0, exp = 0, c = b[this.i]
    while (c >= 48 && c <= 57) { if (digits < 17) { m = m * 10 + c - 48; if (m) digits++ } else exp++; c = b[++this.i] }
    if (c === 46) { c = b[++this.i]; while (c >= 48 && c <= 57) { if (digits < 17) { m = m * 10 + c - 48; exp--; if (m) digits++ } c = b[++this.i] } }
    if (c === 101 || c === 69) {
      let en = false, e = 0
      c = b[++this.i]
      if (c === 45) { en = true; c = b[++this.i] } else if (c === 43) c = b[++this.i]
      while (c >= 48 && c <= 57) { e = e * 10 + c - 48; c = b[++this.i] }
      exp += en ? -e : e
    }
    if (this.i === s) { while (b[this.i] > 32) this.i++; return 0 }
    const v = exp === 0 ? m : exp < 0 ? (exp > -64 ? m / POW[-exp] : 0) : m * (exp < 64 ? POW[exp] : Infinity)
    return neg ? -v : v
  }
  int(): number {
    const b = this.b
    let neg = false, v = 0
    if (b[this.i] === 45) { neg = true; this.i++ }
    while (b[this.i] >= 48 && b[this.i] <= 57) v = v * 10 + b[this.i++] - 48
    return neg ? -v : v
  }
  word() { this.blank(); const s = this.i; while (this.b[this.i] > 32) this.i++; return new TextDecoder().decode(this.b.subarray(s, this.i)) }
  rest() { this.blank(); const s = this.i; while (this.i < this.b.length && this.b[this.i] !== 10 && this.b[this.i] !== 13) this.i++; return new TextDecoder().decode(this.b.subarray(s, this.i)).trim() }
}

export interface ObjGroup { material: string; start: number; count: number }
export interface ObjResult { flat: Flat; uv: Float32Array | null; color: Float32Array | null; groups: ObjGroup[]; mtllib: string | null }

export function parseOBJ(buf: ArrayBuffer): ObjResult {
  const c = new Cursor(new Uint8Array(buf))
  const b = c.b
  const v = new Grow(1 << 16), vt = new Grow(1 << 12), vn = new Grow(1 << 12), col = new Grow(16)
  const fv = new GrowU(), ft = new GrowU(), fn = new GrowU()
  let mtllib: string | null = null, mat = '', hasT = false, hasN = false
  const groups: ObjGroup[] = [{ material: '', start: 0, count: 0 }]
  const pv: number[] = [], pt: number[] = [], pn: number[] = []
  while (c.i < b.length) {
    c.blank()
    const a = b[c.i], a2 = b[c.i + 1]
    if (a === 118 && a2 <= 32) {
      c.i++
      v.push3(c.num(), c.num(), c.num())
      c.blank()
      if (!c.eol()) {
        const r = c.num(); c.blank()
        if (!c.eol()) { const g = c.num(); c.blank(); if (!c.eol()) { while (col.n < v.n - 3) col.push3(1, 1, 1); col.push3(r, g, c.num()) } }
      }
    } else if (a === 118 && a2 === 116) { c.i += 2; const x = c.num(); c.blank(); vt.push3(x, c.eol() ? 0 : c.num(), 0) }
    else if (a === 118 && a2 === 110) { c.i += 2; vn.push3(c.num(), c.num(), c.num()) }
    else if (a === 102 && a2 <= 32) {
      c.i++
      pv.length = pt.length = pn.length = 0
      for (;;) {
        c.blank()
        if (c.eol()) break
        if (b[c.i] === 92) { c.line(); continue }
        const s = c.i
        let i = c.int(), t = 0, n = 0
        if (b[c.i] === 47) { c.i++; if (b[c.i] !== 47) t = c.int(); if (b[c.i] === 47) { c.i++; n = c.int() } }
        if (c.i === s) { c.i++; continue }
        i = i < 0 ? v.n / 3 + i : i - 1
        t = t < 0 ? vt.n / 3 + t : t - 1
        n = n < 0 ? vn.n / 3 + n : n - 1
        pv.push(i); pt.push(t); pn.push(n)
      }
      for (let k = 2; k < pv.length; k++)
        for (const j of [0, k - 1, k]) {
          fv.push(pv[j]); ft.push(pt[j] >= 0 ? pt[j] : 0xffffffff); fn.push(pn[j] >= 0 ? pn[j] : 0xffffffff)
          if (pt[j] >= 0) hasT = true
          if (pn[j] >= 0) hasN = true
        }
    } else if (a === 117 && a2 === 115) {
      c.word(); mat = c.rest()
      const g = groups[groups.length - 1]
      g.count = fv.n - g.start
      if (g.count) groups.push({ material: mat, start: fv.n, count: 0 })
      else g.material = mat
    } else if (a === 109 && a2 === 116) { c.word(); mtllib = c.rest() }
    c.line()
  }
  const last = groups[groups.length - 1]
  last.count = fv.n - last.start
  const V = v.done(), VT = vt.a, VN = vn.a, iv = fv.done(), it = ft.done(), inn = fn.done()
  while (col.n && col.n < v.n) col.push3(1, 1, 1)
  const n = iv.length
  const nv = V.length / 3
  for (let i = 0; i < n; i++) if (iv[i] >= nv) throw new Error('This OBJ file refers to vertices it does not contain')
  const nrm = hasN ? new Float32Array(n * 3) : null
  const uv = hasT ? new Float32Array(n * 2) : null
  const color = col.n ? new Float32Array(n * 3) : null
  if (!nrm && !uv && !color) return { flat: { pos: V, index: iv, nrm: null }, uv, color, groups: groups.filter((g) => g.count), mtllib }
  const pos = new Float32Array(n * 3)
  for (let i = 0; i < n; i++) {
    const p = iv[i] * 3
    pos[i * 3] = V[p]; pos[i * 3 + 1] = V[p + 1]; pos[i * 3 + 2] = V[p + 2]
    if (nrm && inn[i] !== 0xffffffff) { const q = inn[i] * 3; nrm[i * 3] = VN[q]; nrm[i * 3 + 1] = VN[q + 1]; nrm[i * 3 + 2] = VN[q + 2] }
    if (uv && it[i] !== 0xffffffff) { const q = it[i] * 3; uv[i * 2] = VT[q]; uv[i * 2 + 1] = VT[q + 1] }
    if (color) { color[i * 3] = col.a[p]; color[i * 3 + 1] = col.a[p + 1]; color[i * 3 + 2] = col.a[p + 2] }
  }
  return { flat: { pos, index: iota(n), nrm }, uv, color, groups: groups.filter((g) => g.count), mtllib }
}

export function parseOFF(buf: ArrayBuffer): Flat {
  const tok = new TextDecoder().decode(buf).replace(/#.*/g, '').split(/\s+/).filter(Boolean)
  let i = 0
  const head = tok[0].match(/^(ST|C|N|4|n)*OFF(.*)$/)
  if (head) { i = 1; if (head[2]) tok.splice(1, 0, head[2]) }
  const nv = +tok[i++], nf = +tok[i++]
  i++
  const color = /C/.test(head?.[1] ?? ''), normal = /N/.test(head?.[1] ?? '')
  const skip = (color ? 4 : 0) + (normal ? 3 : 0)
  const pos = new Float32Array(nv * 3)
  for (let k = 0; k < nv; k++) { for (let j = 0; j < 3; j++) pos[k * 3 + j] = +tok[i++]; i += skip }
  const index: number[] = []
  // Faces may carry trailing colours, so walk by lines for them.
  const lines = new TextDecoder().decode(buf).replace(/#.*/g, '').split('\n').map((l) => l.trim()).filter(Boolean)
  for (const l of lines.slice(-nf)) {
    const p = l.split(/\s+/).map(Number)
    for (let k = 3; k <= p[0]; k++) index.push(p[1], p[k - 1], p[k])
  }
  return { pos, index: new Uint32Array(index), nrm: null }
}
