import {
  AmbientLight, BackSide, BoxGeometry, BufferAttribute, BufferGeometry, Color, DataTexture, DirectionalLight, DoubleSide, FloatType, FrontSide, Group,
  HalfFloatType, InstancedBufferAttribute, InstancedBufferGeometry, InstancedInterleavedBuffer, InterleavedBufferAttribute, DepthTexture, Matrix4, Mesh, MeshBasicMaterial,
  MeshStandardMaterial, NearestFilter, NoToneMapping, Object3D, OrthographicCamera, PCFShadowMap, Plane, PlaneGeometry, PMREMGenerator, Points, Raycaster,
  RGBAFormat, Scene, ShaderMaterial, ShadowMaterial, SRGBColorSpace, Texture, UnsignedIntType, Vector2, Vector3, Vector4, WebGLRenderer, WebGLRenderTarget,
  type Camera, type IUniform, type Material,
} from 'three'
import { MeshBVH } from 'three-mesh-bvh'
import { Controls, type TurnKey } from './controls'
import * as S from './shaders'
import { noiseFloor, type DiffResult, type Region, type Side } from '../engine/diff'
import type { Model } from '../engine/model'

export type Mode = 'changes' | 'heat' | 'overlay' | 'swipe' | 'side' | 'morph' | 'blink'
export type Shade = 'studio' | 'original' | 'clay' | 'metal' | 'zebra' | 'normals' | 'flat' | 'xray'

export interface ViewSettings {
  shade: Shade
  mode: Mode
  edges: boolean
  edgeWidth: number
  wire: boolean
  points: boolean
  smooth: boolean
  grid: boolean
  shadow: boolean
  ortho: boolean
  inertia: boolean
  turnKeys: TurnKey[]
  padSpeed: number
  fov: number
  msaa: number
  samples: number
  scale: number
  ao: number
  aoRadius: number
  env: 'studio' | 'soft' | 'contrast' | 'daylight'
  envRot: number
  exposure: number
  light: number
  tone: 'neutral' | 'aces' | 'agx' | 'none'
  bg: 'auto' | 'black' | 'white' | 'blueprint'
  color: string
  backfaces: boolean
  section: 'off' | 'x' | 'y' | 'z'
  sectionAt: number
  sectionFlip: boolean
  bounds: boolean
  // diff
  tol: number
  range: number
  blend: number
  exaggerate: number
  fade: number
  xrayChanges: boolean
  ghost: boolean
  travel: boolean
  diffEdges: boolean
  diffPoints: boolean
  topo: boolean
  heatSigned: boolean
  palette: 'git' | 'safe' | 'neon'
  blinkMs: number
  pins: boolean
  tinyPins: boolean
  meshNoise: boolean
  dark: boolean
}

export const PALETTES = {
  git: { add: '#22c55e', del: '#f0384b', mod: '#ffb020', topo: '#8b7cf6' },
  safe: { add: '#1f8fff', del: '#ff7a00', mod: '#ffe14d', topo: '#b48cff' },
  neon: { add: '#00f0b5', del: '#ff2d95', mod: '#ffe600', topo: '#7aa2ff' },
}

type U = Record<string, IUniform>
const lin = (c: string) => new Color(c)

interface SideSet {
  same: Mesh; changed: Mesh; ghost: Mesh; edges: LineSet; points: Points; pointsHid: Points; travel: LineSet; group: Group
  /** Typical distance between changed vertices, or 0 if there are few. */
  spacing: number
  room: IUniform
}
interface LineSet { group: Group; front: Mesh; back: Mesh; dispose(): void }

interface Loaded { model: Model; group: Group; body: Mesh; edges: LineSet; scene: Object3D | null }

/** One of the two pictures that are blended for Overlay, Morph and a faded unchanged part. */
type Layer = 'all' | 'old' | 'new' | 'bare'

/** The angle a model is first shown from. */
export const HOME = { az: 0.72, el: 0.42 }

export class Viewer {
  r: WebGLRenderer
  controls: Controls
  scene = new Scene()
  /** Everything in model space; turned so that the model's up is Y. */
  root = new Group()
  settings!: ViewSettings
  a: Loaded | null = null
  b: Loaded | null = null
  sides: { a: SideSet; b: SideSet } | null = null
  result: DiffResult | null = null
  split = 0.5
  blinkOld = false
  holdOld = false
  /** Called after each drawn frame, to place labels on top of the picture. */
  onFrame: () => void = () => {}
  onSamples: (n: number, of: number) => void = () => {}
  center = new Vector3()
  radius = 1
  box = { min: new Vector3(), max: new Vector3() }

  private u: U = {
    uTol: { value: 0 }, uRange: { value: 1 }, uWarp: { value: 1 }, uFrame: { value: 0 }, uTopo: { value: 0 }, uFine: { value: 0 }, uK: { value: 0.45 },
    uAdd: { value: lin('#0f0') }, uDel: { value: lin('#f00') }, uMod: { value: lin('#fa0') }, uTopoC: { value: lin('#88f') }, uHeat: { value: 0 },
    uShade: { value: 0 }, uFlat: { value: 0 }, uWire: { value: 0 }, uPx: { value: 1 }, uBackMark: { value: 0 }, uSectionOn: { value: 0 },
    uWireC: { value: lin('#0b0d10') }, uCap: { value: lin('#8d96a5') }, uTint: { value: 1 }, uRes: { value: new Vector2(1, 1) }, uSpan: { value: 1 },
  }
  private mats: Material[] = []
  private clip = new Plane(new Vector3(0, -1, 0), 0)
  private key = new DirectionalLight(0xffffff, 1.6)
  private keyDir = new Vector3(-0.55, 1.15, 0.75).normalize()
  private ground: Mesh
  private grid: Mesh
  private bounds: LineSet | null = null
  private rt: WebGLRenderTarget | null = null
  private aoRT!: WebGLRenderTarget
  private acc!: [WebGLRenderTarget, WebGLRenderTarget]
  private quad = new Mesh(new PlaneGeometry(2, 2))
  private quadCam = new OrthographicCamera(-1, 1, 1, -1, 0, 1)
  private quadScene = new Scene()
  private ao: ShaderMaterial
  private comp: ShaderMaterial
  private final: ShaderMaterial
  private pmrem: PMREMGenerator
  private envs = new Map<string, Texture>()
  private samples = 0
  private dirty = true
  private raf = 0
  private last = 0
  /** Smoothed time between frames, in ms. */
  private pace = 16
  private running = false
  private w = 0
  private h = 0
  private rtKey = ''
  private white: DataTexture
  private blinkTimer = 0
  private lost = false
  bgColors: [string, string] = ['#2a2d32', '#15171a']

  constructor(public canvas: HTMLCanvasElement, overlay: HTMLElement) {
    this.r = new WebGLRenderer({ canvas, antialias: false, alpha: true, premultipliedAlpha: true, powerPreference: 'high-performance', preserveDrawingBuffer: false })
    this.r.toneMapping = NoToneMapping
    this.r.outputColorSpace = SRGBColorSpace
    this.r.shadowMap.enabled = true
    this.r.shadowMap.type = PCFShadowMap
    this.r.shadowMap.autoUpdate = false
    this.r.localClippingEnabled = true
    this.r.autoClear = false
    this.r.setClearColor(0, 0)
    this.pmrem = new PMREMGenerator(this.r)
    this.controls = new Controls(overlay)
    this.controls.onChange = () => this.invalidate()
    this.controls.view = (x, y) => this.viewAt(x, y)
    this.controls.pick = (x, y) => this.hit(x, y)?.point ?? null
    canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); this.lost = true })
    canvas.addEventListener('webglcontextrestored', () => { this.lost = false; this.rtKey = ''; this.fences = []; this.envs.clear(); this.pmrem = new PMREMGenerator(this.r); this.applyEnv(); this.r.shadowMap.needsUpdate = true; this.invalidate() })

    this.scene.add(this.root, this.key, this.key.target, new AmbientLight(0xffffff, 0.12))
    this.key.castShadow = true
    this.key.shadow.mapSize.set(2048, 2048)
    this.key.shadow.radius = 3
    this.ground = new Mesh(new PlaneGeometry(1, 1).rotateX(-Math.PI / 2), new ShadowMaterial({ opacity: 0.38, depthWrite: false }))
    this.ground.receiveShadow = true
    this.ground.renderOrder = -2
    this.grid = new Mesh(new PlaneGeometry(1, 1).rotateX(-Math.PI / 2), new ShaderMaterial({
      vertexShader: 'varying vec3 vP; void main(){ vec4 w=modelMatrix*vec4(position,1.); vP=w.xyz; gl_Position=projectionMatrix*viewMatrix*w; }',
      fragmentShader: S.GRID_FRAG, transparent: true, depthWrite: false, side: DoubleSide,
      uniforms: { uStep: { value: 1 }, uFade: { value: 1 }, uGridOp: { value: 1 }, uC: { value: lin('#8a93a3') }, uCenter: { value: this.center }, uX: { value: lin('#a8505c') }, uZ: { value: lin('#4a6da8') } },
    }))
    this.grid.renderOrder = -1
    this.scene.add(this.ground, this.grid)

    this.white = new DataTexture(new Uint8Array([255, 255, 255, 255]), 1, 1); this.white.needsUpdate = true
    const quadMat = (fragmentShader: string, uniforms: U) => new ShaderMaterial({ vertexShader: S.QUAD_VERT, fragmentShader, uniforms, depthTest: false, depthWrite: false })
    this.ao = quadMat(S.AO_FRAG, { tDepth: { value: null }, uProj: { value: new Matrix4() }, uInv: { value: new Matrix4() }, uRect: { value: new Vector4(0, 0, 1, 1) }, uTexel: { value: new Vector2() }, uRadius: { value: 1 }, uFrame: { value: 0 }, uStrength: { value: 1 }, uN: { value: 10 } })
    this.comp = quadMat(S.COMP_FRAG, { tColor: { value: null }, tAO: { value: null }, tDepth: { value: null }, tPrev: { value: null }, uAO: { value: 0 }, uBlend: { value: 1 }, uTexel: { value: new Vector2() } })
    this.final = quadMat(S.FINAL_FRAG, { tColor: { value: null }, uBgA: { value: new Color() }, uBgB: { value: new Color() }, uExposure: { value: 1 }, uClear: { value: 0 }, uSplit: { value: 0 }, uPx: { value: 1 }, uVig: { value: 0 }, uTone: { value: 0 }, uRes: { value: new Vector2() } })
    this.quad.frustumCulled = false
    this.quadScene.add(this.quad)
    new ResizeObserver(() => this.invalidate()).observe(canvas.parentElement!)
  }

  // ---- Materials ---------------------------------------------------------

  private body(diff: boolean, o: { old?: boolean; ghost?: boolean } = {}): MeshStandardMaterial & { u: U } {
    const m = new MeshStandardMaterial({ color: '#b4bac4', roughness: 0.52, metalness: 0.02, side: DoubleSide }) as MeshStandardMaterial & { u: U }
    const own: U = { uGhost: { value: o.ghost ? 1 : 0 }, uShared: { value: 0 }, uXray: { value: 0 }, uSideTint: { value: new Color() }, uSideAmt: { value: 0 }, uMorph: { value: o.old ? 0 : 1 }, uOld: { value: o.old ? 1 : 0 } }
    m.u = own
    if (diff) m.defines = { ...m.defines, DIFF: '' }
    // Shadows from the thin side only would leave gaps on open meshes.
    m.shadowSide = DoubleSide
    m.onBeforeCompile = (s) => {
      Object.assign(s.uniforms, this.u, own)
      s.vertexShader = s.vertexShader.replace('#include <common>', '#include <common>\n' + S.VERT_HEAD).replace('#include <beginnormal_vertex>', S.VERT_NORMAL).replace('#include <begin_vertex>', S.VERT_BEGIN)
      s.fragmentShader = s.fragmentShader
        .replace('#include <common>', '#include <common>\n' + S.FRAG_HEAD)
        .replace('#include <clipping_planes_fragment>', S.FRAG_CLIP)
        .replace('#include <color_fragment>', S.FRAG_COLOR)
        .replace('#include <normal_fragment_begin>', S.FRAG_NORMAL)
        .replace('#include <opaque_fragment>', S.FRAG_OUT)
    }
    m.customProgramCacheKey = () => (diff ? 'diff' : 'body')
    if (o.ghost) { m.transparent = true; m.depthWrite = false }
    this.mats.push(m)
    return m
  }

  private lines(kind: 0 | 1 | 2, d: { seg?: Float32Array; a?: Float32Array; b?: Float32Array; ta?: Float32Array; tb?: Float32Array; val?: Float32Array }, o: { old?: boolean; color?: string; width?: number; grow?: number; opacity?: number; bias?: number; room?: IUniform }): LineSet {
    const g = new InstancedBufferGeometry()
    g.setAttribute('position', new BufferAttribute(new Float32Array([0, -1, 0, 1, -1, 0, 1, 1, 0, 0, 1, 0]), 3))
    g.setIndex([0, 1, 2, 0, 2, 3])
    const pair = (x: Float32Array, n1: string, n2: string) => {
      const buf = new InstancedInterleavedBuffer(x, 6, 1)
      g.setAttribute(n1, new InterleavedBufferAttribute(buf, 3, 0)); g.setAttribute(n2, new InterleavedBufferAttribute(buf, 3, 3))
    }
    let n = 0
    if (d.seg) { pair(d.seg, 'iA', 'iB'); n = d.seg.length / 6 }
    if (d.ta) pair(d.ta, 'iTA', 'iTB')
    if (kind === 2) { g.setAttribute('iA', new InstancedBufferAttribute(d.a!, 3)); g.setAttribute('iTA', new InstancedBufferAttribute(d.b!, 3)); n = d.a!.length / 3 }
    if (d.val) g.setAttribute('iV', new InstancedBufferAttribute(d.val, 1))
    g.instanceCount = n
    const own: U = {
      uColor: { value: lin(o.color ?? '#0b0d10') }, uOpacity: { value: o.opacity ?? 1 }, uWidth: { value: o.width ?? 1.2 }, uGrow: { value: o.grow ?? 0 },
      uMorph: { value: o.old ? 0 : 1 }, uOld: { value: o.old ? 1 : 0 }, uBias: { value: o.bias ?? 1 }, uRoom: o.room ?? { value: 1e6 }, uKind: { value: kind },
    }
    const make = (back: boolean) => {
      const m = new ShaderMaterial({
        vertexShader: S.LINE_VERT, fragmentShader: S.LINE_FRAG, transparent: true, depthWrite: false, side: DoubleSide, clipping: true,
        uniforms: { ...this.u, ...own, uOpacity: { value: (o.opacity ?? 1) * (back ? 0.2 : 1) } },
      })
      if (back) m.depthFunc = 5 as any // GreaterDepth: only where something is in front
      this.mats.push(m)
      const mesh = new Mesh(g, m)
      mesh.frustumCulled = false
      mesh.renderOrder = back ? 3 : 4 + kind
      return mesh
    }
    const front = make(false), back = make(true)
    const group = new Group()
    group.add(front, back)
    back.visible = false
    group.visible = n > 0
    return { group, front, back, dispose: () => { g.dispose(); this.drop(front.material as Material); this.drop(back.material as Material) } }
  }

  private programs = new Set<unknown>()
  /**
   * Let go of a material. The graphics driver throws a shader away with its last material and then takes up
   * to a second to build it again, with the view frozen, so the first material of each shader stays.
   */
  private drop(m: Material) {
    const own = [...((this.r.properties.get(m) as { programs?: Map<string, unknown> }).programs?.values() ?? [])]
    if (own.some((p) => !this.programs.has(p))) own.forEach((p) => this.programs.add(p))
    else m.dispose()
    const i = this.mats.indexOf(m); if (i >= 0) this.mats.splice(i, 1)
  }

  // ---- Content -----------------------------------------------------------

  private load(model: Model): Loaded {
    const g = new BufferGeometry()
    g.setAttribute('position', new BufferAttribute(model.soup, 3))
    g.setAttribute('normal', new BufferAttribute(model.normals, 4, true)); g.setAttribute('face', new BufferAttribute(model.facets, 4, true))
    const body = new Mesh(g, this.body(false))
    body.castShadow = body.receiveShadow = true
    body.frustumCulled = false
    const edges = this.lines(0, { seg: model.edges }, { width: 1.1, bias: 1 })
    const group = new Group()
    group.add(body, edges.group)
    if (model.scene) { model.scene.visible = false; group.add(model.scene) }
    this.root.add(group)
    return { model, group, body, edges, scene: model.scene }
  }

  private unload(l: Loaded | null) {
    if (!l) return
    this.root.remove(l.group)
    l.body.geometry.dispose(); this.drop(l.body.material as Material); l.edges.dispose()
    if (l.scene) l.group.remove(l.scene)
  }

  /** Show a model. `keep` leaves the camera where it is, for live reload. */
  setModel(m: Model, keep = false) {
    this.setDiff(null, null)
    this.unload(this.b)
    this.b = this.load(m)
    const up = m.up === 'z' ? -Math.PI / 2 : 0
    this.root.rotation.x = up
    this.root.updateMatrixWorld(true)
    this.measure()
    if (!keep) this.frame(true)
    this.apply(this.settings)
  }

  private measure() {
    const bb = this.box
    bb.min.setScalar(Infinity); bb.max.setScalar(-Infinity)
    const v = new Vector3()
    for (const l of [this.a, this.b]) {
      if (!l) continue
      const { min, max } = l.model.stats
      for (let i = 0; i < 8; i++) {
        v.set(i & 1 ? max[0] : min[0], i & 2 ? max[1] : min[1], i & 4 ? max[2] : min[2]).applyMatrix4(this.root.matrixWorld)
        bb.min.min(v); bb.max.max(v)
      }
    }
    if (!isFinite(bb.min.x)) { bb.min.set(-1, -1, -1); bb.max.set(1, 1, 1) }
    this.center.copy(bb.min).add(bb.max).multiplyScalar(0.5)
    this.radius = Math.max(bb.max.distanceTo(bb.min) / 2, 1e-6)
    this.controls.radius = this.radius
    this.controls.home.copy(this.center)
    this.u.uSpan.value = this.radius
    const R = this.radius
    this.ground.position.set(this.center.x, bb.min.y - R * 0.0012, this.center.z)
    this.ground.scale.setScalar(R * 14)
    this.grid.position.set(this.center.x, bb.min.y - R * 0.002, this.center.z)
    this.grid.scale.setScalar(R * 14)
    const gu = (this.grid.material as ShaderMaterial).uniforms
    gu.uFade.value = R * 5
    gu.uStep.value = Math.pow(10, Math.round(Math.log10(R / 6)))
    const c = this.key.shadow.camera
    c.left = c.bottom = -R * 1.5; c.right = c.top = R * 1.5; c.near = R * 0.1; c.far = R * 9
    c.updateProjectionMatrix()
    this.key.target.position.copy(this.center)
    this.key.shadow.normalBias = R * 0.004
    this.key.shadow.bias = -0.0004
    if (this.bounds) { this.scene.remove(this.bounds.group); this.bounds.dispose() }
    const { min: a, max: b } = bb
    const seg: number[] = []
    for (let k = 0; k < 3; k++) for (let i = 0; i < 4; i++) {
      const p = [0, 0, 0], q = [0, 0, 0], A = a.toArray(), B = b.toArray()
      const o = [(k + 1) % 3, (k + 2) % 3]
      p[k] = A[k]; q[k] = B[k]; p[o[0]] = q[o[0]] = i & 1 ? B[o[0]] : A[o[0]]; p[o[1]] = q[o[1]] = i & 2 ? B[o[1]] : A[o[1]]
      seg.push(...p, ...q)
    }
    this.bounds = this.lines(0, { seg: new Float32Array(seg) }, { color: '#7f8a9c', width: 1, opacity: 0.8 })
    this.scene.add(this.bounds.group)
  }

  private side(l: Loaded, s: Side, old: boolean): SideSet {
    const group = new Group()
    const g1 = new BufferGeometry()
    g1.setAttribute('position', l.body.geometry.getAttribute('position')); g1.setAttribute('normal', l.body.geometry.getAttribute('normal')); g1.setAttribute('face', l.body.geometry.getAttribute('face'))
    g1.setIndex(new BufferAttribute(s.same, 1))
    const same = new Mesh(g1, this.body(false, { old }))
    const g2 = new BufferGeometry()
    g2.setAttribute('position', new BufferAttribute(s.pos, 3)); g2.setAttribute('normal', new BufferAttribute(s.nrm, 3)); g2.setAttribute('face', new BufferAttribute(s.face, 3))
    g2.setAttribute('dev', new BufferAttribute(s.dev, 1)); g2.setAttribute('to', new BufferAttribute(s.to, 3)); g2.setAttribute('paired', new BufferAttribute(s.paired, 1))
    const changed = new Mesh(g2, this.body(true, { old }))
    const ghost = new Mesh(g2, this.body(true, { old, ghost: true }))
    ghost.renderOrder = 2
    // First, so that what it covers is skipped instead of shaded twice.
    changed.renderOrder = -0.5
    // On dense meshes, markers shrink with the room they have, so the surface colour stays readable.
    const room: IUniform = { value: 1e6 }
    let spacing = 0
    if (s.pointKind.length > 300) {
      const len: number[] = [], e = s.edges, step = Math.max(6, Math.floor(e.length / 6 / 2000) * 6)
      for (let i = 0; i + 5 < e.length; i += step) len.push(Math.hypot(e[i] - e[i + 3], e[i + 1] - e[i + 4], e[i + 2] - e[i + 5]))
      spacing = len.sort((a, b) => a - b)[len.length >> 2] ?? 0
    }
    const edges = this.lines(1, { seg: s.edges, ta: s.edgeTo, val: s.edgeVal }, { old, width: 1.5, grow: 2.2, bias: 2, room })
    const g3 = new BufferGeometry()
    g3.setAttribute('position', new BufferAttribute(s.points, 3)); g3.setAttribute('to', new BufferAttribute(s.pointTo, 3))
    g3.setAttribute('val', new BufferAttribute(s.pointVal, 1)); g3.setAttribute('kind', new BufferAttribute(s.pointKind, 1))
    const pt = (back: boolean) => {
      const m = new ShaderMaterial({
        vertexShader: S.POINT_VERT, fragmentShader: S.POINT_FRAG, transparent: true, depthWrite: false, clipping: true,
        uniforms: { ...this.u, uSize: { value: 4 }, uRoom: room, uMorph: { value: old ? 0 : 1 }, uOld: { value: old ? 1 : 0 }, uBias: { value: 4 }, uOpacity: { value: back ? 0.22 : 1 } },
      })
      if (back) m.depthFunc = 5 as any
      this.mats.push(m)
      const p = new Points(g3, m)
      p.frustumCulled = false; p.renderOrder = back ? 3 : 8
      return p
    }
    const points = pt(false), pointsHid = pt(true)
    // Travel lines: only vertices with a counterpart really went from one place to another.
    const n = s.pointKind.reduce((k, v) => k + (v === 1 ? 1 : 0), 0)
    const from = new Float32Array(n * 3), to = new Float32Array(n * 3), val = new Float32Array(n)
    for (let i = 0, k = 0; i < s.pointKind.length; i++) if (s.pointKind[i] === 1) { from.set(s.points.subarray(i * 3, i * 3 + 3), k * 3); to.set(s.pointTo.subarray(i * 3, i * 3 + 3), k * 3); val[k++] = s.pointVal[i] }
    const travel = this.lines(2, { a: from, b: to, val }, { width: 1.4, grow: 2, bias: 3, room })
    for (const m of [same, changed]) { m.castShadow = m.receiveShadow = true }
    for (const m of [same, changed, ghost]) m.frustumCulled = false
    group.add(same, changed, ghost, edges.group, points, pointsHid, travel.group)
    this.root.add(group)
    return { same, changed, ghost, edges, points, pointsHid, travel, group, spacing, room }
  }

  setDiff(old: Model | null, r: DiffResult | null) {
    if (this.sides) {
      for (const s of [this.sides.a, this.sides.b]) {
        this.root.remove(s.group)
        // The unchanged part shares vertex buffers with the body, which stays.
        s.same.geometry.setIndex(null); s.same.geometry.deleteAttribute('position'); s.same.geometry.deleteAttribute('normal'); s.same.geometry.deleteAttribute('face'); s.same.geometry.dispose()
        for (const m of [s.changed, s.points]) m.geometry.dispose()
        for (const m of [s.same, s.changed, s.ghost, s.points, s.pointsHid]) this.drop(m.material as Material)
        s.edges.dispose(); s.travel.dispose()
      }
      this.sides = null
    }
    this.unload(this.a)
    this.a = null
    this.result = r
    if (old && r && this.b) {
      this.a = this.load(old)
      this.sides = { a: this.side(this.a, r.a, true), b: this.side(this.b, r.b, false) }
    }
    if (this.b) this.measure()
    if (this.settings) this.apply(this.settings)
  }

  // ---- Settings ----------------------------------------------------------

  apply(s: ViewSettings) {
    this.settings = s
    const u = this.u
    const p = PALETTES[s.palette]
    u.uAdd.value.set(p.add); u.uDel.value.set(p.del); u.uMod.value.set(p.mod); u.uTopoC.value.set(p.topo)
    u.uShade.value = { studio: 0, original: 0, clay: 1, metal: 2, zebra: 3, normals: 4, flat: 5, xray: 0 }[s.shade]
    u.uFlat.value = s.smooth ? 0 : 1
    u.uWire.value = s.wire ? 1 : 0
    u.uBackMark.value = s.backfaces ? 1 : 0
    u.uSectionOn.value = s.section !== 'off' ? 1 : 0
    u.uTol.value = s.tol; u.uRange.value = Math.max(s.range, s.tol * 1.01, 1e-20)
    u.uTopo.value = s.topo ? 1 : 0; u.uFine.value = s.diffPoints ? 1 : 0
    u.uTint.value = 1
    u.uWireC.value.set(s.shade === 'xray' || (s.shade === 'flat' && !s.dark) ? '#59616e' : '#0b0d10')
    const c = this.controls
    c.fov = s.fov; c.isOrtho = s.ortho; c.inertia = s.inertia; c.turnKeys = s.turnKeys; c.padSpeed = s.padSpeed
    this.grid.visible = s.grid
    ;(this.grid.material as ShaderMaterial).uniforms.uGridOp.value = (s.dark ? 1 : 0.9) * (this.sides ? 0.4 : 1)
    ;(this.grid.material as ShaderMaterial).uniforms.uC.value.set(s.dark ? '#8a93a3' : '#5b6472')
    this.ground.visible = s.shadow && s.shade !== 'xray'
    ;(this.ground.material as ShadowMaterial).opacity = s.dark ? 0.42 : 0.22
    this.key.castShadow = s.shadow && s.shade !== 'xray'
    this.key.intensity = 1.7 * s.light
    if (this.bounds) this.bounds.group.visible = s.bounds
    this.bgColors = s.bg === 'black' ? ['#000', '#000'] : s.bg === 'white' ? ['#fff', '#fff'] : s.bg === 'blueprint' ? ['#1c4b82', '#0f2d54'] : s.dark ? ['#30343b', '#16181b'] : ['#fbfbfc', '#d9dce1']
    this.applyEnv()
    this.scene.environmentIntensity = 0.62 * s.light

    // Section plane, in world space.
    let planes: Plane[] | null = null
    if (s.section !== 'off') {
      const zup = this.b?.model.up === 'z'
      const ax = s.section === 'x' ? new Vector3(1, 0, 0) : s.section === 'y' ? (zup ? new Vector3(0, 0, -1) : new Vector3(0, 1, 0)) : zup ? new Vector3(0, 1, 0) : new Vector3(0, 0, 1)
      const lo = Math.min(ax.dot(this.box.min), ax.dot(this.box.max)), hi = Math.max(ax.dot(this.box.min), ax.dot(this.box.max))
      const at = lo + (hi - lo) * s.sectionAt
      if (s.sectionFlip) this.clip.set(ax, -at); else this.clip.set(ax.negate(), at)
      planes = [this.clip]
    }
    const keep = this.bounds ? [this.bounds.front.material, this.bounds.back.material] : []
    for (const m of this.mats) {
      const want = keep.includes(m as any) ? null : planes
      if (!!m.clippingPlanes !== !!want) m.needsUpdate = true
      m.clippingPlanes = want
    }
    for (const l of [this.a, this.b]) l?.scene?.traverse((o) => { const m = (o as Mesh).material; for (const x of Array.isArray(m) ? m : m ? [m] : []) { if (!!x.clippingPlanes !== !!planes) x.needsUpdate = true; x.clippingPlanes = planes } })

    clearInterval(this.blinkTimer)
    this.blinkOld = false
    if (this.sides && s.mode === 'blink') this.blinkTimer = window.setInterval(() => { this.blinkOld = !this.blinkOld; this.invalidate(true) }, s.blinkMs)
    this.invalidate(true)
  }

  private applyEnv() {
    const s = this.settings
    if (!s) return
    let t = this.envs.get(s.env)
    if (!t) { t = this.pmrem.fromScene(environment(s.env), 0.025).texture; this.envs.set(s.env, t) }
    this.scene.environment = t
    this.scene.environmentRotation.set(0, (s.envRot * Math.PI) / 180, 0)
  }

  private flows() { const k = this.result!.counts; return k.fMoved > 4 * (k.fAdded + k.fRemoved) }

  /**
   * The pictures to blend for one view, with their share. Blending finished pictures needs no
   * random pattern, so there is no grain, moving or still.
   */
  private layers(which: 'one' | 'old' | 'new' | 'mix'): [Layer, number][] {
    const s = this.settings
    if (which !== 'mix' || this.holdOld) return [['all', 1]]
    const cross = s.mode === 'overlay' || (s.mode === 'morph' && !this.flows())
    const l: [Layer, number][] = cross ? [['old', 1 - s.blend], ['new', s.blend]] : s.fade < 1 && s.mode !== 'morph' ? [['bare', 1 - s.fade], ['all', s.fade]] : [['all', 1]]
    return l.filter((x) => x[1] > 0.002)
  }

  /** Decide what is visible for one view. */
  private compose(which: 'one' | 'old' | 'new' | 'mix', layer: Layer = 'all') {
    const s = this.settings, { a, b, sides } = this
    const orig = s.shade === 'original'
    const xray = s.shade === 'xray'
    const showBody = (l: Loaded | null, on: boolean) => {
      if (!l) return
      const useScene = on && orig && !!l.scene
      l.body.visible = on && !useScene
      if (l.scene) l.scene.visible = useScene
      l.edges.group.visible = on && s.edges && l.model.edges.length > 0
      l.edges.front.material && ((l.edges.front.material as ShaderMaterial).uniforms.uWidth.value = s.edgeWidth)
      ;(l.edges.front.material as ShaderMaterial).uniforms.uColor.value.set(xray ? (s.dark ? '#d6dbe4' : '#333a44') : '#0b0d10')
      ;(l.edges.front.material as ShaderMaterial).uniforms.uOpacity.value = xray ? 0.5 : 0.8
      this.bodyStyle(l.body.material as any, { xray, color: l.model.color ?? s.color })
    }
    if (!sides || which === 'one') { showBody(b, true); showBody(a, false); return }
    const heat = s.mode === 'heat' ? (s.heatSigned ? 1 : 2) : 0
    this.u.uHeat.value = heat
    const mix = which === 'mix'
    // Move vertices only if the mesh kept its structure; otherwise fade, because stray pairs would make spikes.
    const flows = this.flows()
    const morph = mix && s.mode === 'morph' && flows ? s.blend : 1
    const warp = mix && (s.mode === 'changes' || s.mode === 'heat') ? s.exaggerate : 1
    this.u.uWarp.value = warp
    const useScene = orig && !mix && !!(which === 'old' ? a!.scene : b!.scene)
    showBody(a, useScene && which === 'old'); showBody(b, useScene && which === 'new')
    // Outline of the whole model; the changed places have their own edges on top.
    const outline = s.edges && warp === 1 && morph === 1
    if (!useScene) { const o = which === 'old' || layer === 'old'; a!.edges.group.visible = outline && o; b!.edges.group.visible = outline && !o }
    this.bodyStyle(b!.body.material as any, { xray, color: b!.model.color ?? s.color })
    const put = (set: SideSet, l: Loaded, old: boolean) => {
      const on = mix || (which === 'old') === old
      const mode = s.mode
      const solid = on && !useScene
      const color = l.model.color ?? s.color
      set.group.visible = on
      set.room.value = set.spacing ? (set.spacing / (2 * this.controls.dist * Math.tan((s.fov * Math.PI) / 360))) * this.h * this.u.uPx.value * 0.8 : 1e6
      set.same.visible = solid && (!mix || !old) && layer !== 'bare'
      // The changed part is cut finer than its neighbours, and rounding leaves pinholes along the joint.
      // The whole model just behind it closes them, as long as nothing is moved away from its place.
      const under = set.same.visible && !xray && warp === 1 && morph === 1 && layer !== 'old'
      if (under) { set.same.visible = false; l.body.visible = true; this.bodyStyle(l.body.material as any, { color, back: true }) }
      this.bodyStyle(set.same.material as any, { xray, color })
      let changed = solid, tint = 0
      if (mix) {
        changed = solid && (layer === 'old' ? old : !old)
        if (mode === 'overlay') tint = 0.72
      }
      set.changed.visible = changed
      const pal = PALETTES[s.palette]
      this.bodyStyle(set.changed.material as any, { xray, color, tint: tint ? (old ? pal.del : pal.add) : undefined, tintAmt: tint })
      const cu = (set.changed.material as any).u as U
      cu.uShared.value = mix && (mode === 'morph' || mode === 'overlay') ? 1 : 0
      cu.uMorph.value = old ? (mode === 'morph' && flows ? s.blend : 0) : morph
      const ghost = solid && mix && old && (mode === 'changes') && s.ghost && warp === 1
      set.ghost.visible = ghost
      this.bodyStyle(set.ghost.material as any, { color, xray: false })
      const lines = mode !== 'blink' && !(mix && mode === 'morph') && !(mode === 'overlay')
      const oldLines = !old || !mix || (mode === 'changes' && s.ghost && warp === 1)
      set.edges.group.visible = on && lines && oldLines && s.diffEdges && set.edges.front.geometry.getAttribute('iA') != null && (set.edges.front.geometry as InstancedBufferGeometry).instanceCount > 0
      set.points.visible = on && lines && oldLines && s.diffPoints && !(old && mix)
      set.pointsHid.visible = set.points.visible && s.xrayChanges
      set.edges.back.visible = s.xrayChanges
      set.travel.group.visible = on && mix && !old && s.travel && (mode === 'changes' || mode === 'heat' || mode === 'morph') && (set.travel.front.geometry as InstancedBufferGeometry).instanceCount > 0
      set.travel.back.visible = s.xrayChanges
      for (const m of [set.edges.front, set.edges.back, set.points, set.pointsHid]) (m.material as ShaderMaterial).uniforms.uMorph.value = old ? 0 : morph
    }
    put(sides.a, a!, true); put(sides.b, b!, false)
  }

  private bodyStyle(m: MeshStandardMaterial & { u: U }, o: { xray?: boolean; back?: boolean; color: string; tint?: string; tintAmt?: number }) {
    m.color.set(o.color)
    const g = m.u.uGhost.value > 0
    const x = !!o.xray && !g
    m.u.uXray.value = x ? 1 : 0
    m.u.uSideAmt.value = o.tintAmt ?? 0
    if (o.tint) m.u.uSideTint.value.set(o.tint)
    const t = x || g
    if (m.transparent !== t) { m.transparent = t; m.needsUpdate = true }
    m.depthWrite = !t
    m.polygonOffset = true; m.polygonOffsetFactor = o.back ? 1.6 : 0.6; m.polygonOffsetUnits = o.back ? 4 : 1
  }

  // ---- Drawing -----------------------------------------------------------

  invalidate(shadow = false) {
    this.dirty = true
    if (shadow) this.r.shadowMap.needsUpdate = true
    if (!this.raf) this.raf = requestAnimationFrame(this.loop)
  }

  private loop = (t: number) => {
    this.raf = 0
    if (this.lost) return
    // Frames sent faster than the graphics chip can draw them queue up, and then the picture trails the mouse.
    // Skip this turn instead; the camera keeps following the mouse and the next frame shows where it is by then.
    if (this.behind()) { this.raf = requestAnimationFrame(this.loop); return }
    const gap = t - this.last
    // Frames that follow each other tell how fast this computer draws; pauses do not.
    if (this.running && gap < 3000) this.pace += (gap - this.pace) * 0.25
    // A single long frame means nothing; several in a row while moving do, sooner the longer they are.
    if (this.moving && this.running && this.cheap > 0.5) {
      this.slow = Math.max(0, this.slow + (gap > 34 ? Math.min(3, gap / 34) : -1))
      if (this.slow >= 6) { this.cheap -= 0.25; this.slow = 0 }
    }
    const dt = Math.min(0.05, gap / 1000 || 0.016)
    this.last = t
    const moving = this.controls.tick(dt)
    this.moving = moving || (this.controls.busy && this.dirty)
    if (moving || this.dirty) this.samples = 0
    this.dirty = false
    if (!this.settings) return
    this.draw()
    this.fence()
    const want = this.wanted()
    this.onSamples(this.samples, want)
    this.running = moving || this.samples < want
    if (this.running) this.raf = requestAnimationFrame(this.loop)
  }

  private fences: WebGLSync[] = []
  private fence() {
    const gl = this.r.getContext() as WebGL2RenderingContext
    const f = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    if (f) this.fences.push(f)
    gl.flush()
  }
  private behind() {
    const gl = this.r.getContext() as WebGL2RenderingContext
    while (this.fences.length && gl.getSyncParameter(this.fences[0], gl.SYNC_STATUS) === gl.SIGNALED) gl.deleteSync(this.fences.shift()!)
    // One more frame may wait while moving, for smoothness; refining never needs it.
    return this.fences.length > (this.controls.busy ? 1 : 0)
  }

  /** Wait for a pause in which work that blocks the page for a moment will not be felt. */
  async quiet() {
    while (this.controls.busy) await new Promise((r) => setTimeout(r, 120))
  }

  private wanted() {
    const s = this.settings
    if (s.mode === 'blink' && this.sides) return Math.min(s.samples, 6)
    // On a slow graphics chip, stop refining after about two seconds.
    if (this.pace > 80) return Math.max(1, Math.min(s.samples, Math.ceil(2000 / this.pace)))
    return Math.max(1, s.samples)
  }

  private target(w: number, h: number) {
    const s = this.settings
    const msaa = Math.min(s.msaa, this.r.capabilities.maxSamples)
    const key = `${w}x${h}@${msaa}`
    if (key === this.rtKey) return
    this.samples = 0
    // The buffers of the last size are kept, because moving and resting may use different sizes.
    const now = this.rt ? { key: this.rtKey, rt: this.rt, ao: this.aoRT, acc: this.acc } : null
    const other = this.spare
    this.spare = now?.key ? now : null
    this.rtKey = key
    if (other?.key === key) { this.rt = other.rt; this.aoRT = other.ao; this.acc = other.acc; return }
    if (other) { other.rt.depthTexture?.dispose(); other.rt.dispose(); other.ao.dispose(); other.acc.forEach((x) => x.dispose()) }
    if (now && !now.key) { now.rt.depthTexture?.dispose(); now.rt.dispose(); now.ao.dispose(); now.acc.forEach((x) => x.dispose()) }
    const depthTexture = new DepthTexture(w, h, UnsignedIntType)
    this.rt = new WebGLRenderTarget(w, h, { type: HalfFloatType, format: RGBAFormat, samples: msaa, depthTexture, depthBuffer: true })
    const plain = { minFilter: NearestFilter, magFilter: NearestFilter, depthBuffer: false } as const
    this.aoRT = new WebGLRenderTarget(w, h, plain)
    this.acc = [0, 1].map(() => new WebGLRenderTarget(w, h, { ...plain, type: FloatType })) as any
  }

  private pass(m: ShaderMaterial, to: WebGLRenderTarget | null) {
    this.quad.material = m
    this.r.setRenderTarget(to)
    this.r.render(this.quadScene, this.quadCam)
  }

  /** Side by side is one above the other where the picture is taller than wide. */
  get stacked() { const el = this.canvas.parentElement!; return el.clientHeight > el.clientWidth }

  private views(): { rect: [number, number, number, number]; full: [number, number, number, number]; which: 'one' | 'old' | 'new' | 'mix' }[] {
    const F: [number, number, number, number] = [0, 0, 1, 1]
    const s = this.settings
    if (!this.sides) return [{ rect: F, full: F, which: 'one' }]
    if (this.holdOld) return [{ rect: F, full: F, which: 'old' }]
    if (s.mode === 'swipe') return [{ rect: [0, 0, this.split, 1], full: F, which: 'old' }, { rect: [this.split, 0, 1 - this.split, 1], full: F, which: 'new' }]
    if (s.mode === 'side' && this.stacked) return [{ rect: [0, 0.5, 1, 0.5], full: [0, 0.5, 1, 0.5], which: 'old' }, { rect: [0, 0, 1, 0.5], full: [0, 0, 1, 0.5], which: 'new' }]
    if (s.mode === 'side') return [{ rect: [0, 0, 0.5, 1], full: [0, 0, 0.5, 1], which: 'old' }, { rect: [0.5, 0, 0.5, 1], full: [0.5, 0, 0.5, 1], which: 'new' }]
    if (s.mode === 'blink') return [{ rect: F, full: F, which: this.blinkOld ? 'old' : 'new' }]
    return [{ rect: F, full: F, which: 'mix' }]
  }

  private spare: { key: string; rt: WebGLRenderTarget; ao: WebGLRenderTarget; acc: [WebGLRenderTarget, WebGLRenderTarget] } | null = null
  private moving = false
  /** Resolution while moving, compared with a still picture. Lowered only on computers that need it. */
  private cheap = 1
  private slow = 0

  draw(opt: { w?: number; h?: number; clear?: boolean } = {}) {
    const s = this.settings, el = this.canvas.parentElement!
    const dpr = Math.min(window.devicePixelRatio || 1, 3)
    const cw = opt.w ? opt.w / dpr : el.clientWidth, ch = opt.h ? opt.h / dpr : el.clientHeight
    if (!cw || !ch) return
    if (cw !== this.w || ch !== this.h || this.r.getPixelRatio() !== dpr) { this.w = cw; this.h = ch; this.r.setPixelRatio(dpr); this.r.setSize(cw, ch, false) }
    // While the camera moves, very dense screens can drop to a cheaper scale; still frames are always full.
    const scale = s.scale * (this.moving && !opt.w ? this.cheap : 1)
    const W = Math.max(2, Math.round(cw * dpr * scale)), H = Math.max(2, Math.round(ch * dpr * scale))
    this.target(W, H)
    const rt = this.rt!, r = this.r
    this.u.uPx.value = dpr * scale
    const n = this.samples
    this.u.uFrame.value = n
    // Later samples move the light a little, which turns hard shadow borders soft.
    const L = this.keyDir.clone().applyAxisAngle(new Vector3(0, 1, 0), (s.envRot * Math.PI) / 180)
    if (n > 0 && this.key.castShadow && n % 2 === 0) {
      const a = n * 2.39996, q = 0.09 * Math.sqrt(((n * 0.618034) % 1))
      L.x += Math.cos(a) * q; L.z += Math.sin(a) * q; L.y += Math.sin(a * 1.7) * q * 0.5
      r.shadowMap.needsUpdate = true
    }
    this.key.position.copy(this.center).addScaledVector(L.normalize(), this.radius * 4.5)
    this.key.updateMatrixWorld()

    // Only the views that blend two pictures are drawn twice.
    const layers = this.sides ? this.layers(this.views()[0].which) : [['all', 1] as [Layer, number]]
    let share = 0
    for (const [layer, part] of layers) {
      share += part
      r.setRenderTarget(rt)
      rt.scissorTest = false
      rt.viewport.set(0, 0, W, H)
      r.setRenderTarget(rt)
      r.clear(true, true, true)
      const jx = n ? halton(n, 2) - 0.5 : 0, jy = n ? halton(n, 3) - 0.5 : 0
      const cams: { cam: Camera; full: number[]; rect: number[] }[] = []
      for (const v of this.views()) {
        this.compose(v.which, layer)
        const vw = Math.round(v.full[2] * W), vh = Math.round(v.full[3] * H), vx = Math.round(v.full[0] * W), vy = Math.round(v.full[1] * H)
        this.controls.update(vw / vh)
        const cam = this.controls.camera.clone() as any
        cam.setViewOffset(vw, vh, jx, jy, vw, vh)
        cam.updateProjectionMatrix(); cam.updateMatrixWorld()
        this.u.uRes.value.set(vw, vh)
        const x0 = Math.round(v.rect[0] * W), x1 = Math.round((v.rect[0] + v.rect[2]) * W), y0 = Math.round(v.rect[1] * H), y1 = Math.round((v.rect[1] + v.rect[3]) * H)
        if (x1 <= x0) continue
        rt.viewport.set(vx, vy, vw, vh)
        rt.scissor.set(x0, y0, x1 - x0, y1 - y0); rt.scissorTest = true
        r.setRenderTarget(rt)
        r.render(this.scene, cam)
        // The second view shows other objects, so it needs its own shadows.
        if (this.sides && this.key.castShadow) r.shadowMap.needsUpdate = this.views().length > 1 || layers.length > 1
        cams.push({ cam, full: [vx / W, vy / H, vw / W, vh / H], rect: [x0, y0, x1 - x0, y1 - y0] })
      }
      rt.scissorTest = false
      rt.viewport.set(0, 0, W, H)

      const ao = s.ao > 0 && !(this.cheap < 1 && this.moving && !opt.w) && s.shade !== 'xray' && s.shade !== 'normals' && s.shade !== 'flat'
      if (ao) {
        const A = this.ao.uniforms
        A.tDepth.value = rt.depthTexture
        A.uTexel.value.set(1 / W, 1 / H); A.uRadius.value = this.radius * s.aoRadius; A.uFrame.value = n; A.uStrength.value = s.ao * 1.5
        A.uN.value = n === 0 ? 12 : 8
        this.aoRT.scissorTest = true
        for (const c of cams) {
          A.uRect.value.fromArray(c.full); A.uProj.value.copy((c.cam as any).projectionMatrix); A.uInv.value.copy((c.cam as any).projectionMatrixInverse)
          this.aoRT.scissor.set(c.rect[0], c.rect[1], c.rect[2], c.rect[3])
          this.pass(this.ao, this.aoRT)
        }
        this.aoRT.scissorTest = false
      }
      const C = this.comp.uniforms
      C.tColor.value = rt.texture; C.tAO.value = this.aoRT.texture; C.tDepth.value = rt.depthTexture; C.uAO.value = ao ? 1 : 0
      C.uTexel.value.set(1 / W, 1 / H); C.tPrev.value = this.acc[0].texture; C.uBlend.value = part / (n + share)
      this.pass(this.comp, this.acc[1])
      this.acc.reverse()
    }
    this.samples = n + 1

    const f = this.final.uniforms
    f.tColor.value = this.acc[0].texture
    f.uBgA.value.set(this.bgColors[0]).convertLinearToSRGB(); f.uBgB.value.set(this.bgColors[1]).convertLinearToSRGB()
    f.uExposure.value = s.exposure; f.uTone.value = { neutral: 0, aces: 1, agx: 2, none: 3 }[s.tone]
    f.uClear.value = opt.clear ? 1 : 0; f.uPx.value = dpr; f.uRes.value.set(W, H)
    this.acc[0].texture.minFilter = this.acc[0].texture.magFilter = scale === 1 ? NearestFilter : 1006 as any
    r.setRenderTarget(null)
    this.pass(this.final, null)
    this.controls.update(cw / ch)
    if (!opt.w) this.onFrame()
  }

  /** Render the current view to a PNG at any size. */
  async capture(w: number, h: number, clear: boolean): Promise<Blob> {
    cancelAnimationFrame(this.raf); this.raf = 0
    const keep = this.settings
    this.settings = { ...keep, scale: 1, samples: 32 }
    this.samples = 0
    let blob: Blob
    try {
      for (let i = 0; i < 32; i++) this.draw({ w, h, clear })
      const c = document.createElement('canvas')
      c.width = this.canvas.width; c.height = this.canvas.height
      c.getContext('2d')!.drawImage(this.canvas, 0, 0)
      blob = await new Promise((res, rej) => c.toBlob((b) => (b ? res(b) : rej(new Error('Could not encode the image'))), 'image/png'))
    } finally {
      this.settings = keep
      this.invalidate()
    }
    return blob!
  }

  // ---- Thumbnails ----------------------------------------------------------

  private thumbRT: WebGLRenderTarget | null = null

  /** Draw a model, with what it changed, into a small picture. Does not disturb the main view. */
  async thumbnail(m: Model, prev: Model | null, d: DiffResult | null, regs: Region[], w = 560, h = 350): Promise<Blob> {
    const l = this.load(m)
    let old: Loaded | null = null, set: { a: SideSet; b: SideSet } | null = null
    if (prev && d && !d.identical) { old = this.load(prev); set = { a: this.side(old, d.a, true), b: this.side(l, d.b, false) } }
    const tmp = new Group()
    const root = new Group()
    root.rotation.x = m.up === 'z' ? -Math.PI / 2 : 0
    for (const x of [l, old]) if (x) root.add(x.group)
    if (set) root.add(set.a.group, set.b.group)
    tmp.add(root)
    // Build the shaders first and let the main view go on meanwhile.
    let leave = this.stageThumb(m, l, old, set, d, regs, tmp, root, w, h)
    this.r.setRenderTarget(this.thumbRT)
    const ready = this.r.compileAsync(tmp, leave.cam, this.scene)
    this.r.setRenderTarget(null)
    leave.undo()
    await ready
    await this.quiet()
    leave = this.stageThumb(m, l, old, set, d, regs, tmp, root, w, h)
    let done: Promise<unknown>, out: WebGLRenderTarget
    const px = new Uint8Array(w * h * 4)
    try {
      out = new WebGLRenderTarget(w, h, { depthBuffer: false })
      this.r.setRenderTarget(this.thumbRT); this.r.clear()
      this.r.render(this.scene, leave.cam)
      const f = this.final.uniforms, before = Object.fromEntries(Object.entries(f).map(([k, v]) => [k, v.value]))
      f.tColor.value = this.thumbRT!.texture; f.uClear.value = 1; f.uExposure.value = 1.05; f.uTone.value = 0
      this.pass(this.final, out)
      for (const k in before) f[k].value = before[k]
      // Started here, awaited after the scene is back to normal, so the main view never shows any of this.
      done = this.r.readRenderTargetPixelsAsync(out, 0, 0, w, h, px)
      this.r.setRenderTarget(null)
    } finally {
      leave.undo()
      if (set) for (const s of [set.a, set.b]) {
        s.same.geometry.setIndex(null); s.same.geometry.dispose(); s.changed.geometry.dispose(); s.points.geometry.dispose()
        for (const x of [s.same, s.changed, s.ghost, s.points, s.pointsHid]) this.drop(x.material as Material)
        s.edges.dispose(); s.travel.dispose()
      }
      for (const x of [l, old]) if (x) { x.body.geometry.dispose(); this.drop(x.body.material as Material); x.edges.dispose(); if (x.scene) x.group.remove(x.scene) }
      this.invalidate(true)
    }
    await done
    out.dispose()
    const cv = new OffscreenCanvas(w, h), g = cv.getContext('2d')!, img = g.createImageData(w, h)
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4, j = ((h - 1 - y) * w + x) * 4, al = px[j + 3]
      // The shader wrote premultiplied colour; canvas data is straight.
      for (let k = 0; k < 3; k++) img.data[i + k] = al ? Math.min(255, (px[j + k] * 255) / al) : 0
      img.data[i + 3] = al
    }
    g.putImageData(img, 0, 0)
    return cv.convertToBlob({ type: 'image/webp', quality: 0.9 })
  }

  /** Put a thumbnail's objects, light and settings in place of the main view's. Call undo before anything else is drawn. */
  private stageThumb(m: Model, l: Loaded, old: Loaded | null, set: { a: SideSet; b: SideSet } | null, d: DiffResult | null, regs: Region[], tmp: Group, root: Group, w: number, h: number) {
    const keep = { ...this.u }
    const saved = Object.fromEntries(Object.entries(this.u).map(([k, v]) => [k, v.value]))
    const hidden = this.root.visible
    this.scene.add(tmp)
    this.root.visible = false
    const vis = [this.grid.visible, this.ground.visible, this.bounds?.group.visible]
    this.grid.visible = this.ground.visible = false
    if (this.bounds) this.bounds.group.visible = false
    const cast = this.key.castShadow
    this.key.castShadow = false
    const intensity = this.key.intensity
    this.key.intensity = 1.7
    const u = this.u
    const tol = d ? noiseFloor(d) : 0
    u.uTol.value = tol; u.uRange.value = Math.max(d?.maxDev ?? 1, tol * 2); u.uHeat.value = 0; u.uWarp.value = 1; u.uShade.value = 0; u.uFlat.value = this.settings.smooth ? 0 : 1
    u.uWire.value = 0; u.uTopo.value = 0; u.uFine.value = 0; u.uSectionOn.value = 0; u.uPx.value = 1; u.uRes.value.set(w, h); u.uFrame.value = 0
    const color = '#b4bac4'
    this.bodyStyle(l.body.material as any, { color })
    if (l.scene) l.scene.visible = false
    if (old) { old.group.visible = false }
    if (set) {
      l.body.visible = false
      for (const s of [set.a, set.b]) { this.bodyStyle(s.same.material as any, { color }); this.bodyStyle(s.changed.material as any, { color }); this.bodyStyle(s.ghost.material as any, { color }); s.pointsHid.visible = s.points.visible = false }
      set.a.same.visible = set.a.changed.visible = false; set.b.ghost.visible = false
      for (const s of [set.a, set.b]) s.travel.group.visible = s.edges.back.visible = false
    }
    ;(l.edges.front.material as ShaderMaterial).uniforms.uOpacity.value = 0.65
    root.updateMatrixWorld(true)
    if (set) for (const x of [set.a, set.b]) x.room.value = x.spacing ? 2 : 1e6
    const c = new Controls(document.createElement('div'))
    const { min, max } = m.stats
    const lo = new Vector3(...min), hi = new Vector3(...max)
    c.radius = Math.max(lo.distanceTo(hi) / 2, 1e-6)
    c.target.copy(lo).add(hi).multiplyScalar(0.5).applyMatrix4(root.matrixWorld); c.home.copy(c.target)
    c.fov = 26; c.az = 0.72; c.el = 0.5
    // Turn to the side where the largest change is.
    if (regs[0]) {
      const p = new Vector3(...regs[0].center).applyMatrix4(root.matrixWorld).sub(c.target)
      if (Math.hypot(p.x, p.z) > c.radius * 0.2) { const a = Math.atan2(p.x, p.z); c.az = Math.round((a - 0.72) / (Math.PI / 2)) * (Math.PI / 2) + 0.72 }
      if (p.y < -c.radius * 0.3 && regs[0].kind === 'added') c.el = -0.35
    }
    c.dist = c.fitDist(c.radius, w / h) * 0.74
    c.update(w / h)
    this.key.position.copy(c.target).addScaledVector(this.keyDir, c.radius * 4); this.key.target.position.copy(c.target)
    this.key.updateMatrixWorld(); this.key.target.updateMatrixWorld()
    u.uSpan.value = c.radius
    if (!this.thumbRT) this.thumbRT = new WebGLRenderTarget(w, h, { type: HalfFloatType, samples: 4 })
    return {
      cam: c.persp,
      undo: () => {
        this.scene.remove(tmp)
        for (const k in saved) keep[k].value = saved[k]
        this.root.visible = hidden
        ;[this.grid.visible, this.ground.visible] = vis as [boolean, boolean]
        if (this.bounds) this.bounds.group.visible = !!vis[2]
        this.key.castShadow = cast; this.key.intensity = intensity; this.key.target.position.copy(this.center); this.key.target.updateMatrixWorld()
      },
    }
  }

  /** How much wider or narrower one of the two halves is than the whole picture. */
  private get halfAspect() { return this.stacked ? 2 : 0.5 }

  // ---- Camera and picking --------------------------------------------------

  frame(instant = false, dir?: { az: number; el: number }) {
    const el = this.canvas.parentElement!
    const aspect = ((el.clientWidth || 1) / (el.clientHeight || 1)) * (this.sides && this.settings?.mode === 'side' ? this.halfAspect : 1)
    this.controls.go({ target: this.center, dist: this.controls.fitDist(this.radius, aspect), ...(dir ?? {}), ...(instant && !dir ? HOME : {}) }, instant)
  }

  /** Fly to a place on the model and look at it from its outer side. */
  focus(reg: Region) {
    const c = new Vector3(...reg.center).applyMatrix4(this.root.matrixWorld)
    const out = new Vector3(...reg.peak).applyMatrix4(this.root.matrixWorld).sub(this.center)
    const el = this.canvas.parentElement!
    const aspect = ((el.clientWidth || 1) / (el.clientHeight || 1)) * (this.settings.mode === 'side' ? this.halfAspect : 1)
    const d = this.controls.fitDist(Math.max(reg.radius * 1.9, this.radius * 0.035), aspect)
    const g: any = { target: c, dist: Math.min(d, this.controls.fitDist(this.radius, aspect)) }
    if (out.length() > this.radius * 0.08) {
      out.normalize()
      // Only turn when the place faces away; keeping the angle keeps the person oriented.
      if (out.dot(this.controls.dir()) < 0.35) { g.az = Math.atan2(out.x, out.z) + 0.35; g.el = Math.max(-0.9, Math.min(1.1, Math.asin(out.y) + 0.25)) }
    }
    this.controls.go(g)
  }

  /** CSS pixel position of a world point, relative to the canvas. */
  project(p: Vector3): { x: number; y: number; front: boolean } {
    const v = p.clone().project(this.controls.camera)
    const el = this.canvas
    return { x: (v.x * 0.5 + 0.5) * el.clientWidth, y: (0.5 - v.y * 0.5) * el.clientHeight, front: v.z < 1 && v.z > -1 }
  }

  /** The part of the screen that shows the picture under a point: all of it, or one half when side by side. */
  private viewAt(x: number, y: number) {
    const r = this.canvas.getBoundingClientRect()
    if (!this.sides || this.holdOld || this.settings.mode !== 'side') return { left: r.left, top: r.top, width: r.width, height: r.height, first: false }
    const width = this.stacked ? r.width : r.width / 2, height = this.stacked ? r.height / 2 : r.height
    const first = this.stacked ? y < r.top + height : x < r.left + width
    return { left: first || this.stacked ? r.left : r.left + width, top: first || !this.stacked ? r.top : r.top + height, width, height, first }
  }

  private ray = new Raycaster()
  hit(cx: number, cy: number): { point: Vector3; local: Vector3; face: number; model: Model; distance: number } | null {
    const r = this.canvas.getBoundingClientRect(), v = this.viewAt(cx, cy)
    const x = (cx - v.left) / v.width, y = (cy - v.top) / v.height
    if (!this.b) return null
    let model = this.b.model
    const s = this.settings
    if (this.sides && this.a) {
      if (s.mode === 'side' ? v.first : s.mode === 'swipe' && x < this.split) model = this.a.model
      if (this.holdOld || (s.mode === 'blink' && this.blinkOld)) model = this.a.model
    }
    const bvh = model.bvh
    if (!bvh) return null
    this.controls.update(v.width / v.height)
    this.ray.setFromCamera(new Vector2(x * 2 - 1, 1 - y * 2), this.controls.camera)
    this.controls.update(r.width / r.height)
    const inv = this.root.matrixWorld.clone().invert()
    const ray = this.ray.ray.clone().applyMatrix4(inv)
    let best: any = null
    if (s.section === 'off') best = bvh.raycastFirst(ray, DoubleSide)
    else {
      const plane = this.clip
      for (const h of (bvh as MeshBVH).raycast(ray, DoubleSide) as any[]) {
        if (plane.distanceToPoint(h.point.clone().applyMatrix4(this.root.matrixWorld)) < 0) continue
        if (!best || h.distance < best.distance) best = h
      }
    }
    if (!best) return null
    const local = best.point.clone()
    return { local, point: best.point.clone().applyMatrix4(this.root.matrixWorld), face: best.faceIndex, model, distance: best.distance }
  }

  /** Is anything solid in front of this world point? */
  occluded(p: Vector3): boolean {
    const bvh = this.b?.model.bvh
    if (!bvh) return false
    const inv = this.root.matrixWorld.clone().invert()
    const cam = this.controls.camera
    const from = this.controls.isOrtho ? p.clone().addScaledVector(this.controls.dir(), this.radius * 6) : cam.position.clone()
    const dir = p.clone().sub(from), len = dir.length()
    this.ray.set(from, dir.normalize())
    const h: any = (bvh as MeshBVH).raycastFirst(this.ray.ray.clone().applyMatrix4(inv), DoubleSide)
    return !!h && h.distance < len - this.radius * 0.012
  }
}

function halton(i: number, b: number) { let f = 1, r = 0; while (i > 0) { f /= b; r += f * (i % b); i = Math.floor(i / b) } return r }

/** Photo-studio style light rooms, built from soft panels instead of image files. */
function environment(kind: ViewSettings['env']): Scene {
  const s = new Scene()
  const P = {
    studio: { top: '#aab4c4', mid: '#5b636f', low: '#2a2d33', k: 0.8 },
    soft: { top: '#ffffff', mid: '#d5dae2', low: '#9aa0a8', k: 0.95 },
    contrast: { top: '#20242b', mid: '#0d0f12', low: '#050506', k: 0.7 },
    daylight: { top: '#5d95e8', mid: '#dfe9f5', low: '#6f685c', k: 1.25 },
  }[kind]
  const sky = new Mesh(new BoxGeometry(40, 40, 40), new ShaderMaterial({
    side: BackSide, depthWrite: false,
    uniforms: { a: { value: lin(P.top) }, b: { value: lin(P.mid) }, c: { value: lin(P.low) }, k: { value: P.k } },
    vertexShader: 'varying vec3 d; void main(){ d=position; gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.); }',
    fragmentShader: 'varying vec3 d; uniform vec3 a,b,c; uniform float k; void main(){ float y=normalize(d).y; gl_FragColor=vec4((y>0.?mix(b,a,pow(y,.6)):mix(b,c,pow(-y,.45)))*k,1.); }',
  }))
  s.add(sky)
  const panel = (x: number, y: number, z: number, w: number, h: number, i: number, c = '#fff') => {
    const m = new Mesh(new PlaneGeometry(w, h), new MeshBasicMaterial({ color: new Color(c).multiplyScalar(i), side: FrontSide }))
    m.position.set(x, y, z); m.lookAt(0, 0, 0); s.add(m)
  }
  if (kind === 'studio') { panel(-8, 9, 6, 9, 6, 9); panel(10, 4, 4, 3, 9, 5, '#dbe7ff'); panel(0, 5, -11, 12, 3, 4, '#fff1dd'); panel(0, 12, 0, 6, 6, 5) }
  if (kind === 'soft') { panel(0, 12, 0, 16, 16, 2.2); panel(-10, 5, 6, 10, 10, 1.6) }
  if (kind === 'contrast') { panel(-9, 6, 5, 1.6, 12, 26); panel(10, 3, -3, 1.4, 12, 20, '#cfe0ff'); panel(0, 11, -4, 12, 1.2, 14) }
  if (kind === 'daylight') panel(-7, 12, 7, 2.4, 2.4, 60, '#fff0d6')
  return s
}
