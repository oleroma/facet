import { describe, expect, it } from 'vitest'
import { BoxGeometry, SphereGeometry } from 'three'
import { cornerNormals, featureEdges, soup, stats, topo, type Flat } from '../src/engine/mesh'
import { diff, noiseFloor, Probe, regions } from '../src/engine/diff'
import { iota, parseOBJ, parseOFF, parseSTL } from '../src/engine/parse'
import { flatOf, join, plate } from '../src/engine/shapes'

const enc = (s: string) => new TextEncoder().encode(s).buffer as ArrayBuffer
const tris = (l: number[][]): Flat => ({ pos: new Float32Array(l.flat()), index: iota(l.length), nrm: null })
const loose = (f: Flat): Flat => ({ pos: soup(f), index: iota(f.index.length), nrm: null })
const shift = (f: Flat, x: number, y = 0, z = 0): Flat => ({ ...f, pos: f.pos.map((v, i) => v + [x, y, z][i % 3]) })
const run = (a: Flat, b: Flat) => { const A = topo(a), B = topo(b); return diff(A, B, cornerNormals(a, A), cornerNormals(b, B), { tol: B.diag * 1e-5 }) }
const box = () => loose(flatOf(new BoxGeometry(10, 10, 10)))
const facet = 'facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n'

describe('odd files', () => {
  it('reads text STL whatever its name, case or byte order mark', () => {
    for (const s of ['solid vertex_block\n' + facet, ('solid x\n' + facet).toUpperCase(), '\ufeffsolid x\n' + facet]) expect([...parseSTL(enc(s)).pos]).toEqual([0, 0, 0, 1, 0, 0, 0, 1, 0])
    expect([...parseSTL(enc('solid x\n' + facet.replace('1 0 0', '-nan(ind) 7 8'))).pos.slice(3)]).toEqual([0, 7, 8, 0, 1, 0])
  })
  it('reads a binary STL whose count was left at 0', () => { expect(parseSTL(new ArrayBuffer(134)).pos.length).toBe(9) })
  it('fills polygons with inward corners', () => {
    const p = [[1, 2, 0], [0, 2, 0], [0, 0, 0], [2, 0, 0], [2, 1, 0], [1, 1, 0]].map((v) => v.join(' '))
    for (const f of [parseOBJ(enc(p.map((v) => `v ${v}\n`).join('') + 'f 1 2 3 4 5 6\n')).flat, parseOFF(enc(`OFF\n6 1 0\n${p.join('\n')}\n6 0 1 2 3 4 5\n`))]) {
      const t = topo(f)
      expect(stats(t).area).toBeCloseTo(3); expect(Math.min(...[2, 5, 8, 11].map((i) => t.faceN[i]))).toBe(1)
    }
  })
  it('refuses an OFF file with missing vertices', () => { expect(() => parseOFF(enc('OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 9\n'))).toThrow() })
})

describe('odd meshes', () => {
  it('a collapsed triangle does not open a closed model', () => {
    const b = box(), t = topo({ pos: new Float32Array([...b.pos, ...b.pos.slice(0, 6), ...b.pos.slice(0, 3)]), index: iota(39), nrm: null })
    expect(stats(t)).toMatchObject({ watertight: true, openEdges: 0 }); expect(featureEdges(t).length / 6).toBe(12)
  })
  it('draws the edge where a fin leaves a flat sheet', () => {
    const e = featureEdges(topo(tris([[0, 0, 0], [0, 0, 1], [1, 0, 0], [0, 0, 1], [0, 0, 0], [-1, 0, 0], [0, 0, 0], [0, 0, 1], [0, 1, 0]])))
    let n = 0
    for (let i = 0; i < e.length; i += 6) if (e.slice(i, i + 6).every((v, k) => k % 3 === 2 || v === 0)) n++
    expect(n).toBeGreaterThan(0)
  })
  it('knows the inside next to a face without area', () => {
    const p = new Probe(topo(tris([[0, 0, 0], [10, 0, 0], [5, 0, 0], [0, 0, 0], [5, 0, 0], [0, 10, 0], [5, 0, 0], [10, 0, 0], [0, 10, 0], [10, 0, 0], [0, 0, 0], [0, -10, 0]])))
    for (let x = 2; x < 9; x++) expect(p.at(x, 0, -1)).toBeCloseTo(-1)
  })
})

describe('diff, harder cases', () => {
  it('finds nothing between equal meshes with doubled faces', () => { const b = join(box(), box()); expect(run(b, b).identical).toBe(true) })
  it('does not take a regular shape written from another segment for a turned one', () => {
    const N = 48, p = (i: number, z: number) => { const a = ((i % N) / N) * 2 * Math.PI; return [5 * Math.cos(a), 5 * Math.sin(a), z] }
    const tube = (from: number) => tris(Array.from({ length: N }, (_, j) => { const i = j + from; return [p(i, 0), p(i + 1, 0), p(i + 1, 9), p(i, 0), p(i + 1, 9), p(i, 9)] }).flat())
    expect(run(tube(0), tube(7)).identical).toBe(true)
    expect(run(tube(0), shift(tube(0), 3)).rigid!.move[0]).toBeCloseTo(3)
  })
  it('keeps two far changes apart on a big model that was meshed again', () => {
    const big = (n: number, x: number[]) => loose(join(...[0, 1, 2, 3, 4].map((i) => shift(flatOf(new SphereGeometry(10, n, n)), i * 30)), ...x.map((v) => shift(flatOf(new BoxGeometry(4, 4, 4)), v, 0, 20))))
    const r = run(big(80, []), big(90, [0, 120]))
    expect(regions(r, noiseFloor(r)).length).toBe(2)
  })
  it('shows a small change beside a coarse curve that stayed the same', () => {
    const ball = shift(flatOf(new SphereGeometry(20, 16, 12)), 60), block = shift(flatOf(new BoxGeometry(1, 1, 1)), -40)
    const r = run(join(ball, flatOf(plate(40, 40, 4))), join(ball, flatOf(plate(40, 40, 3.7)), block))
    expect(regions(r, noiseFloor(r)).map((g) => g.kind).sort()).toEqual(['added', 'removed'])
  })
})

it('draws the rim of a hole as strong as the hole changed there', () => {
  // The new hole is 1 wider and 0.5 to the side. Its corners are elsewhere, so many are paired with corners far along the old rim.
  const n = 24
  const plate = (r: number, turn: number, aside: number) => {
    const at = (i: number, r: number, z: number, inner: boolean) => { const a = (inner ? turn : 0) + (i * 2 * Math.PI) / n; return [r * Math.cos(a) + (inner ? aside : 0), r * Math.sin(a), z] }
    return tris(Array.from({ length: n }, (_, i) => ([[10, 5, r, 5], [r, 5, r, -5], [r, -5, 10, -5], [10, -5, 10, 5]] as const).flatMap(([p, y, q, z]) => { const a = at(i, p, y, p === r), b = at(i + 1, p, y, p === r), c = at(i + 1, q, z, q === r), d = at(i, q, z, q === r); return [a, c, b, a, d, c] })).flat())
  }
  const d = run(plate(5, 0, 0), plate(6, 0.6, 0.5)), e = d.b.edges
  const rim = [...d.b.edgeVal].flatMap((v, i) => (v >= 0 && e[i * 6 + 2] === 5 && e[i * 6 + 5] === 5 && Math.hypot(e[i * 6], e[i * 6 + 1]) < 8 ? [{ v, x: (e[i * 6] + e[i * 6 + 3]) / 2 }] : [])).sort((p, q) => p.x - q.x)
  expect(rim.length).toBe(n)
  // 0.5 on one side, 1.5 on the other.
  expect(rim[0].v).toBeCloseTo(0.5, 0); expect(rim[0].v).toBeLessThan(0.7); expect(rim[n - 1].v).toBeGreaterThan(1.4); expect(rim[n - 1].v).toBeLessThan(1.7)
})
describe('outline of a hole', () => {
  // A round hole whose rim has a few edges much shorter than the others, as cutting a mesh leaves them.
  const angles = Array.from({ length: 24 }, (_, i) => (i * Math.PI) / 12).flatMap((a) => (a ? [a] : [a, 0.002, 0.004]))
  const rim = angles.map((a) => [3 * Math.cos(a), 3 * Math.sin(a)]), n = rim.length
  const out = rim.map(([x, y]) => { const k = 10 / Math.max(Math.abs(x), Math.abs(y)); return [x * k, y * k] })
  const quads = (f: (i: number, j: number) => number[][]) => rim.flatMap((_, i) => { const [a, b, c, d] = f(i, (i + 1) % n); return [a, b, c, a, c, d] })
  const plate = [...quads((i, j) => [[...rim[i], 2], [...out[i], 2], [...out[j], 2], [...rim[j], 2]]), ...quads((i, j) => [[...rim[j], 0], [...out[j], 0], [...out[i], 0], [...rim[i], 0]]), ...quads((i, j) => [[...out[i], 0], [...out[j], 0], [...out[j], 2], [...out[i], 2]])]
  // Under its short edges the wall is cut so close to the top that no change can be seen there.
  const wall = (from: (i: number) => number, to: (i: number) => number) => quads((i, j) => [[...rim[j], from(i)], [...rim[i], from(i)], [...rim[i], to(i)], [...rim[j], to(i)]])
  const cut = (i: number) => (i < 2 ? 1.9999 : 1)
  const holed = tris([...plate, ...wall(() => 0, cut), ...wall(cut, () => 2)])
  const lid = (l: number[][], z: number) => l.slice(2).flatMap((p, i) => [l[0], l[i + 1], p].map((q) => [...q, z]))
  /** The changed edges round the top of the hole that are drawn. */
  const shown = (plain: Flat) => {
    const d = run(plain, holed), e = d.b.edges, onRim = (i: number) => e[i + 2] === 2 && Math.hypot(e[i], e[i + 1]) < 3.1
    return [...d.b.edgeVal].filter((v, i) => v > noiseFloor(d) && onRim(i * 6) && onRim(i * 6 + 3)).length
  }
  it('is there when the triangles of the plain face already met along it', () => { expect(shown(tris([...plate, ...lid(rim, 2), ...lid([...rim].reverse(), 0)]))).toBe(n) })
  it('has no gaps where its edges are very short', () => { expect(shown(tris([...quads((i, j) => [[...out[i], 0], [...out[j], 0], [...out[j], 2], [...out[i], 2]]), ...lid(out, 2), ...lid([...out].reverse(), 0)]))).toBe(n) })
})
