import {
  BufferAttribute, BufferGeometry, Color, DoubleSide, Group, InstancedMesh, LoadingManager, Matrix3, Matrix4, Mesh, MeshStandardMaterial, SkinnedMesh, SRGBColorSpace, Texture, TextureLoader, Vector3, Vector4,
  type Material, type Object3D,
} from 'three'
import { MeshBVH } from 'three-mesh-bvh'
import type { Flat } from './mesh'
import type { Model } from './model'
import type { Pipe } from './pool'

/** Reads a file that sits next to the model: textures, .bin buffers, .mtl libraries. */
export type Sibling = (rel: string) => Promise<Uint8Array>

export const Z_UP = new Set(['stl', '3mf', 'amf', 'off', '3ds'])
let draco: any, ktx2: any

export interface LoadInput { key: string; name: string; data: Uint8Array; sibling: Sibling; renderer?: any; early?: (m: Model) => void }

export async function loadModel(pipe: Pipe, i: LoadInput): Promise<Model> {
  const t0 = performance.now()
  const ext = i.name.split('.').pop()!.toLowerCase()
  const bytes = i.data.byteLength
  if (!bytes) throw new Error('This file is empty')
  // A view on a bigger buffer cannot be transferred alone.
  const buf = (i.data.byteOffset === 0 && i.data.byteLength === i.data.buffer.byteLength ? i.data.buffer : i.data.slice().buffer) as ArrayBuffer
  let out: any, scene: Object3D | null = null
  if (ext === 'stl' || ext === 'off' || ext === 'obj') {
    out = await pipe.call('load', { key: i.key, ext, buf, early: !!i.early }, [buf], (f) => i.early?.({
      key: i.key + '~early', name: i.name, ext, bytes, up: Z_UP.has(ext) ? 'z' : 'y', soup: f.soup, normals: f.normals, facets: f.normals, edges: new Float32Array(0), scene: null, textured: false, materials: [], color: null, topo: null, bvh: null, ms: performance.now() - t0,
      stats: { vertices: 0, triangles: f.soup.length / 9, min: f.min, max: f.max, size: [0, 1, 2].map((k) => f.max[k] - f.min[k]) as any, area: 0, volume: 0, watertight: false, openEdges: 0, shells: 0 },
    }))
    if (out.extra) scene = await objScene(out.extra, i.sibling)
  } else {
    scene = await parseScene(ext, buf, i)
    const flat = trianglesOf(scene, ext)
    out = await pipe.call('prep', { key: i.key, flat }, buffersOf(flat))
    if (ext === 'ply' && !hasVertexColors(scene)) scene = null
  }
  const mats = scene ? listMaterials(scene) : []
  return {
    key: i.key, name: i.name, ext, bytes, up: Z_UP.has(ext) ? 'z' : 'y', soup: out.soup, normals: out.normals, facets: out.facets, edges: out.edges, stats: out.stats,
    scene, textured: !!scene, materials: mats, color: null, topo: out.topo, bvh: null, ms: performance.now() - t0,
  }
}

function trianglesOf(scene: Object3D, ext: string): Flat {
  const flat = flatten(scene)
  if (!flat.index.length) throw new Error(ext === 'ply' ? 'This PLY file is a point cloud, which Facet cannot show yet' : 'This file has no triangles to show')
  return flat
}
export const buffersOf = (f: Flat) => [...new Set([f.pos, f.index, ...(f.nrm ? [f.nrm] : [])].map((x) => x.buffer as ArrayBuffer))]

/** Only the shape of a model in a format of three.js, without its textures: enough for a small picture. */
export async function loadShape(ext: string, buf: ArrayBuffer, sibling: Sibling): Promise<Flat> {
  return trianglesOf(await parseFile(ext, buf, { sibling, bare: true }), ext)
}

/** Whether a worker can read this file: these formats need no page, and all of the model is in the file. */
export function readsAlone(ext: string, buf: ArrayBuffer): boolean {
  if (ext === 'glb') return !(gltfJson(ext, buf).buffers ?? []).some((b: any) => b.uri)
  return ['stl', 'off', 'obj', 'ply'].includes(ext)
}

/** Build the picking tree in the worker and attach it. */
export async function attachBVH(pipe: Pipe, m: Model) {
  if (m.bvh || !m.topo) return
  const s = await pipe.call('bvh', { key: m.key })
  const g = new BufferGeometry()
  g.setAttribute('position', new BufferAttribute(m.topo.pos, 3))
  g.setIndex(new BufferAttribute(m.topo.idx, 1))
  s.index = m.topo.idx
  m.bvh = MeshBVH.deserialize(s, g, { setIndex: false } as any)
}

function hasVertexColors(o: Object3D) { let c = false; o.traverse((x) => { if ((x as Mesh).geometry?.getAttribute('color')) c = true }); return c }

/** Image file names mentioned anywhere in a binary file. */
function imageNames(buf: ArrayBuffer): string[] {
  const t = new TextDecoder('latin1').decode(buf), out = new Set<string>()
  for (const m of t.matchAll(/\.(png|jpe?g|webp|tga|bmp)/gi)) {
    let a = m.index
    while (a > 0 && m.index - a < 200 && !/[\x00-\x1f"<>|*?:\\/]/.test(t[a - 1])) a--
    if (a < m.index) out.add(t.slice(a, m.index + m[0].length))
    if (out.size >= 200) break
  }
  return [...out]
}

async function parseScene(ext: string, buf: ArrayBuffer, i: LoadInput): Promise<Object3D> {
  const scene = await parseFile(ext, buf, i)
  // A texture that never arrived would paint its surface black.
  scene.traverse((o) => {
    const m = (o as Mesh).material
    for (const x of (Array.isArray(m) ? m : m ? [m] : []) as any[]) for (const k in x) {
      const t = x[k]
      if (t?.isTexture && !t.isCompressedTexture && !t.isDataTexture && !(t.image && (t.image.width || t.image.data))) { x[k] = null; if (k === 'map' && x.color?.getHex() === 0) x.color.set('#b4bac4'); x.needsUpdate = true }
    }
  })
  return scene
}

async function parseFile(ext: string, buf: ArrayBuffer, i: { sibling: Sibling; renderer?: any; bare?: boolean }): Promise<Object3D> {
  const files = new Map<string, string>()
  const manager = new LoadingManager()
  let pending = 0, settle: (() => void) | null = null
  manager.setURLModifier((u) => files.get(decodeURIComponent(u).replace(/\\/g, '/').replace(/^\.\//, '')) ?? files.get(u.split(/[\\/]/).pop()!) ?? u)
  manager.onStart = () => { pending = 1 }
  manager.onLoad = () => { pending = 0; settle?.() }
  /** Fetch companions up front, because old versions live in git, not on disk. */
  const need = async (names: string[]) => {
    await Promise.all([...new Set(names)].filter((n) => n && !/^(data|blob|https?):/i.test(n)).map(async (n) => {
      const rel = decodeURIComponent(n).replace(/\\/g, '/').replace(/^\.\//, '')
      for (const c of [rel, rel.split('/').pop()!]) {
        try { files.set(rel, URL.createObjectURL(new Blob([(await i.sibling(c)) as BlobPart]))); return } catch { /* try beside the model */ }
      }
    }))
  }
  const text = () => new TextDecoder().decode(buf)
  try {
    switch (ext) {
      case 'glb': case 'gltf': {
        const { GLTFLoader } = await import('three/examples/jsm/loaders/GLTFLoader.js')
        const { MeshoptDecoder } = await import('three/examples/jsm/libs/meshopt_decoder.module.js')
        const l = new GLTFLoader(manager)
        l.setMeshoptDecoder(MeshoptDecoder)
        const json = gltfJson(ext, buf)
        const used: string[] = json.extensionsUsed ?? []
        if (used.includes('KHR_draco_mesh_compression')) {
          if (!draco) { const { DRACOLoader } = await import('three/examples/jsm/loaders/DRACOLoader.js'); draco = new DRACOLoader() }
          l.setDRACOLoader(draco)
        }
        if (i.bare) l.register(() => ({ name: 'NO_TEXTURES', loadTexture: () => Promise.resolve(null) }) as any)
        else if (used.includes('KHR_texture_basisu') && i.renderer) {
          if (!ktx2) { const { KTX2Loader } = await import('three/examples/jsm/loaders/KTX2Loader.js'); ktx2 = new KTX2Loader().detectSupport(i.renderer) }
          l.setKTX2Loader(ktx2)
        }
        await need([...(json.buffers ?? []), ...(i.bare ? [] : json.images ?? [])].map((b: any) => b.uri))
        const g = await l.parseAsync(ext === 'gltf' ? text() : buf, '')
        return g.scene
      }
      case 'ply': {
        const { PLYLoader } = await import('three/examples/jsm/loaders/PLYLoader.js')
        const g = new PLYLoader().parse(buf as any)
        const color = !!g.getAttribute('color')
        if (!g.index && !/element face [1-9]/.test(new TextDecoder('latin1').decode(new Uint8Array(buf, 0, Math.min(4096, buf.byteLength))))) return new Group()
        if (!g.getAttribute('normal')) g.computeVertexNormals()
        return new Group().add(new Mesh(g, new MeshStandardMaterial({ color: color ? '#fff' : '#b4bac4', vertexColors: color, roughness: 0.7, side: DoubleSide })))
      }
      case 'fbx': {
        const { FBXLoader } = await import('three/examples/jsm/loaders/FBXLoader.js')
        if (!i.bare) await need(imageNames(buf))
        return new FBXLoader(manager).parse(buf, '')
      }
      case 'dae': {
        const { ColladaLoader } = await import('three/examples/jsm/loaders/ColladaLoader.js')
        const t = text()
        if (!i.bare) await need([...t.matchAll(/<init_from>([^<]+)</g)].map((m) => m[1]))
        const r = new ColladaLoader(manager).parse(t, '')
        if (!r) throw new Error('This Collada file could not be read')
        return r.scene
      }
      case '3mf': { const { ThreeMFLoader } = await import('three/examples/jsm/loaders/3MFLoader.js'); return new ThreeMFLoader(manager).parse(buf) }
      case 'amf': { const { AMFLoader } = await import('three/examples/jsm/loaders/AMFLoader.js'); return new AMFLoader(manager).parse(buf) }
      case '3ds': { const { TDSLoader } = await import('three/examples/jsm/loaders/TDSLoader.js'); return new TDSLoader(manager).parse(buf, '') }
      case 'wrl': { const { VRMLLoader } = await import('three/examples/jsm/loaders/VRMLLoader.js'); return new VRMLLoader(manager).parse(text(), '') }
    }
    throw new Error(`Facet cannot open .${ext} files`)
  } finally {
    // Texture loads can outlive parse(); free the URLs once they settle.
    if (pending) await Promise.race([new Promise<void>((r) => { settle = r }), new Promise((r) => setTimeout(r, 3000))])
    setTimeout(() => { for (const u of files.values()) URL.revokeObjectURL(u) }, 10_000)
  }
}

function gltfJson(ext: string, buf: ArrayBuffer): any {
  if (ext === 'gltf') return JSON.parse(new TextDecoder().decode(buf))
  const v = new DataView(buf)
  if (buf.byteLength < 20 || v.getUint32(0, true) !== 0x46546c67) throw new Error('This is not a valid GLB file')
  return JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 20, v.getUint32(12, true))))
}

export function flatten(root: Object3D): Flat {
  root.updateMatrixWorld(true)
  const items: { mesh: Mesh; m: Matrix4; n: number; i: number }[] = []
  let nv = 0, ni = 0, normals = true
  root.traverse((o) => {
    const mesh = o as Mesh
    if (!mesh.isMesh || !mesh.geometry?.getAttribute('position')) return
    const g = mesh.geometry, n = g.getAttribute('position').count, i = Math.floor((g.index ? g.index.count : n) / 3) * 3
    const add = (m: Matrix4) => { items.push({ mesh, m, n, i }); nv += n; ni += i }
    if ((mesh as InstancedMesh).isInstancedMesh) {
      const im = mesh as InstancedMesh
      for (let k = 0; k < im.count; k++) { const m = new Matrix4(); im.getMatrixAt(k, m); add(m.premultiply(mesh.matrixWorld)) }
    } else add(mesh.matrixWorld)
    if (!g.getAttribute('normal')) normals = false
  })
  const pos = new Float32Array(nv * 3), index = new Uint32Array(ni), nrm = normals && ni ? new Float32Array(nv * 3) : null
  let v0 = 0, i0 = 0
  const p = new Vector3(), turn = new Vector4(), nm = new Matrix3()
  for (const { mesh, m, n, i } of items) {
    const g = mesh.geometry, P = g.getAttribute('position'), N = g.getAttribute('normal')
    const bent = (mesh as SkinnedMesh).isSkinnedMesh || !!mesh.morphTargetInfluences?.some((x) => x)
    nm.getNormalMatrix(m)
    for (let k = 0; k < n; k++) {
      if (bent) mesh.getVertexPosition(k, p); else p.fromBufferAttribute(P, k)
      p.applyMatrix4(m)
      pos[(v0 + k) * 3] = p.x; pos[(v0 + k) * 3 + 1] = p.y; pos[(v0 + k) * 3 + 2] = p.z
      if (nrm) {
        p.fromBufferAttribute(N, k)
        // Bones turn the normals too; a fourth number of 0 leaves their movement out.
        if ((mesh as SkinnedMesh).isSkinnedMesh) { turn.set(p.x, p.y, p.z, 0); (mesh as SkinnedMesh).applyBoneTransform(k, turn as any); p.set(turn.x, turn.y, turn.z) }
        p.applyMatrix3(nm).normalize()
        nrm[(v0 + k) * 3] = p.x; nrm[(v0 + k) * 3 + 1] = p.y; nrm[(v0 + k) * 3 + 2] = p.z
      }
    }
    // Mirrored parts keep their outside on the outside.
    const flip = m.determinant() < 0
    for (let k = 0; k < i; k += 3) for (let c = 0; c < 3; c++) index[i0 + k + c] = v0 + (g.index ? g.index.getX(k + (flip ? 2 - c : c)) : k + (flip ? 2 - c : c))
    v0 += n; i0 += i
  }
  return { pos, index, nrm }
}

async function objScene(e: any, sibling: Sibling): Promise<Object3D | null> {
  const mats = new Map<string, MeshStandardMaterial>()
  if (e.mtllib) {
    let src = ''
    try { src = new TextDecoder().decode(await sibling(e.mtllib)) } catch { /* the library is missing; use plain colours */ }
    let cur: MeshStandardMaterial | null = null
    const jobs: Promise<void>[] = []
    const tex = (rel: string, set: (t: Texture) => void, srgb: boolean) => jobs.push((async () => {
      try {
        const url = URL.createObjectURL(new Blob([(await sibling(rel)) as BlobPart]))
        const t = await new TextureLoader().loadAsync(url)
        URL.revokeObjectURL(url)
        t.wrapS = t.wrapT = 1000
        if (srgb) t.colorSpace = SRGBColorSpace
        set(t)
      } catch { /* missing texture */ }
    })())
    for (const line of src.split(/\r?\n/)) {
      const [, k, v] = line.trim().match(/^(\S+)\s+(.*)$/) ?? []
      if (!k) continue
      if (k === 'newmtl') { cur = new MeshStandardMaterial({ name: v, roughness: 0.7, side: DoubleSide }); mats.set(v, cur); continue }
      if (!cur) continue
      const m = cur, n = v.split(/\s+/).map(Number)
      if (k === 'Kd') m.color.setRGB(n[0], n[1], n[2], SRGBColorSpace)
      else if (k === 'Ke' && n.some((x) => x > 0)) m.emissive.setRGB(n[0], n[1], n[2], SRGBColorSpace)
      else if (k === 'Ns') m.roughness = Math.sqrt(2 / (n[0] + 2))
      else if (k === 'Pr') m.roughness = n[0]
      else if (k === 'Pm') m.metalness = n[0]
      else if (k === 'd' && n[0] < 1) { m.opacity = n[0]; m.transparent = true }
      else if (k === 'Tr' && n[0] > 0) { m.opacity = 1 - n[0]; m.transparent = true }
      else if (k === 'map_Kd') tex(texName(v), (t) => { m.map = t; m.color.set('#fff'); m.needsUpdate = true }, true)
      else if (/^(norm|map_Kn)$/i.test(k)) tex(texName(v), (t) => { m.normalMap = t; m.needsUpdate = true }, false)
    }
    await Promise.all(jobs)
    if (!mats.size && !e.color) return null
  }
  const g = new BufferGeometry()
  g.setAttribute('position', new BufferAttribute(e.pos, 3)); g.setIndex(new BufferAttribute(e.index, 1))
  if (e.uv) g.setAttribute('uv', new BufferAttribute(e.uv, 2))
  if (e.color) g.setAttribute('color', new BufferAttribute(e.color, 3))
  if (e.nrm) g.setAttribute('normal', new BufferAttribute(e.nrm, 3)); else g.computeVertexNormals()
  const list: Material[] = []
  for (const q of e.groups) {
    const m = mats.get(q.material) ?? new MeshStandardMaterial({ name: q.material, color: '#b4bac4', roughness: 0.7, side: DoubleSide })
    if (e.color) (m as MeshStandardMaterial).vertexColors = true
    let k = list.indexOf(m)
    if (k < 0) k = list.push(m) - 1
    g.addGroup(q.start, q.count, k)
  }
  return new Group().add(new Mesh(g, list))
}
/** Drop options such as "-bm 1.0" in front of the file name. */
const texName = (v: string) => v.replace(/^(-\w+\s+([\d.+-]+\s+|on\s+|off\s+|\w+\s+(?=-))*)+/i, '').trim()

/** One comparable line per material, so a recoloured or retextured model shows up as changed. */
export function listMaterials(o: Object3D): string[] {
  const seen = new Set<Material>(), out: string[] = []
  o.traverse((x) => {
    const m = (x as Mesh).material
    if (!m || !(x as Mesh).isMesh) return
    for (const y of Array.isArray(m) ? m : [m]) {
      if (seen.has(y)) continue
      seen.add(y)
      const s = y as MeshStandardMaterial
      const f = [`colour ${s.color ? '#' + new Color(s.color).getHexString() : '-'}`]
      if (s.roughness !== undefined) f.push(`roughness ${s.roughness.toFixed(2)}`, `metalness ${s.metalness.toFixed(2)}`)
      if (s.opacity < 1) f.push(`opacity ${s.opacity.toFixed(2)}`)
      for (const k of ['map', 'normalMap', 'roughnessMap', 'metalnessMap', 'emissiveMap', 'aoMap'] as const) if (s[k]) f.push(`${k} ${imageHash(s[k]!)}`)
      out.push(`${y.name || 'Material ' + seen.size}\t${f.join('\t')}`)
    }
  })
  return out
}

function imageHash(t: Texture): string {
  try {
    const img = t.image as any
    const c = new OffscreenCanvas(24, 24), g = c.getContext('2d', { willReadFrequently: true })!
    g.drawImage(img, 0, 0, 24, 24)
    let h = 2166136261
    for (const v of g.getImageData(0, 0, 24, 24).data) h = Math.imul(h ^ v, 16777619)
    return `${img.width}×${img.height} ${(h >>> 0).toString(16).slice(0, 6)}`
  } catch { return 'present' }
}

export function materialChanges(a: string[], b: string[]): { name: string; what: string }[] {
  const read = (l: string[]) => new Map(l.map((s) => { const [n, ...f] = s.split('\t'); return [n, f] as const }))
  const A = read(a), B = read(b), out: { name: string; what: string }[] = []
  for (const [n, f] of B) {
    const o = A.get(n)
    if (!o) { out.push({ name: n, what: 'new material' }); continue }
    const d: string[] = []
    for (const s of f) {
      const [k, ...v] = s.split(' ')
      const was = o.find((x) => x.startsWith(k + ' '))
      if (was !== s) d.push(/map$/i.test(k) ? `${k === 'map' ? 'texture' : k.replace(/Map$/, ' texture')} replaced` : `${k} ${was ? was.slice(k.length + 1) : '-'} → ${v.join(' ')}`)
    }
    for (const s of o) { const k = s.split(' ')[0]; if (/map$/i.test(k) && !f.some((x) => x.startsWith(k + ' '))) d.push('texture removed') }
    if (d.length) out.push({ name: n, what: d.join(', ') })
  }
  for (const n of A.keys()) if (!B.has(n)) out.push({ name: n, what: 'material removed' })
  return out
}

export function disposeModel(m: Model) {
  m.scene?.traverse((o) => {
    const x = o as Mesh
    x.geometry?.dispose()
    for (const y of Array.isArray(x.material) ? x.material : x.material ? [x.material] : []) { for (const v of Object.values(y)) if ((v as Texture)?.isTexture) (v as Texture).dispose(); y.dispose() }
  })
}
