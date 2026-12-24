// What pictures are made of: materials, surfaces, lines and points. The main view and the thumbnails share it.
import {
  BackSide, BoxGeometry, BufferAttribute, BufferGeometry, Color, CustomBlending, DoubleSide, FrontSide, Group, InstancedBufferAttribute, InstancedBufferGeometry, InstancedInterleavedBuffer,
  InterleavedBufferAttribute, MaxEquation, Mesh, MeshBasicMaterial, MeshStandardMaterial, OneFactor, OneMinusSrcAlphaFactor, PlaneGeometry, Points, Scene, ShaderMaterial, Vector2, Vector3, Vector4,
  type Camera, type IUniform, type Material, type Texture, type WebGLRenderer,
} from 'three'
import * as S from './shaders'
import type { Side } from '../engine/diff'
import type { Model } from '../engine/model'

export const PALETTES = {
  git: { add: '#22c55e', del: '#f0384b', mod: '#ffb020', topo: '#8b7cf6' },
  safe: { add: '#1f8fff', del: '#ff7a00', mod: '#ffe14d', topo: '#b48cff' },
  neon: { add: '#00f0b5', del: '#ff2d95', mod: '#ffe600', topo: '#7aa2ff' },
}

export type Env = 'studio' | 'soft' | 'contrast' | 'daylight'
export type U = Record<string, IUniform>
export const lin = (c: string) => new Color(c)

/** Left, bottom, width and height. */
export type Rect = [number, number, number, number]

export interface SideSet {
  same: Mesh; changed: Mesh; ghost: Mesh; group: Group
  edges: LineSet; points: Points; travel: LineSet
  /** Lines and points, which are drawn after the surfaces. */
  over: Group
  /** How many of the changed edges are real ones; the rest lie flat inside a surface and are stored after them. */
  real: number
  /** Typical distance between changed vertices, or 0 if there are few. */
  spacing: number
  room: IUniform
}
export interface LineSet { mesh: Mesh; n: number; uniforms: U; dispose(): void }

/** What a model needs to be drawn. */
export interface Drawable extends Pick<Model, 'soup' | 'normals' | 'facets' | 'edges'> { scene?: Model['scene'] }
export interface Loaded<M extends Drawable = Model> { model: M; group: Group; body: Mesh; edges: LineSet }

/** How strongly lines, and points, show through what is in front of them, when that is on. */
const LINES_BEHIND = 0.2, POINTS_BEHIND = 0.22

/** Makes the things to draw, for one renderer, and keeps the values that their shaders share. */
export class Parts {
  u: U = {
    uTol: { value: 0 }, uRange: { value: 1 }, uWarp: { value: 1 }, uTopo: { value: 0 }, uFine: { value: 0 }, uK: { value: 0.45 },
    uAdd: { value: lin('#0f0') }, uDel: { value: lin('#f00') }, uMod: { value: lin('#fa0') }, uTopoC: { value: lin('#88f') }, uHeat: { value: 0 },
    uShade: { value: 0 }, uFlat: { value: 0 }, uWire: { value: 0 }, uPx: { value: 1 }, uBackMark: { value: 0 }, uBare: { value: 0 }, uSectionOn: { value: 0 },
    uWireC: { value: lin('#0b0d10') }, uCap: { value: lin('#8d96a5') }, uTint: { value: 1 },
    tDepth: { value: null }, uView: { value: new Vector4() }, uRatio: { value: new Vector2(1, 1) }, uEye: { value: new Vector3() }, uOrigin: { value: new Vector2() }, uRes: { value: new Vector2(1, 1) },
  }
  mats: Material[] = []
  constructor(private r: WebGLRenderer) {}

  body(diff: boolean, o: { old?: boolean; ghost?: boolean } = {}): MeshStandardMaterial & { u: U } {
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

  /** Lines of an even width in pixels: 0 plain edges, 1 changed edges, 2 lines from old to new points. */
  private lines(kind: 0 | 1 | 2, d: { seg?: Float32Array; a?: Float32Array; b?: Float32Array; ta?: Float32Array; val?: Float32Array }, o: { old?: boolean; color?: string; width?: number; grow?: number; opacity?: number; room?: IUniform }): LineSet {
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
    const uniforms: U = {
      ...this.u, uColor: { value: lin(o.color ?? '#0b0d10') }, uOpacity: { value: o.opacity ?? 1 }, uWidth: { value: o.width ?? 1.2 }, uGrow: { value: o.grow ?? 0 },
      uMorph: { value: o.old ? 0 : 1 }, uOld: { value: o.old ? 1 : 0 }, uRoom: o.room ?? { value: 1e6 }, uKind: { value: kind }, uBehind: { value: 0 },
    }
    // Where two lines cross or join, the stronger one counts, so joints get no dark dots.
    const m = new ShaderMaterial({
      vertexShader: S.LINE_VERT, fragmentShader: S.LINE_FRAG, uniforms, clipping: true, side: DoubleSide, transparent: true, depthWrite: false, depthTest: false,
      blending: CustomBlending, blendEquation: MaxEquation, blendSrc: OneFactor, blendDst: OneFactor,
    })
    this.mats.push(m)
    const mesh = new Mesh(g, m)
    mesh.frustumCulled = false
    mesh.renderOrder = kind
    mesh.visible = n > 0
    return { mesh, n, uniforms, dispose: () => { g.dispose(); this.drop(m) } }
  }

  /** Outline of the space a model takes. */
  bounds(seg: Float32Array) { return this.lines(0, { seg }, { color: '#7f8a9c', width: 1, opacity: 0.8 }) }

  private programs = new Set<unknown>()
  /**
   * Let go of a material. The graphics driver throws a shader away with its last material and then takes up
   * to a second to build it again, with the view frozen, so the first material of each shader stays.
   */
  drop(m: Material) {
    const own = [...(((this.r.properties as any).get(m) as { programs?: Map<string, unknown> }).programs?.values() ?? [])]
    if (own.some((p) => !this.programs.has(p))) own.forEach((p) => this.programs.add(p))
    else m.dispose()
    const i = this.mats.indexOf(m); if (i >= 0) this.mats.splice(i, 1)
  }

  load<M extends Drawable>(model: M): Loaded<M> {
    const g = new BufferGeometry()
    g.setAttribute('position', new BufferAttribute(model.soup, 3))
    g.setAttribute('normal', new BufferAttribute(model.normals, 4, true)); g.setAttribute('face', new BufferAttribute(model.facets, 4, true))
    const body = new Mesh(g, this.body(false))
    body.castShadow = body.receiveShadow = true
    body.frustumCulled = false
    const group = new Group()
    group.add(body)
    if (model.scene) { model.scene.visible = false; group.add(model.scene) }
    return { model, group, body, edges: this.lines(0, { seg: model.edges }, { width: 1.1 }) }
  }

  unload(l: Loaded<Drawable>) {
    l.body.geometry.dispose(); this.drop(l.body.material as Material); l.edges.dispose()
    if (l.model.scene) l.group.remove(l.model.scene)
  }

  side(l: Loaded<Drawable>, s: Side, old: boolean): SideSet {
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
    // Real edges first, so that the others cost nothing while they are not shown.
    const all = s.edgeVal.length, seg = new Float32Array(all * 6), ta = new Float32Array(all * 6), ev = new Float32Array(all)
    let real = 0
    for (let i = 0; i < all; i++) if (s.edgeVal[i] >= 0) real++
    for (let i = 0, a = 0, b = real; i < all; i++) {
      const k = s.edgeVal[i] >= 0 ? a++ : b++
      for (let c = 0; c < 6; c++) { seg[k * 6 + c] = s.edges[i * 6 + c]; ta[k * 6 + c] = s.edgeTo[i * 6 + c] }
      ev[k] = s.edgeVal[i]
    }
    const edges = this.lines(1, { seg, ta, val: ev }, { old, width: 1.5, grow: 2.2, room })
    const g3 = new BufferGeometry()
    g3.setAttribute('position', new BufferAttribute(s.points, 3)); g3.setAttribute('to', new BufferAttribute(s.pointTo, 3))
    g3.setAttribute('val', new BufferAttribute(s.pointVal, 1)); g3.setAttribute('kind', new BufferAttribute(s.pointKind, 1))
    const pm = new ShaderMaterial({
      vertexShader: S.POINT_VERT, fragmentShader: S.POINT_FRAG, clipping: true, transparent: true, depthWrite: false, depthTest: false,
      blending: CustomBlending, blendSrc: OneFactor, blendDst: OneMinusSrcAlphaFactor,
      uniforms: { ...this.u, uSize: { value: 4 }, uRoom: room, uMorph: { value: old ? 0 : 1 }, uOld: { value: old ? 1 : 0 }, uBehind: { value: 0 } },
    })
    this.mats.push(pm)
    const points = new Points(g3, pm)
    points.frustumCulled = false; points.renderOrder = 8
    // Travel lines: only vertices with a counterpart really went from one place to another.
    const n = s.pointKind.reduce((k, v) => k + (v === 1 ? 1 : 0), 0)
    const from = new Float32Array(n * 3), to = new Float32Array(n * 3), val = new Float32Array(n)
    for (let i = 0, k = 0; i < s.pointKind.length; i++) if (s.pointKind[i] === 1) { from.set(s.points.subarray(i * 3, i * 3 + 3), k * 3); to.set(s.pointTo.subarray(i * 3, i * 3 + 3), k * 3); val[k++] = s.pointVal[i] }
    const travel = this.lines(2, { a: from, b: to, val }, { width: 1.4, grow: 2, room })
    for (const m of [same, changed]) { m.castShadow = m.receiveShadow = true }
    for (const m of [same, changed, ghost]) m.frustumCulled = false
    group.add(same, changed, ghost)
    const over = new Group()
    over.add(edges.mesh, points, travel.mesh)
    return { same, changed, ghost, group, edges, points, travel, over, real, spacing, room }
  }

  /** `shared` says that the model itself stays, with the vertices the unchanged part borrows from it. */
  dropSide(s: SideSet, shared: boolean) {
    const g = s.same.geometry
    g.setIndex(null)
    if (shared) for (const n of ['position', 'normal', 'face']) g.deleteAttribute(n)
    g.dispose()
    for (const m of [s.changed, s.points]) m.geometry.dispose()
    for (const m of [s.same, s.changed, s.ghost, s.points]) this.drop(m.material as Material)
    s.edges.dispose(); s.travel.dispose()
  }

  /** Which of a side's lines to show, and whether they show through the model. */
  showLines(s: SideSet, o: { edges: boolean; points: boolean; travel: boolean; behind: boolean; fine: boolean }) {
    const g = s.edges.mesh.geometry as InstancedBufferGeometry
    g.instanceCount = o.fine ? s.edges.n : s.real
    s.edges.mesh.visible = o.edges && g.instanceCount > 0
    s.points.visible = o.points
    s.travel.mesh.visible = o.travel && s.travel.n > 0
    s.edges.uniforms.uBehind.value = s.travel.uniforms.uBehind.value = o.behind ? LINES_BEHIND : 0
    ;(s.points.material as ShaderMaterial).uniforms.uBehind.value = o.behind ? POINTS_BEHIND : 0
  }

  /**
   * Tell the lines about the picture of the surfaces that they lie on: its depth, and the part of it that
   * this view covers, in its own pixels (`from`) and in those of the lines (`to`).
   */
  look(cam: Camera, depth: Texture | null, from: Rect, to: Rect) {
    const u = this.u, p = cam.projectionMatrix.elements
    u.tDepth.value = depth
    u.uView.value.set(from[0], from[1], from[0] + from[2] - 1, from[1] + from[3] - 1)
    u.uRatio.value.set(from[2] / to[2], from[3] / to[3])
    u.uEye.value.set(p[10], 1 / (p[5] * from[3]), p[11] === -1 ? 1 : 0)
    u.uOrigin.value.set(to[0], to[1]); u.uRes.value.set(to[2], to[3])
  }

  bodyStyle(m: MeshStandardMaterial & { u: U }, o: { xray?: boolean; back?: boolean; color: string; tint?: string; tintAmt?: number }) {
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
}

/** Photo-studio style light rooms, built from soft panels instead of image files. */
export function environment(kind: Env): Scene {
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
