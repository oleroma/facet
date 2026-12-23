import { describe, expect, it } from 'vitest'
import { BoxGeometry, SphereGeometry, TorusKnotGeometry } from 'three'
import { cornerNormals, featureEdges, stats, topo, type Flat } from '../src/engine/mesh'
import { diff, regions, align, Probe, apply } from '../src/engine/diff'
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
