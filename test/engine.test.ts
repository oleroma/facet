import { describe, expect, it } from 'vitest'
import { BoxGeometry, SphereGeometry, TorusKnotGeometry } from 'three'
import { cornerNormals, featureEdges, stats, topo, type Flat } from '../src/engine/mesh'
import { noiseFloor, diff, regions, align, Probe, apply } from '../src/engine/diff'
import { parseOBJ, parseSTL } from '../src/engine/parse'
import { flatOf, join, plate } from '../src/engine/shapes'

const run = (a: Flat, b: Flat, tol = 1e-4) => {
  const A = topo(a), B = topo(b)
  const r = diff(A, B, cornerNormals(a, A), cornerNormals(b, B), { tol })
  return { r, reg: regions(r, tol) }
}
const shift = (f: Flat, x: number, y = 0, z = 0): Flat => ({ ...f, pos: f.pos.map((v, i) => v + [x, y, z][i % 3]) })
const shuffle = (f: Flat): Flat => {
  const n = f.index.length / 3, o = [...Array(n).keys()].map((i) => [(i * 7919) % 10007, i]).sort((a, b) => a[0] - b[0])
  const index = new Uint32Array(f.index.length)
  o.forEach(([, i], j) => index.set(f.index.subarray(i * 3, i * 3 + 3), j * 3))
  return { ...f, index }
}
const box = () => flatOf(new BoxGeometry(10, 10, 10))
const knot = () => flatOf(new TorusKnotGeometry(10, 3, 200, 24))

describe('mesh', () => {
  it('measures a cube', () => {
    const s = stats(topo(box()))
    expect(s).toMatchObject({ vertices: 8, triangles: 12, watertight: true, shells: 1 })
    expect(s.volume).toBeCloseTo(1000); expect(s.area).toBeCloseTo(600)
    expect(featureEdges(topo(box())).length / 6).toBe(12)
  })
})

describe('diff', () => {
  it('finds nothing between equal meshes, even in another face order', () => {
    expect(run(knot(), knot()).r.identical).toBe(true)
    expect(run(knot(), shuffle(knot())).r.identical).toBe(true)
  })
  it('tracks one tiny moved vertex as moved, not as removed and added', () => {
    for (const f of [(x: Flat) => x, shuffle]) {
      const b = f(knot()); const t = topo(b)
      const v = 1234
      const p = [t.pos[v * 3], t.pos[v * 3 + 1], t.pos[v * 3 + 2]]
      b.pos = b.pos.slice()
      for (let i = 0; i < b.pos.length; i += 3) if (b.pos[i] === p[0] && b.pos[i + 1] === p[1] && b.pos[i + 2] === p[2]) b.pos[i] += 0.01
      const { r, reg } = run(knot(), b)
      expect(r.counts).toMatchObject({ vMoved: 1, vAdded: 0, vRemoved: 0, fMoved: 6, fAdded: 0, fRemoved: 0 })
      expect(r.maxMove).toBeCloseTo(0.01, 4)
      expect(reg.length).toBe(1)
    }
  })
  it('calls a re-triangulated face the same shape', () => {
    const { r, reg } = run(plate(20, 20, 2).index ? box() : flatOf(plate(20, 20, 2)), flatOf(plate(20, 20, 2, [], 4)))
    expect(r.identical).toBe(false)
    expect(r.maxDev).toBeLessThan(1e-5)
    expect(reg.length).toBe(0)
  })
  it('shows a hole drilled in the middle of two big triangles', () => {
    const { r, reg } = run(flatOf(plate(40, 40, 4)), flatOf(plate(40, 40, 4, [{ x: 8, y: 0, r: 3 }])))
    expect(reg.length).toBe(1)
    expect(reg[0].kind).toBe('removed')
    expect(reg[0].center[0]).toBeCloseTo(8, 0)
    expect(reg[0].radius).toBeLessThan(6)
    // Old surface over the hole: two discs. New surface: the hole's wall. Nothing else differs.
    let area = 0
    for (let i = 0; i < r.a.dev.length; i += 3) if (r.a.dev.slice(i, i + 3).every((d) => Math.abs(d) > 1e-4)) {
      const p = r.a.pos.subarray(i * 3, i * 3 + 9)
      area += Math.abs((p[3] - p[0]) * (p[7] - p[1]) - (p[6] - p[0]) * (p[4] - p[1])) / 2
      expect(r.a.dev[i]).toBeGreaterThan(0)
    }
    expect(r.a.dev.length / 3).toBeLessThan(60_000)
    expect(area).toBeGreaterThan(2 * 28.1 * 0.9); expect(area).toBeLessThan(2 * 28.3)
  })
  it('separates two holes in one face, and a boss from a hole', () => {
    expect(run(flatOf(plate(40, 40, 4)), flatOf(plate(40, 40, 4, [{ x: 8, y: 0, r: 3 }, { x: -8, y: 0, r: 2 }]))).reg.length).toBe(2)
    const boss = shift(flatOf(new BoxGeometry(5, 5, 5)), 10, 10, 6.5)
    const { reg } = run(flatOf(plate(40, 40, 4)), join(flatOf(plate(40, 40, 4)), boss))
    expect(reg.length).toBe(1); expect(reg[0].kind).toBe('added')
  })
  it('signs growth and shrinkage', () => {
    const big = flatOf(new SphereGeometry(10.5, 40, 30)), small = flatOf(new SphereGeometry(10, 40, 30))
    const { r } = run(small, big)
    expect(r.b.dev.every((d) => d > 0)).toBe(true); expect(r.a.dev.every((d) => d < 0)).toBe(true)
    expect(r.maxDev).toBeGreaterThan(0.48); expect(r.maxDev).toBeLessThan(0.51)
  })
  it('recognises a whole-model move', () => {
    const { r } = run(knot(), shift(knot(), 3, 0, -1))
    expect(r.rigid!.move.map((v) => Math.round(v * 100) / 100 + 0)).toEqual([3, 0, -1])
  })
  it('pairs one moved part of an assembly', () => {
    const screw = flatOf(new SphereGeometry(2, 16, 12)), far = flatOf(new SphereGeometry(1, 8, 6))
    const { r } = run(join(knot(), shift(screw, 30)), join(shift(far, 0, 40), knot(), shift(screw, 32)))
    expect(r.counts.vRemoved).toBe(0); expect(r.maxMove).toBeCloseTo(2, 4)
  })
  it('aligns a turned copy with another face order', () => {
    const c = Math.cos(0.15), s = Math.sin(0.15), a = shuffle(knot())
    const b = knot()
    b.pos = b.pos.slice()
    for (let i = 0; i < b.pos.length; i += 3) { const x = b.pos[i], y = b.pos[i + 1]; b.pos[i] = c * x - s * y + 1; b.pos[i + 1] = s * x + c * y }
    const m = align(topo(a), new Probe(topo(b)))
    const p = apply(m, 10, 0, 0)
    expect(p[0]).toBeCloseTo(c * 10 + 1, 1); expect(p[1]).toBeCloseTo(s * 10, 1)
  })
})

describe('parsers', () => {
  const enc = (s: string) => new TextEncoder().encode(s).buffer as ArrayBuffer
  it('reads OBJ quads, negative indices, materials and exponents', () => {
    const r = parseOBJ(enc('# x\nmtllib a b.mtl\nv 0 0 0\nv 1e0 0 0\nv 1.0 1.50 0\nv 0 1 -2.5E-1\nvt 0 1\nusemtl red\nf 1/1 2/1 3/1 4/1\nusemtl blue\nf -4 -3 -2\n'))
    expect(r.mtllib).toBe('a b.mtl')
    expect(r.flat.index.length).toBe(9)
    expect(r.groups).toEqual([{ material: 'red', start: 0, count: 6 }, { material: 'blue', start: 6, count: 3 }])
    expect([...r.flat.pos.slice(15, 18)]).toEqual([0, 1, -0.25])
  })
  it('reads both kinds of STL', () => {
    const a = parseSTL(enc('solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 -1.5e-1 0\nendloop\nendfacet\nendsolid'))
    expect(a.pos[7]).toBeCloseTo(-0.15)
    const b = new ArrayBuffer(134); new Uint8Array(b).set(new TextEncoder().encode('solid binary')); const v = new DataView(b); v.setUint32(80, 1, true); v.setFloat32(96, 5, true)
    expect(parseSTL(b).pos[0]).toBe(5)
  })
})

describe('outline edges on imperfect meshes', () => {
  /** The side wall of a tapered tube, one quad per segment, with room to break it in different ways. */
  const N = 100
  const at = (i: number, z: number, r = 20 + z / 4): number[] => { const a = ((i % N) / N) * Math.PI * 2; return [r * Math.cos(a), r * Math.sin(a), z] }
  const wall = (quad: (i: number, a: number[], b: number[], c: number[], d: number[]) => number[][]): Flat => {
    const pos = Array.from({ length: N }, (_, i) => quad(i, at(i, 0), at(i + 1, 0), at(i + 1, 10), at(i, 10))).flat(2)
    return { pos: new Float32Array(pos), index: Uint32Array.from({ length: pos.length / 3 }, (_, i) => i), nrm: null }
  }
  /** Lines running up the wall; the two rims are real borders. */
  const upright = (f: Flat) => {
    const e = featureEdges(topo(f)); let n = 0
    for (let i = 0; i < e.length; i += 6) if (Math.abs(e[i + 2] - e[i + 5]) > 1e-3) n++
    return { upright: n, rim: e.length / 6 - n }
  }
  const mid = (a: number[], b: number[], s: number) => a.map((x, k) => x + (b[k] - x) * s)

  it('leaves a clean wall alone', () => {
    expect(upright(wall((_, a, b, c, d) => [a, b, c, a, c, d]))).toEqual({ upright: 0, rim: 200 })
  })
  it('ignores slivers left by a boolean cut', () => {
    // A needle along each seam, tilted out of the surface by about its own width.
    const f = wall((i, a, b, c, d) => {
      const n = at(i, 0, 20.0004); n[0] += 0.0003 * Math.sin(i); n[1] -= 0.0003 * Math.cos(i)
      return [n, b, c, n, c, d, a, n, d]
    })
    expect(upright(f).upright).toBe(0)
  })
  it('ignores seams that differ in the last digits', () => {
    expect(upright(wall((i, a, b, c, d) => { const s = i % 2 ? 1.00001 : 1; return [a, b, c, a, c, d].map((p) => p.map((x) => x * s)) })).upright).toBe(0)
  })
  it('ignores seams split at different heights on each side', () => {
    expect(upright(wall((i, a, b, c, d) => (i % 2 ? [a, b, c, a, c, d] : [a, b, mid(b, c, 0.4), a, mid(b, c, 0.4), c, a, c, d]))).upright).toBe(0)
  })
  it('ignores flipped and doubled faces', () => {
    expect(upright(wall((i, a, b, c, d) => (i % 2 ? [a, b, c, a, c, d] : [b, a, c, c, a, d]))).upright).toBe(0)
    expect(upright(wall((_, a, b, c, d) => [a, b, c, a, c, d, a, b, c, a, c, d])).upright).toBe(0)
  })
  it('keeps real openings and creases', () => {
    expect(upright(wall((i, a, b, c, d) => (i === 7 ? [] : [a, b, c, a, c, d])))).toEqual({ upright: 2, rim: 198 })
    // A box whose faces are cut apart by a hair still shows its twelve edges.
    const b = box(); const p = b.index.length
    const pos = new Float32Array(p * 3)
    for (let c = 0; c < p; c++) for (let k = 0; k < 3; k++) pos[c * 3 + k] = b.pos[b.index[c] * 3 + k] * (1 + Math.floor(c / 6) * 1e-6)
    const e = featureEdges(topo({ pos, index: Uint32Array.from({ length: p }, (_, i) => i), nrm: null }))
    const seen = new Set<string>()
    for (let i = 0; i < e.length; i += 6) seen.add([0, 1, 2].map((k) => ((e[i + k] + e[i + k + 3]) / 2).toFixed(2)).join())
    expect(seen.size).toBe(12)
  })
})

describe('a curved model that was exported again', () => {
  // A plate with a round hole, meshed with other triangles, and in the second pair with a wider hole as well.
  const ring = (n: number, r = 6) => flatOf(plate(60, 40, 5, [{ x: -12, y: 0, r: 8, n }, { x: 14, y: 0, r, n }]))
  it('shows nothing where only the triangles changed', () => {
    const { r } = run(ring(64), ring(75))
    expect(r.shown).toMatchObject({ added: 0, removed: 0, moved: 0, same: 1 })
    expect(r.noise).toBeGreaterThan(0)
    expect(regions(r, noiseFloor(r)).length).toBe(0)
  })
  it('still shows a hole that grew by a little', () => {
    const { r } = run(ring(64), ring(75, 6.1))
    const reg = regions(r, noiseFloor(r))
    expect(reg.length).toBe(1)
    expect(reg[0].center[0]).toBeCloseTo(14, 0)
    expect(reg[0].maxDev).toBeCloseTo(0.1, 1)
    expect(r.shown.same).toBeGreaterThan(0.9)
  })
  it('keeps every difference when asked to', () => {
    const a = ring(64), b = ring(75), A = topo(a), B = topo(b)
    expect(diff(A, B, cornerNormals(a, A), cornerNormals(b, B), { tol: 1e-4, clean: false }).maxDev).toBeGreaterThan(0.001)
  })
})
