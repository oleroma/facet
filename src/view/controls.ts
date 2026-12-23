import { OrthographicCamera, PerspectiveCamera, Quaternion, Vector3 } from 'three'

/** Turntable camera: orbit, pan, and zoom towards the cursor. Y is up in the world. */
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
  onClick: (e: PointerEvent) => void = () => {}
  enabled = true
  /** Keep turning for a moment after the button is released. */
  inertia = false
  /** When the person last moved the view, so that background work can wait. */
  touched = -Infinity
  private goal: { target: Vector3; dist: number; az: number; el: number } | null = null
  /** Turning speed in radians per second. */
  private vel = { az: 0, el: 0 }
  private down: { x: number; y: number; b: number; sx: number; sy: number; moved: boolean; t: number } | null = null

  constructor(public dom: HTMLElement) {
    dom.addEventListener('pointerdown', (e) => {
      if (!this.enabled) return
      if (e.target !== dom) return
      dom.setPointerCapture(e.pointerId)
      this.goal = null; this.vel.az = this.vel.el = 0; this.touched = performance.now()
      this.down = { x: e.clientX, y: e.clientY, b: e.button, sx: e.clientX, sy: e.clientY, moved: false, t: performance.now() }
    })
    dom.addEventListener('pointermove', (e) => {
      const d = this.down
      if (!d) return
      const dx = e.clientX - d.x, dy = e.clientY - d.y
      if (!dx && !dy) return
      // The view follows from the first pixel; a press that travels less than this still counts as a click.
      if (Math.hypot(e.clientX - d.sx, e.clientY - d.sy) >= 4) d.moved = true
      d.x = e.clientX; d.y = e.clientY
      const now = performance.now(), dt = Math.max(1, now - d.t) / 1000
      this.touched = now
      if (d.b === 0 && !e.shiftKey && !e.ctrlKey) {
        const k = 5.2 / dom.clientHeight
        // Average over about 40 ms, because single events are too uneven to give a speed.
        const w = 1 - Math.exp(-dt / 0.04)
        this.vel.az += ((-dx * k) / dt - this.vel.az) * w; this.vel.el += ((dy * k) / dt - this.vel.el) * w
        this.az -= dx * k
        this.el = clampEl(this.el + dy * k)
      } else if (e.ctrlKey && d.b === 0) this.dist *= Math.exp(dy * 0.006)
      else this.pan(dx, dy)
      d.t = now
      this.onChange(true)
    })
    const up = (e: PointerEvent) => {
      const d = this.down
      this.down = null
      if (!d) return
      if (!this.inertia || !d.moved || d.b !== 0 || e.shiftKey || e.ctrlKey || performance.now() - d.t > 60) this.vel.az = this.vel.el = 0
      if (!d.moved) { if (d.b === 0) this.onClick(e); return }
      this.onChange(true)
    }
    dom.addEventListener('pointerup', up)
    dom.addEventListener('pointercancel', () => { this.down = null; this.vel.az = this.vel.el = 0 })
    dom.addEventListener('contextmenu', (e) => e.preventDefault())
    dom.addEventListener('wheel', (e) => {
      if (!this.enabled) return
      e.preventDefault()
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
  get dragging() { return !!this.down?.moved }
  /** Is a button held, or did the view move a moment ago? */
  get busy() { return !!this.down || !!this.goal || performance.now() - this.touched < 400 }

  private pan(dx: number, dy: number) {
    const s = (2 * this.dist * Math.tan((this.fov * Math.PI) / 360)) / this.dom.clientHeight
    const { right, up } = this.basis()
    this.target.addScaledVector(right, -dx * s).addScaledVector(up, dy * s)
  }

  private zoomAt(x: number, y: number, k: number) {
    const min = this.radius * 1e-4, max = this.radius * 60
    const d = Math.max(min, Math.min(max, this.dist * k))
    k = d / this.dist
    const r = this.dom.getBoundingClientRect()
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
    if (!this.down && Math.hypot(this.vel.az, this.vel.el) > 0.02) {
      this.az += this.vel.az * dt; this.el = clampEl(this.el + this.vel.el * dt)
      const f = Math.exp(-dt * 7)
      this.vel.az *= f; this.vel.el *= f
      return true
    }
    return false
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
