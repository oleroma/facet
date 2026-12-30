import {
  AmbientLight, Color, DepthTexture, DirectionalLight, DoubleSide, FloatType, Group, HalfFloatType, Matrix4, Mesh, NearestFilter, NoToneMapping, Object3D, OrthographicCamera, PCFShadowMap,
  LinearFilter, Plane, PlaneGeometry, PMREMGenerator, Raycaster, RGBAFormat, Scene, ShaderMaterial, ShadowMaterial, SRGBColorSpace, Texture, UnsignedIntType, Vector2, Vector3, Vector4, WebGLRenderer, WebGLRenderTarget,
  type Camera, type Material,
} from 'three'
import { MeshBVH } from 'three-mesh-bvh'
import { Controls, type TurnKey } from './controls'
import { environment, lin, PALETTES, Parts, type Env, type LineSet, type Loaded, type Rect, type SideSet, type U } from './parts'
import * as S from './shaders'
import type { DiffResult, Region } from '../engine/diff'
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
  env: Env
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

/** Finer than this, more pixels cost time and show nothing. */
const MAX_DPR = 3
/** The view counts as moving until nothing changed for this long, in ms. */
const SETTLE = 120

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
  /** Lines and points. They are drawn after the surfaces, with their own antialiasing at the full resolution of the screen. */
  private over = new Scene()
  /** Turned like `root`. */
  private overRoot = new Group()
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

  private parts: Parts
  private u: U
  private clip = new Plane(new Vector3(0, -1, 0), 0)
  private key = new DirectionalLight(0xffffff, 1.6)
  private keyDir = new Vector3(-0.55, 1.15, 0.75).normalize()
  private ground: Mesh
  private grid: Mesh
  private bounds: LineSet | null = null
  private rt: WebGLRenderTarget | null = null
  private aoRT!: WebGLRenderTarget
  private acc!: [WebGLRenderTarget, WebGLRenderTarget]
  /** The lines of each picture that is blended. */
  private lines: WebGLRenderTarget[] = []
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
  /** Size of the picture in CSS pixels, and in pixels of the screen. */
  private size = { w: 0, h: 0, pw: 0, ph: 0 }
  private rtKey = ''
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
    this.parts = new Parts(this.r)
    this.u = this.parts.u
    this.over.add(this.overRoot)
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

    const quadMat = (fragmentShader: string, uniforms: U) => new ShaderMaterial({ vertexShader: S.QUAD_VERT, fragmentShader, uniforms, depthTest: false, depthWrite: false })
    this.ao = quadMat(S.AO_FRAG, { tDepth: { value: null }, uProj: { value: new Matrix4() }, uInv: { value: new Matrix4() }, uRect: { value: new Vector4(0, 0, 1, 1) }, uTexel: { value: new Vector2() }, uRadius: { value: 1 }, uFrame: { value: 0 }, uStrength: { value: 1 }, uN: { value: 10 } })
    this.comp = quadMat(S.COMP_FRAG, { tColor: { value: null }, tAO: { value: null }, tDepth: { value: null }, tPrev: { value: null }, uAO: { value: 0 }, uBlend: { value: 1 }, uTexel: { value: new Vector2() } })
    this.final = quadMat(S.FINAL_FRAG, { tColor: { value: null }, uBgA: { value: new Color() }, uBgB: { value: new Color() }, uExposure: { value: 1 }, uClear: { value: 0 }, uTone: { value: 0 }, tLines: { value: null }, tLines2: { value: null }, uLines: { value: new Vector2() } })
    this.quad.frustumCulled = false
    this.quadScene.add(this.quad)
    const box = canvas.parentElement!
    // With Windows at 125% or 150%, a size in CSS pixels times the scale is not always a whole number of pixels.
    // Only the browser knows how it rounded; one pixel off, and the whole picture is stretched and blurred.
    new ResizeObserver(([e]) => {
      const { inlineSize: pw, blockSize: ph } = e.devicePixelContentBoxSize[0], over = Math.max(1, devicePixelRatio / MAX_DPR)
      this.size = { w: box.clientWidth, h: box.clientHeight, pw: Math.round(pw / over), ph: Math.round(ph / over) }
      // Right now, before the page is shown at its new size, so that the old picture is never stretched to it.
      if (this.settings && this.b && !this.lost) { this.samples = 0; this.draw() }
      this.invalidate()
    }).observe(box, { box: 'device-pixel-content-box' })
  }

  // ---- Content -----------------------------------------------------------

  private add(m: Model): Loaded {
    const l = this.parts.load(m)
    this.root.add(l.group); this.overRoot.add(l.edges.mesh)
    return l
  }

  private remove(l: Loaded) {
    this.root.remove(l.group); this.overRoot.remove(l.edges.mesh)
    this.parts.unload(l)
  }

  /** Show a model. `keep` leaves the camera where it is, for live reload. */
  setModel(m: Model, keep = false) {
    this.setDiff(null, null)
    if (this.b) this.remove(this.b)
    this.b = this.add(m)
    const up = m.up === 'z' ? -Math.PI / 2 : 0
    for (const g of [this.root, this.overRoot]) { g.rotation.x = up; g.updateMatrixWorld(true) }
    this.measure()
    if (!keep) this.frame(true)
    this.apply(this.settings)
  }

  /** Shows the stage without a model. */
  showEmpty() {
    this.measure()
    this.frame(true)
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
    if (this.bounds) { this.over.remove(this.bounds.mesh); this.bounds.dispose() }
    const { min: a, max: b } = bb
    const seg: number[] = []
    for (let k = 0; k < 3; k++) for (let i = 0; i < 4; i++) {
      const p = [0, 0, 0], q = [0, 0, 0], A = a.toArray(), B = b.toArray()
      const o = [(k + 1) % 3, (k + 2) % 3]
      p[k] = A[k]; q[k] = B[k]; p[o[0]] = q[o[0]] = i & 1 ? B[o[0]] : A[o[0]]; p[o[1]] = q[o[1]] = i & 2 ? B[o[1]] : A[o[1]]
      seg.push(...p, ...q)
    }
    this.bounds = this.parts.bounds(new Float32Array(seg))
    this.over.add(this.bounds.mesh)
  }

  setDiff(old: Model | null, r: DiffResult | null) {
    if (this.sides) {
      for (const s of [this.sides.a, this.sides.b]) { this.root.remove(s.group); this.overRoot.remove(s.over); this.parts.dropSide(s, true) }
      this.sides = null
    }
    if (this.a) this.remove(this.a)
    this.a = null
    this.result = r
    if (old && r && this.b) {
      this.a = this.add(old)
      this.sides = { a: this.parts.side(this.a, r.a, true), b: this.parts.side(this.b, r.b, false) }
      for (const s of [this.sides.a, this.sides.b]) { this.root.add(s.group); this.overRoot.add(s.over) }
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
    if (this.bounds) this.bounds.mesh.visible = s.bounds && !!this.b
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
    for (const m of this.parts.mats) {
      const want = m === this.bounds?.mesh.material ? null : planes
      if (!!m.clippingPlanes !== !!want) m.needsUpdate = true
      m.clippingPlanes = want
    }
    for (const l of [this.a, this.b]) l?.model.scene?.traverse((o) => { const m = (o as Mesh).material; for (const x of Array.isArray(m) ? m : m ? [m] : []) { if (!!x.clippingPlanes !== !!planes) x.needsUpdate = true; x.clippingPlanes = planes } })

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
      const useScene = on && orig && !!l.model.scene
      l.body.visible = on && !useScene
      if (l.model.scene) l.model.scene.visible = useScene
      l.edges.mesh.visible = on && s.edges && l.edges.n > 0
      l.edges.uniforms.uWidth.value = s.edgeWidth
      l.edges.uniforms.uColor.value.set(xray ? (s.dark ? '#d6dbe4' : '#333a44') : '#0b0d10')
      l.edges.uniforms.uOpacity.value = xray ? 0.5 : 0.8
      this.parts.bodyStyle(l.body.material as any, { xray, color: l.model.color ?? s.color })
    }
    if (!sides || which === 'one') { showBody(b, true); showBody(a, false); return }
    const heat = s.mode === 'heat' ? (s.heatSigned ? 1 : 2) : 0
    this.u.uHeat.value = heat
    this.u.uBare.value = layer === 'bare' && !s.topo ? 1 : 0
    const mix = which === 'mix'
    // Move vertices only if the mesh kept its structure; otherwise fade, because stray pairs would make spikes.
    const flows = this.flows()
    const morph = mix && s.mode === 'morph' && flows ? s.blend : 1
    const warp = mix && (s.mode === 'changes' || s.mode === 'heat') ? s.exaggerate : 1
    this.u.uWarp.value = warp
    const useScene = orig && !mix && !!(which === 'old' ? a!.model.scene : b!.model.scene)
    showBody(a, useScene && which === 'old'); showBody(b, useScene && which === 'new')
    // Outline of the whole model; the changed places have their own edges on top.
    const outline = s.edges && warp === 1 && morph === 1
    if (!useScene) { const o = which === 'old' || layer === 'old'; a!.edges.mesh.visible = outline && o && a!.edges.n > 0; b!.edges.mesh.visible = outline && !o && b!.edges.n > 0 }
    this.parts.bodyStyle(b!.body.material as any, { xray, color: b!.model.color ?? s.color })
    const put = (set: SideSet, l: Loaded, old: boolean) => {
      const on = mix || (which === 'old') === old
      const mode = s.mode
      const solid = on && !useScene
      const color = l.model.color ?? s.color
      set.group.visible = set.over.visible = on
      set.room.value = set.spacing ? (set.spacing / (2 * this.controls.dist * Math.tan((s.fov * Math.PI) / 360))) * this.canvas.height * 0.8 : 1e6
      set.same.visible = solid && (!mix || !old) && layer !== 'bare'
      // The changed part is cut finer than its neighbours, and rounding leaves pinholes along the joint.
      // The whole model just behind it closes them, as long as nothing is moved away from its place.
      const under = set.same.visible && !xray && warp === 1 && morph === 1 && layer !== 'old'
      if (under) { set.same.visible = false; l.body.visible = true; this.parts.bodyStyle(l.body.material as any, { color, back: true }) }
      this.parts.bodyStyle(set.same.material as any, { xray, color })
      let changed = solid, tint = 0
      if (mix) {
        changed = solid && (layer === 'old' ? old : !old)
        if (mode === 'overlay') tint = 0.72
      }
      set.changed.visible = changed
      const pal = PALETTES[s.palette]
      this.parts.bodyStyle(set.changed.material as any, { xray, color, tint: tint ? (old ? pal.del : pal.add) : undefined, tintAmt: tint })
      const cu = (set.changed.material as any).u as U
      cu.uShared.value = mix && (mode === 'morph' || mode === 'overlay') ? 1 : 0
      cu.uMorph.value = old ? (mode === 'morph' && flows ? s.blend : 0) : morph
      const ghost = solid && mix && old && (mode === 'changes') && s.ghost && warp === 1
      set.ghost.visible = ghost
      this.parts.bodyStyle(set.ghost.material as any, { color, xray: false })
      const lines = mode !== 'blink' && !(mix && mode === 'morph') && !(mode === 'overlay')
      const oldLines = !old || !mix || (mode === 'changes' && s.ghost && warp === 1)
      this.parts.showLines(set, {
        edges: lines && oldLines && s.diffEdges, points: lines && oldLines && s.diffPoints && !(old && mix), behind: s.xrayChanges, fine: s.diffPoints || s.topo,
        travel: mix && !old && s.travel && (mode === 'changes' || mode === 'heat' || mode === 'morph'),
      })
      set.edges.uniforms.uMorph.value = (set.points.material as ShaderMaterial).uniforms.uMorph.value = old ? 0 : morph
    }
    put(sides.a, a!, true); put(sides.b, b!, false)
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
    const turning = this.controls.tick(dt), changed = this.dirty || turning
    if (turning || (this.dirty && this.controls.busy)) this.movedAt = t
    this.moving = t - this.movedAt < SETTLE
    this.dirty = false
    if (!this.settings) return
    // Nothing new to draw yet, but the full picture is due once the view has come to rest.
    if (this.moving && !changed) { this.running = false; this.raf = requestAnimationFrame(this.loop); return }
    if (changed) this.samples = 0
    this.draw()
    this.fence()
    const want = this.wanted()
    if (!this.moving) this.onSamples(this.samples, want)
    this.running = this.moving || this.samples < want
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

  private target(w: number, h: number, exact: boolean) {
    const s = this.settings
    const msaa = Math.min(s.msaa, this.r.capabilities.maxSamples)
    // Half floats are enough to average a few pictures, and twice as fast.
    const type = exact && s.samples > 8 ? FloatType : HalfFloatType, filter = exact ? NearestFilter : LinearFilter
    const key = `${w}x${h}@${msaa},${type},${filter}`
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
    this.acc = [0, 1].map(() => new WebGLRenderTarget(w, h, { ...plain, type, minFilter: filter, magFilter: filter })) as any
  }

  private pass(m: ShaderMaterial, to: WebGLRenderTarget | null) {
    this.quad.material = m
    this.r.setRenderTarget(to)
    this.r.render(this.quadScene, this.quadCam)
  }

  /** Side by side is one above the other where the picture is taller than wide. */
  get stacked() { return this.size.h > this.size.w }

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
  private movedAt = -Infinity
  /** The last frame went to the screen without being kept to refine it. */
  private direct = false
  /** Resolution while moving, compared with a still picture. Lowered only on computers that need it. */
  private cheap = 1
  private slow = 0

  /** The picture of the lines, always at the resolution of the screen. */
  private lineTarget(i: number, w: number, h: number) {
    const t = (this.lines[i] ??= new WebGLRenderTarget(w, h, { minFilter: NearestFilter, magFilter: NearestFilter, depthBuffer: false }))
    if (t.width !== w || t.height !== h) t.setSize(w, h)
    return t
  }

  draw(opt: { w?: number; h?: number; clear?: boolean } = {}) {
    const s = this.settings, r = this.r, saving = !!opt.w
    const { w: cw, h: ch, pw, ph } = this.size
    const LW = opt.w ?? pw, LH = opt.h ?? ph
    if (!LW || !LH) return
    if (this.canvas.width !== LW || this.canvas.height !== LH) r.setSize(LW, LH, false)
    // While the camera moves, very dense screens can drop to a cheaper scale; still frames are always full.
    const scale = s.scale * (this.moving && !saving ? this.cheap : 1)
    const W = Math.max(2, Math.round(LW * scale)), H = Math.max(2, Math.round(LH * scale))
    this.target(W, H, W === LW && H === LH)
    const rt = this.rt!
    // A saved picture that is twice as large has lines twice as wide.
    const px = Math.min(devicePixelRatio || 1, MAX_DPR) * (LW / (pw || LW))
    // Only the views that blend two pictures are drawn twice.
    const views = this.views()
    const layers = this.sides ? this.layers(views[0].which) : [['all', 1] as [Layer, number]]
    const ao = s.ao > 0 && !(this.cheap < 1 && this.moving && !saving) && s.shade !== 'xray' && s.shade !== 'normals' && s.shade !== 'flat'
    // A moving picture is replaced at once, so skip the steps that only serve to refine a still one.
    const direct = this.moving && !saving && !ao && layers.length === 1
    if (direct || this.direct) this.samples = 0
    this.direct = direct
    const n = this.samples
    // Later samples move the light a little, which turns hard shadow borders soft.
    const L = this.keyDir.clone().applyAxisAngle(new Vector3(0, 1, 0), (s.envRot * Math.PI) / 180)
    if (n > 0 && this.key.castShadow && n % 2 === 0) {
      const a = n * 2.39996, q = 0.09 * Math.sqrt(((n * 0.618034) % 1))
      L.x += Math.cos(a) * q; L.z += Math.sin(a) * q; L.y += Math.sin(a * 1.7) * q * 0.5
      r.shadowMap.needsUpdate = true
    }
    this.key.position.copy(this.center).addScaledVector(L.normalize(), this.radius * 4.5)
    this.key.updateMatrixWorld()

    const shares = this.final.uniforms.uLines.value as Vector2
    if (!n) shares.set(0, 0)
    let share = 0
    for (const [at, [layer, part]] of layers.entries()) {
      share += part
      rt.scissorTest = false
      rt.viewport.set(0, 0, W, H)
      r.setRenderTarget(rt)
      r.clear(true, true, true)
      const jx = n ? halton(n, 2) - 0.5 : 0, jy = n ? halton(n, 3) - 0.5 : 0
      const cams: { cam: Camera; full: number[]; rect: Rect }[] = []
      let clean = false
      for (const v of views) {
        this.compose(v.which, layer)
        const place = (r: Rect, w: number, h: number): Rect => { const x = Math.round(r[0] * w), y = Math.round(r[1] * h); return [x, y, Math.round((r[0] + r[2]) * w) - x, Math.round((r[1] + r[3]) * h) - y] }
        const full = place(v.full, W, H), rect = place(v.rect, W, H)
        this.controls.update(full[2] / full[3])
        if (!rect[2] || !rect[3]) continue
        const cam = this.controls.camera.clone() as any
        cam.setViewOffset(full[2], full[3], jx, jy, full[2], full[3])
        cam.updateProjectionMatrix(); cam.updateMatrixWorld()
        this.u.uPx.value = px * scale
        rt.viewport.set(...full)
        rt.scissor.set(...rect); rt.scissorTest = true
        r.setRenderTarget(rt)
        r.render(this.scene, cam)
        // Lines need no refining, so the first picture's lines stay.
        if (!n && this.anyLines()) {
          const to = this.lineTarget(at, LW, LH), whole = place(v.full, LW, LH)
          if (!clean) { to.scissorTest = false; r.setRenderTarget(to); r.clear(true, false, false); clean = true }
          this.u.uPx.value = px
          this.parts.look(cam, rt.depthTexture, full, whole)
          to.viewport.set(...whole)
          to.scissor.set(...place(v.rect, LW, LH)); to.scissorTest = true
          r.setRenderTarget(to)
          r.render(this.over, cam)
          this.final.uniforms[at ? 'tLines2' : 'tLines'].value = to.texture
          shares.setComponent(at, part)
        }
        // The second view shows other objects, so it needs its own shadows.
        if (this.sides && this.key.castShadow) r.shadowMap.needsUpdate = views.length > 1 || layers.length > 1
        cams.push({ cam, full: [full[0] / W, full[1] / H, full[2] / W, full[3] / H], rect })
      }
      rt.scissorTest = false
      rt.viewport.set(0, 0, W, H)
      if (direct) break

      if (ao) {
        const A = this.ao.uniforms
        A.tDepth.value = rt.depthTexture
        A.uTexel.value.set(1 / W, 1 / H); A.uRadius.value = this.radius * s.aoRadius; A.uFrame.value = n; A.uStrength.value = s.ao * 1.5
        A.uN.value = n === 0 ? 12 : 8
        this.aoRT.scissorTest = true
        for (const c of cams) {
          A.uRect.value.fromArray(c.full); A.uProj.value.copy((c.cam as any).projectionMatrix); A.uInv.value.copy((c.cam as any).projectionMatrixInverse)
          this.aoRT.scissor.set(...c.rect)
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
    f.tColor.value = direct ? rt.texture : this.acc[0].texture
    f.uBgA.value.set(this.bgColors[0]).convertLinearToSRGB(); f.uBgB.value.set(this.bgColors[1]).convertLinearToSRGB()
    f.uExposure.value = s.exposure; f.uTone.value = { neutral: 0, aces: 1, agx: 2, none: 3 }[s.tone]
    f.uClear.value = opt.clear ? 1 : 0
    this.pass(this.final, null)
    this.controls.update(cw / ch)
    if (!saving) this.onFrame()
  }

  private anyLines() {
    const on = (o: Object3D): boolean => o.visible && (o.children.length ? o.children.some(on) : o !== this.overRoot)
    return on(this.over)
  }

  /** Render the current view to a PNG at any size. */
  async capture(w: number, h: number, clear: boolean): Promise<Blob> {
    cancelAnimationFrame(this.raf); this.raf = 0
    const keep = this.settings
    this.settings = { ...keep, scale: 1, samples: 32 }
    this.samples = 0
    this.moving = false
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
    return { x: (v.x * 0.5 + 0.5) * this.size.w, y: (0.5 - v.y * 0.5) * this.size.h, front: v.z < 1 && v.z > -1 }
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

