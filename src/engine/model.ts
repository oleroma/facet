import type { Object3D } from 'three'
import type { MeshBVH } from 'three-mesh-bvh'
import type { Stats } from './mesh'

export interface TopoLite { nV: number; nT: number; pos: Float32Array; idx: Uint32Array; twin: Int32Array; faceN: Float32Array; faceArea: Float32Array; min: [number, number, number]; max: [number, number, number]; diag: number }

/** Everything the viewer needs to show one version of one file. */
export interface Model {
  key: string
  name: string
  ext: string
  bytes: number
  up: 'y' | 'z'
  soup: Float32Array
  normals: Int16Array
  /** Like normals, but each triangle flat. */
  facets: Int16Array
  edges: Float32Array
  stats: Stats
  /** Original materials and textures, for formats that have them. */
  scene: Object3D | null
  textured: boolean
  materials: string[]
  color: string | null
  topo: TopoLite | null
  bvh: MeshBVH | null
  ms: number
}
