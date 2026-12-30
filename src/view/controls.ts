import { OrthographicCamera, PerspectiveCamera, Quaternion, Vector3 } from 'three'
import { PadGesture, type PadFinger } from './pad'

/** A press that travels less than this, in pixels, is a click. Fingers are less steady than a mouse. */
const CLICK_TRAVEL = 4, TAP_TRAVEL = 10
/** How far the view turns when the mouse crosses its height, in radians. */
const TURN_PER_HEIGHT = 5.2
/** Averages a turning speed over this many seconds, because single events are too uneven to give one. */
const SPEED_WINDOW = 0.04
/** A millimetre on the touchpad moves the view this many pixels. */
const PAD_PX_PER_MM = 8
/** A touchpad is small, so spreading the fingers zooms by more than they spread. */
const PAD_ZOOM = 1.5
/** The touchpad reports at its own pace, not the screen's. Spreading its moves over this many seconds hides that. */
const PAD_SMOOTH = 0.02
/** Windows turns the same fingers into wheel events, also for a while after they left; a pause this long, in ms, ends them. */
const PAD_WHEEL_GAP = 150

export type TurnKey = 'shift' | 'ctrl' | 'alt'

/** Turntable camera: orbit, pan, and zoom towards the cursor or between two fingers. Y is up in the world. */
export class Controls {
  persp = new PerspectiveCamera(35, 1, 0.01, 1000)
  ortho = new OrthographicCamera(-1, 1, 1, -1, 0.01, 1000)
  target = new Vector3()
  dist = 5
  az = 0.72
  el = 0.42
  isOrtho = false
  fov = 35
  /** Size of what is on screen, for clip planes. */
  radius = 1
  home = new Vector3()
  onChange: (moving: boolean) => void = () => {}
  /** Finds the surface point under a screen position, so zoom and pivot follow the model. */
  pick: (x: number, y: number) => Vector3 | null = () => null
  /** The part of the screen that shows the picture under a point. */
  view: (x: number, y: number) => { left: number; top: number; width: number; height: number } = () => this.dom.getBoundingClientRect()
  onClick: (e: PointerEvent) => void = () => {}
  enabled = true
  /** Keep turning for a moment after the button is released. */
  inertia = false
  /** Holding one of these makes two fingers on the touchpad turn the view instead of moving it. */
  turnKeys: TurnKey[] = ['shift']
  padSpeed = 1
  /** When the person last moved the view, so that background work can wait. */
  touched = -Infinity
  private goal: { target: Vector3; dist: number; az: number; el: number } | null = null
  /** Turning speed in radians per second. */
  private vel = { az: 0, el: 0 }
  private down: { x: number; y: number; b: number; sx: number; sy: number; moved: boolean; t: number } | null = null

  /** Where each finger is. Two of them move and zoom the view together. */
  private fingers = new Map<number, { x: number; y: number }>()
  private pinch: { x: number; y: number; gap: number } | null = null

  private readPinch() {
    const [a, b] = [...this.fingers.values()]
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, gap: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)) }
  }

  /** Follows two fingers: the point between them stays under them, and their distance sets the zoom. */
  private movePinch() {
    const was = this.pinch!, now = this.readPinch()
    this.pan(now.x - was.x, now.y - was.y)
    this.zoomAt(now.x, now.y, was.gap / now.gap)
    this.pinch = now
    this.touched = performance.now()
    this.onChange(true)
  }

  private pad = new PadGesture()
  /** Moves of the touchpad that the view has not made yet; `zoom` is a logarithm. */
  private owed = { x: 0, y: 0, zoom: 0, az: 0, el: 0 }
  private padVel = { az: 0, el: 0, t: 0 }
  private padSeen = -Infinity
  /** Where the mouse is over the view, or null when it is elsewhere. */
  private mouse: { x: number; y: number } | null = null

  /** Follows the fingers on a touchpad. `keys` are the modifier keys held at that moment. */
  touchpad(fingers: PadFinger[], keys: string[]) {
    const held = this.pad.active
    // Pressing the touchpad makes it a mouse button, which moves the view by itself.
    const ours = this.enabled && !this.down && (held || this.mouse)
    const now = performance.now()
    const step = this.pad.read(ours ? fingers : [], now)
    if (!step) { if (held) this.padLifted(now); return }
    this.padSeen = now
    if (!step.dx && !step.dy && step.zoom === 1) { if (!held) this.padVel = { az: 0, el: 0, t: now }; return }
    this.goal = null; this.vel.az = this.vel.el = 0; this.touched = now
    const { owed, padVel } = this
    const px = PAD_PX_PER_MM * this.padSpeed
    const dt = Math.max(1, now - padVel.t) / 1000
    let az = 0, el = 0
    if (step.alone || this.turnKeys.some((k) => keys.includes(k))) {
      const k = (px * TURN_PER_HEIGHT) / this.dom.clientHeight
      az = -step.dx * k; el = step.dy * k
      owed.az += az; owed.el += el
    } else { owed.x += step.dx * px; owed.y += step.dy * px }
    owed.zoom -= Math.log(step.zoom) * PAD_ZOOM * this.padSpeed
    const w = 1 - Math.exp(-dt / SPEED_WINDOW)
    padVel.az += (az / dt - padVel.az) * w; padVel.el += (el / dt - padVel.el) * w; padVel.t = now
    this.onChange(true)
  }

  private padLifted(now: number) {
    if (this.inertia && !this.down && now - this.padVel.t < 60) { this.vel.az = this.padVel.az; this.vel.el = this.padVel.el }
    this.onChange(true)
  }

  /** Makes part of the moves the touchpad asked for. Returns true while some are left. */
  private payOwed(dt: number) {
    const o = this.owed
    const px = Math.abs(o.x) + Math.abs(o.y) + (Math.abs(o.zoom) + Math.abs(o.az) + Math.abs(o.el)) * this.dom.clientHeight
    if (!px) return false
    // The last bit, too small to see, is made at once.
    const k = px < 0.1 ? 1 : 1 - Math.exp(-dt / PAD_SMOOTH)
    this.pan(o.x * k, o.y * k)
    this.az += o.az * k; this.el = clampEl(this.el + o.el * k)
    if (o.zoom) {
      const r = this.dom.getBoundingClientRect(), at = this.mouse ?? { x: r.left + r.width / 2, y: r.top + r.height / 2 }
      this.zoomAt(at.x, at.y, Math.exp(o.zoom * k))
    }
    for (const n of ['x', 'y', 'zoom', 'az', 'el'] as const) o[n] *= 1 - k
    return true
  }

  /** Is this wheel event what Windows made of fingers that the view already follows? */
  private wheelOfPad() {
    const now = performance.now()
    if (!this.pad.active && now - this.padSeen > PAD_WHEEL_GAP) return false
    this.padSeen = now
    return true
  }

  constructor(public dom: HTMLElement) {
    for (const type of ['pointerenter', 'pointermove'] as const) dom.addEventListener(type, (e) => { if (e.pointerType !== 'touch') this.mouse = { x: e.clientX, y: e.clientY } })
    dom.addEventListener('pointerleave', () => { this.mouse = null })
    dom.addEventListener('pointerdown', (e) => {
      if (!this.enabled) return
      if (e.target !== dom) return
      dom.setPointerCapture(e.pointerId)
      this.goal = null; this.vel.az = this.vel.el = 0; this.touched = performance.now()
      if (e.pointerType === 'touch') {
        this.fingers.set(e.pointerId, { x: e.clientX, y: e.clientY })
        if (this.fingers.size > 1) { this.down = null; this.pinch = this.readPinch(); return }
      }
      this.down = { x: e.clientX, y: e.clientY, b: e.button, sx: e.clientX, sy: e.clientY, moved: false, t: performance.now() }
    })
    dom.addEventListener('pointermove', (e) => {
      const finger = this.fingers.get(e.pointerId)
      if (finger) { finger.x = e.clientX; finger.y = e.clientY }
      if (this.pinch) { if (finger) this.movePinch(); return }
      const d = this.down
      if (!d) return
      const dx = e.clientX - d.x, dy = e.clientY - d.y
      if (!dx && !dy) return
      // The view follows from the first pixel; a press that travels less than this still counts as a click.
      if (Math.hypot(e.clientX - d.sx, e.clientY - d.sy) >= (finger ? TAP_TRAVEL : CLICK_TRAVEL)) d.moved = true
      d.x = e.clientX; d.y = e.clientY
      const now = performance.now(), dt = Math.max(1, now - d.t) / 1000
      this.touched = now
      if (d.b === 0 && !e.shiftKey && !e.ctrlKey) {
        const k = TURN_PER_HEIGHT / dom.clientHeight
        const w = 1 - Math.exp(-dt / SPEED_WINDOW)
        this.vel.az += ((-dx * k) / dt - this.vel.az) * w; this.vel.el += ((dy * k) / dt - this.vel.el) * w
        this.az -= dx * k
        this.el = clampEl(this.el + dy * k)
      } else if (e.ctrlKey && d.b === 0) this.dist *= Math.exp(dy * 0.006)
      else this.pan(dx, dy)
      d.t = now
      this.onChange(true)
    })
    /** Lifting one of two fingers goes on turning with the other, and never counts as a tap. */
    const lift = (e: PointerEvent) => {
      this.fingers.delete(e.pointerId)
      if (!this.pinch) return false
      this.pinch = this.fingers.size > 1 ? this.readPinch() : null
      const [last] = this.fingers.values()
      this.down = !this.pinch && last ? { x: last.x, y: last.y, b: 0, sx: last.x, sy: last.y, moved: true, t: performance.now() } : null
      this.vel.az = this.vel.el = 0
      this.onChange(true)
      return true
    }
    const up = (e: PointerEvent) => {
      if (lift(e)) return
      const d = this.down
      this.down = null
      if (!d) return
      if (!this.inertia || !d.moved || d.b !== 0 || e.shiftKey || e.ctrlKey || performance.now() - d.t > 60) this.vel.az = this.vel.el = 0
      if (!d.moved) { if (d.b === 0) this.onClick(e); return }
      this.onChange(true)
    }
    dom.addEventListener('pointerup', up)
    dom.addEventListener('pointercancel', (e) => {
      if (lift(e)) return
      this.down = null; this.vel.az = this.vel.el = 0 })
    dom.addEventListener('contextmenu', (e) => e.preventDefault())
    dom.addEventListener('wheel', (e) => {
      if (!this.enabled) return
      e.preventDefault()
      if (this.wheelOfPad()) return
      this.goal = null; this.vel.az = this.vel.el = 0; this.touched = performance.now()
      const unit = e.deltaMode === 1 ? 33 : 1
      const k = Math.exp(Math.max(-240, Math.min(240, e.deltaY * unit)) * (e.ctrlKey ? 0.008 : 0.0014))
      this.zoomAt(e.clientX, e.clientY, k)
      this.onChange(true)
    }, { passive: false })
    dom.addEventListener('dblclick', (e) => {
      const p = this.pick(e.clientX, e.clientY)
      if (p) this.go({ target: p, dist: Math.min(this.dist, this.dist * 0.6) })
    })
  }

  get camera() { return this.isOrtho ? this.ortho : this.persp }
  get dragging() { return !!this.down?.moved || !!this.pinch || this.pad.active }
  /** Is a button held, or did the view move a moment ago? */
  get busy() { return !!this.down || !!this.pinch || this.pad.active || !!this.goal || performance.now() - this.touched < 400 }

  /** Both halves of a split view are the same height, so any point tells. */
  private viewHeight() { const r = this.dom.getBoundingClientRect(); return this.view(r.left, r.top).height }

  private pan(dx: number, dy: number) {
    const s = (2 * this.dist * Math.tan((this.fov * Math.PI) / 360)) / this.viewHeight()
    const { right, up } = this.basis()
    this.target.addScaledVector(right, -dx * s).addScaledVector(up, dy * s)
  }

  private zoomAt(x: number, y: number, k: number) {
    const min = this.radius * 1e-4, max = this.radius * 60
    const d = Math.max(min, Math.min(max, this.dist * k))
    k = d / this.dist
    const r = this.view(x, y)
    const s = (2 * this.dist * Math.tan((this.fov * Math.PI) / 360)) / r.height
    const { right, up } = this.basis()
    const ox = (x - r.left - r.width / 2) * s, oy = -(y - r.top - r.height / 2) * s
    this.target.addScaledVector(right, ox * (1 - k)).addScaledVector(up, oy * (1 - k))
    this.dist = d
  }

  basis() {
    const f = this.dir().negate()
    const right = new Vector3(Math.cos(this.az), 0, -Math.sin(this.az))
    return { right, up: new Vector3().crossVectors(right, f) }
  }
  /** From the target to the eye. */
  dir() { const c = Math.cos(this.el); return new Vector3(Math.sin(this.az) * c, Math.sin(this.el), Math.cos(this.az) * c) }

  /** Distance at which a sphere of radius r fills the view. */
  fitDist(r: number, aspect: number) {
    const v = (this.fov * Math.PI) / 360, h = Math.atan(Math.tan(v) * aspect)
    return (r / Math.sin(Math.min(v, h))) * 1.04
  }

  go(g: Partial<{ target: Vector3; dist: number; az: number; el: number }>, instant = false) {
    const goal = { target: (g.target ?? this.target).clone(), dist: g.dist ?? this.dist, az: g.az ?? this.az, el: clampEl(g.el ?? this.el) }
    while (goal.az - this.az > Math.PI) goal.az -= 2 * Math.PI
    while (goal.az - this.az < -Math.PI) goal.az += 2 * Math.PI
    this.vel.az = this.vel.el = 0
    this.owed = { x: 0, y: 0, zoom: 0, az: 0, el: 0 }
    if (instant) { this.target.copy(goal.target); this.dist = goal.dist; this.az = goal.az; this.el = goal.el; this.goal = null } else this.goal = goal
    this.onChange(true)
  }

  /** Advance animation. Returns true while the camera is still moving. */
  tick(dt: number): boolean {
    const g = this.goal
    if (g) {
      const k = 1 - Math.exp(-dt * 11)
      this.target.lerp(g.target, k)
      this.dist *= Math.pow(g.dist / this.dist, k)
      this.az += (g.az - this.az) * k; this.el += (g.el - this.el) * k
      if (this.target.distanceTo(g.target) < this.dist * 2e-4 && Math.abs(g.dist / this.dist - 1) < 5e-4 && Math.abs(g.az - this.az) + Math.abs(g.el - this.el) < 2e-4) {
        this.target.copy(g.target); this.dist = g.dist; this.az = g.az; this.el = g.el; this.goal = null
      }
      return true
    }
    const paid = this.payOwed(dt)
    if (!this.down && Math.hypot(this.vel.az, this.vel.el) > 0.02) {
      this.az += this.vel.az * dt; this.el = clampEl(this.el + this.vel.el * dt)
      const f = Math.exp(-dt * 7)
      this.vel.az *= f; this.vel.el *= f
      return true
    }
    return paid
  }

  update(aspect: number) {
    const d = this.dir()
    const eye = this.target.clone().addScaledVector(d, this.dist)
    const { right, up } = this.basis()
    const back = d
    const q = new Quaternion()
    const m = this.persp.matrix
    m.makeBasis(right, up, back)
    q.setFromRotationMatrix(m)
    const off = eye.distanceTo(this.home)
    const near = Math.max(this.dist * 0.004, off - this.radius * 2.2, this.radius * 1e-5), far = off + this.radius * 9
    const p = this.persp
    p.fov = this.fov; p.aspect = aspect; p.near = near; p.far = far
    p.position.copy(eye); p.quaternion.copy(q); p.updateProjectionMatrix(); p.updateMatrixWorld()
    const o = this.ortho, h = this.dist * Math.tan((this.fov * Math.PI) / 360)
    o.top = h; o.bottom = -h; o.left = -h * aspect; o.right = h * aspect
    const back2 = this.radius * 6 + this.dist
    o.position.copy(this.target).addScaledVector(d, back2); o.near = 0; o.far = back2 + off + this.radius * 9
    o.quaternion.copy(q); o.updateProjectionMatrix(); o.updateMatrixWorld()
  }
}

const clampEl = (e: number) => Math.max(-Math.PI / 2 + 1e-4, Math.min(Math.PI / 2 - 1e-4, e))
