// Small CSG-free solids for tests and the sample repository: extruded plates with holes.
import { ExtrudeGeometry, Path, Shape, Vector2, type BufferGeometry } from 'three'
import type { Flat } from './mesh'
import { iota } from './parse'

export function flatOf(g: BufferGeometry): Flat {
  const p = g.getAttribute('position').array as Float32Array
  const index = g.index ? new Uint32Array(g.index.array) : iota(p.length / 3)
  return { pos: new Float32Array(p), index, nrm: null }
}
export function plate(w: number, h: number, d: number, holes: { x: number; y: number; r: number; n?: number }[] = [], seg = 1) {
  const s = new Shape([new Vector2(-w / 2, -h / 2), new Vector2(w / 2, -h / 2), new Vector2(w / 2, h / 2), new Vector2(-w / 2, h / 2)])
  for (const o of holes) { const p = new Path(); p.absarc(o.x, o.y, o.r, 0, Math.PI * 2, true); s.holes.push(new Path(p.getPoints(o.n ?? 32).slice(0, -1))) }
  return new ExtrudeGeometry(s, { depth: d, bevelEnabled: false, steps: seg })
}
export function join(...f: Flat[]): Flat {
  const pos = new Float32Array(f.reduce((n, x) => n + x.pos.length, 0)), index = new Uint32Array(f.reduce((n, x) => n + x.index.length, 0))
  let v = 0, i = 0
  for (const x of f) { pos.set(x.pos, v * 3); for (const k of x.index) index[i++] = k + v; v += x.pos.length / 3 }
  return { pos, index, nrm: null }
}
