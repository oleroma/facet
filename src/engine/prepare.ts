// The first steps with any model, inside a worker: read its triangles, then weld them and find normals and edges.
import { cornerNormals, facetNormals, featureEdges, soup, stats, topo, type Flat, type Stats, type Topo } from './mesh'
import { parseOBJ, parseOFF, parseSTL } from './parse'

/** What drawing a model needs. */
export interface Shape { soup: Float32Array; normals: Int16Array; facets: Int16Array; edges: Float32Array; stats: Stats }
export interface Prepared { flat: Flat; topo: Topo; shape: Shape }

/** Above this many triangles, outlines would be a black mass and take seconds. */
const EDGES_UP_TO = 3_000_000

/** The triangles of a format that needs nothing but its own parser, with an OBJ's extras. */
export function parse(ext: string, buf: ArrayBuffer): { flat: Flat; obj?: ReturnType<typeof parseOBJ> } {
  if (ext === 'stl') return { flat: parseSTL(buf) }
  if (ext === 'off') return { flat: parseOFF(buf) }
  const obj = parseOBJ(buf)
  return { flat: obj.flat, obj }
}

export function prepare(flat: Flat): Prepared {
  // Anything times zero is zero, except infinity and what is not a number.
  let bad = 0
  for (let i = 0; i < flat.pos.length; i++) bad += flat.pos[i] * 0
  if (bad !== 0) flat.pos = flat.pos.map((x) => (Number.isFinite(x) ? x : 0))
  const t = topo(flat)
  if (!t.nT) throw new Error('This file has no triangles to show')
  return {
    flat, topo: t,
    shape: { soup: soup(flat), normals: cornerNormals(flat, t), facets: facetNormals(t), edges: t.nT < EDGES_UP_TO ? featureEdges(t) : new Float32Array(0), stats: stats(t) },
  }
}
