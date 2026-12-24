// Draws the small pictures of versions. Has its own canvas, so it works in a worker, away from the main view.
import {
  AmbientLight, Color, DepthTexture, DirectionalLight, Group, HalfFloatType, Mesh, NearestFilter, NoToneMapping, OrthographicCamera, PerspectiveCamera, PlaneGeometry, PMREMGenerator, Scene, ShaderMaterial,
  SRGBColorSpace, UnsignedIntType, Vector2, Vector3, WebGLRenderer, WebGLRenderTarget,
} from 'three'
import { environment, PALETTES, Parts, type Drawable, type Loaded, type Rect, type SideSet } from './parts'
import * as S from './shaders'
import type { Region, Side } from '../engine/diff'
import type { Shape } from '../engine/prepare'

const WIDTH = 560, HEIGHT = 350
const WHOLE: Rect = [0, 0, WIDTH, HEIGHT]
const SAMPLES = 4, QUALITY = 0.9
const FOV = 26, TURN = 0.72, RISE = 0.5, FROM_BELOW = -0.35
/** The share of the picture that the model may fill. */
const FILL = 0.92
/** Corners to look at when placing the camera. */
const FRAME_POINTS = 20_000
/** Size of the light room's picture. The surface is too rough to show more of it. */
const ROOM_SIZE = 64
const BODY = '#b4bac4', OUTLINE = 0.65, EXPOSURE = 1.05
/** Room for markers on dense meshes, in pixels. */
const DENSE_ROOM = 2

export interface Subject extends Shape { up: 'y' | 'z' }
export interface Change { old: Subject; sides: { a: Side; b: Side }; /** Where the largest change is. */ place?: Region; tol: number; maxDev: number }

export class Painter {
  private canvas = new OffscreenCanvas(WIDTH, HEIGHT)
  private r = new WebGLRenderer({ canvas: this.canvas as any, antialias: false, alpha: true, premultipliedAlpha: true, preserveDrawingBuffer: true })
  private parts = new Parts(this.r)
  private scene = new Scene()
  private over = new Scene()
  private key = new DirectionalLight(0xffffff, 1.7)
  private picture = new WebGLRenderTarget(WIDTH, HEIGHT, { type: HalfFloatType, samples: SAMPLES, depthTexture: new DepthTexture(WIDTH, HEIGHT, UnsignedIntType) })
  private lines = new WebGLRenderTarget(WIDTH, HEIGHT, { minFilter: NearestFilter, magFilter: NearestFilter, depthBuffer: false })
  private flat = new Scene()
  private flatCam = new OrthographicCamera(-1, 1, 1, -1, 0, 1)

  constructor() {
    const r = this.r
    r.toneMapping = NoToneMapping; r.outputColorSpace = SRGBColorSpace; r.autoClear = false
    r.setClearColor(0, 0)
    this.scene.add(this.key, this.key.target, new AmbientLight(0xffffff, 0.12))
    this.scene.environment = new PMREMGenerator(r).fromScene(environment('studio'), 0.025, 0.1, 100, { size: ROOM_SIZE }).texture
    this.scene.environmentIntensity = 0.62
    const last = new ShaderMaterial({
      vertexShader: S.QUAD_VERT, fragmentShader: S.FINAL_FRAG, depthTest: false, depthWrite: false,
      uniforms: {
        tColor: { value: this.picture.texture }, tLines: { value: this.lines.texture }, tLines2: { value: null }, uLines: { value: new Vector2(1, 0) },
        uBgA: { value: new Color() }, uBgB: { value: new Color() }, uExposure: { value: EXPOSURE }, uClear: { value: 1 }, uTone: { value: 0 },
      },
    })
    const quad = new Mesh(new PlaneGeometry(2, 2), last)
    quad.frustumCulled = false
    this.flat.add(quad)
    const u = this.parts.u, p = PALETTES.git
    u.uAdd.value.set(p.add); u.uDel.value.set(p.del); u.uMod.value.set(p.mod); u.uTopoC.value.set(p.topo)
  }

  async paint(m: Subject, change: Change | null, smooth: boolean): Promise<{ encoded: Promise<Blob> }> {
    const { parts, r } = this, u = parts.u
    const now = parts.load(m), was = change && parts.load(change.old)
    const sides = change && was && { old: parts.side(was, change.sides.a, true), now: parts.side(now, change.sides.b, false) }
    const root = new Group(), overRoot = new Group()
    root.add(now.group); overRoot.add(now.edges.mesh)
    if (sides) for (const s of [sides.old, sides.now]) { root.add(s.group); overRoot.add(s.over) }
    try {
      for (const g of [root, overRoot]) { g.rotation.x = m.up === 'z' ? -Math.PI / 2 : 0; g.updateMatrixWorld(true) }
      this.scene.add(root); this.over.add(overRoot)
      u.uFlat.value = smooth ? 0 : 1
      u.uTol.value = change?.tol ?? 0; u.uRange.value = Math.max(change?.maxDev ?? 1, u.uTol.value * 2)
      this.dress(now, sides)
      const cam = this.look(m, root, change?.place)
      // Building shaders one by one would hold up the main view, which shares the graphics driver.
      await Promise.all([r.compileAsync(this.scene, cam), r.compileAsync(this.over, cam)])
      r.setRenderTarget(this.picture); r.clear(); r.render(this.scene, cam)
      parts.look(cam, this.picture.depthTexture, WHOLE, WHOLE)
      r.setRenderTarget(this.lines); r.clear(); r.render(this.over, cam)
      r.setRenderTarget(null); r.clear(); r.render(this.flat, this.flatCam)
    } finally {
      this.scene.remove(root); this.over.remove(overRoot)
      if (sides) { parts.dropSide(sides.old, true); parts.dropSide(sides.now, true) }
      parts.unload(now); if (was) parts.unload(was)
    }
    // In an object, so that whoever waits for the drawing does not have to wait for this too.
    return { encoded: this.canvas.convertToBlob({ type: 'image/webp', quality: QUALITY }) }
  }

  /** Builds all shaders with a single triangle, so that the first real picture need not wait for them. */
  async warmUp() {
    const f = (...v: number[]) => new Float32Array(v), corners = [0, 0, 0, 1, 0, 0, 0, 1, 0], up = [0, 0, 1, 0, 0, 1, 0, 0, 1], edge = [0, 0, 0, 1, 0, 0]
    const normals = new Int16Array([0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0])
    const m: Subject = { soup: f(...corners), normals, facets: normals, edges: f(...edge), up: 'y', stats: { vertices: 3, triangles: 1, min: [0, 0, 0], max: [1, 1, 0], size: [1, 1, 0], area: 0.5, volume: 0, watertight: false, openEdges: 3, shells: 1 } }
    const side: Side = {
      same: new Uint32Array([0, 1, 2]), pos: f(...corners), nrm: f(...up), face: f(...up), dev: f(1, 1, 1), to: f(...corners), paired: new Uint8Array(3),
      edges: f(...edge), edgeTo: f(...edge), edgeVal: f(1), points: f(), pointTo: f(), pointVal: f(), pointKind: new Uint8Array(0),
    }
    await this.paint(m, { old: m, sides: { a: side, b: side }, tol: 0, maxDev: 1 }, false)
  }

  /** Shows the new version with its changes, and a ghost of what was removed. */
  private dress(now: Loaded<Drawable>, sides: { old: SideSet; now: SideSet } | null) {
    const { parts } = this
    parts.bodyStyle(now.body.material as any, { color: BODY })
    now.edges.uniforms.uOpacity.value = OUTLINE
    now.body.visible = !sides
    if (!sides) return
    for (const s of [sides.old, sides.now]) {
      for (const x of [s.same, s.changed, s.ghost]) parts.bodyStyle(x.material as any, { color: BODY })
      s.room.value = s.spacing ? DENSE_ROOM : 1e6
      parts.showLines(s, { edges: true, points: false, travel: false, behind: false, fine: false })
    }
    sides.old.same.visible = sides.old.changed.visible = sides.now.ghost.visible = false
  }

  /** A view from above, turned to the side of the largest change. */
  private look(m: Subject, root: Group, place?: Region): PerspectiveCamera {
    const lo = new Vector3(...m.stats.min), hi = new Vector3(...m.stats.max)
    const radius = Math.max(lo.distanceTo(hi) / 2, 1e-6), center = lo.clone().add(hi).multiplyScalar(0.5).applyMatrix4(root.matrixWorld)
    let turn = TURN, rise = RISE
    if (place) {
      const p = new Vector3(...place.center).applyMatrix4(root.matrixWorld).sub(center)
      if (Math.hypot(p.x, p.z) > radius * 0.2) turn = Math.round((Math.atan2(p.x, p.z) - TURN) / (Math.PI / 2)) * (Math.PI / 2) + TURN
      if (p.y < -radius * 0.3 && place.kind === 'added') rise = FROM_BELOW
    }
    const cam = new PerspectiveCamera(FOV, WIDTH / HEIGHT)
    const from = new Vector3(Math.sin(turn) * Math.cos(rise), Math.sin(rise), Math.cos(turn) * Math.cos(rise))
    const right = new Vector3(Math.cos(turn), 0, -Math.sin(turn)), above = from.clone().cross(right)
    const dist = frame(m, root, center, { from, right, above }, radius)
    cam.near = Math.max(dist - radius * 1.5, dist / 100); cam.far = dist + radius * 1.5
    cam.updateProjectionMatrix()
    cam.position.copy(from).multiplyScalar(dist).add(center)
    cam.lookAt(center); cam.updateMatrixWorld()
    this.key.position.set(-0.55, 1.15, 0.75).normalize().multiplyScalar(radius * 4).add(center); this.key.target.position.copy(center)
    return cam
  }
}

/** Moves `center` so that the model is in the middle of the picture, and returns how far away it fills it. */
function frame(m: Subject, root: Group, center: Vector3, { from, right, above }: Record<'from' | 'right' | 'above', Vector3>, radius: number): number {
  const slope = Math.tan((FOV * Math.PI) / 360) * FILL, wide = (slope * WIDTH) / HEIGHT
  const l = m.soup, step = Math.max(1, Math.floor(l.length / 3 / FRAME_POINTS)) * 3, seen: number[] = [], p = new Vector3()
  for (let i = 0; i < l.length; i += step) { p.set(l[i], l[i + 1], l[i + 2]).applyMatrix4(root.matrixWorld).sub(center); seen.push(p.dot(right), p.dot(above), p.dot(from)) }
  let dist = radius / slope, cx = 0, cy = 0
  // What is near looks larger, so moving changes the size a little; a few rounds settle it.
  for (let round = 0; round < 5; round++) {
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity
    for (let i = 0; i < seen.length; i += 3) {
      const d = Math.max(dist - seen[i + 2], dist / 100), x = (seen[i] - cx) / d, y = (seen[i + 1] - cy) / d
      if (x < x0) x0 = x; if (x > x1) x1 = x; if (y < y0) y0 = y; if (y > y1) y1 = y
    }
    cx += ((x0 + x1) / 2) * dist; cy += ((y0 + y1) / 2) * dist
    dist = Math.max(dist * Math.max((x1 - x0) / 2 / wide, (y1 - y0) / 2 / slope), radius / 100)
  }
  center.addScaledVector(right, cx).addScaledVector(above, cy)
  return dist
}
