/** Turns the fingers on a touchpad into moves of the view: two fingers move and zoom it, both at the same time. */

/** A finger on the touchpad, in millimetres from its corner. */
export interface PadFinger { id: number; x: number; y: number }
export interface PadStep { dx: number; dy: number; zoom: number }

/** Resting fingers tremble, so nothing moves before they travel this far, in millimetres. */
const MOVE_TRAVEL = 0.4, PINCH_TRAVEL = 1.5
/** Fingers that move together also drift apart a little. Moving this far, in millimetres, forgets the drift. */
const DRIFT_FORGET = 10

interface Pair { x: number; y: number; gap: number }

export class PadGesture {
  private ids = ''
  private last: Pair = { x: 0, y: 0, gap: 1 }
  private moving = false
  private zooming = false

  get active() { return !!this.ids }

  /** The move since the last call, in millimetres, and how much the fingers spread. Null without two fingers. */
  read(fingers: PadFinger[]): PadStep | null {
    // Three or more fingers are gestures of Windows itself.
    if (fingers.length !== 2) { this.ids = ''; return null }
    const [a, b] = [...fingers].sort((p, q) => p.id - q.id)
    const now = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, gap: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)) }
    const ids = `${a.id},${b.id}`
    if (ids !== this.ids) { this.ids = ids; this.last = now; this.moving = this.zooming = false; return { dx: 0, dy: 0, zoom: 1 } }

    const was = this.last, step = { dx: 0, dy: 0, zoom: 1 }
    const travel = Math.hypot(now.x - was.x, now.y - was.y)
    // What it takes to start is left out of the move, so the view starts without a jump.
    if (this.moving) { step.dx = now.x - was.x; step.dy = now.y - was.y; was.x = now.x; was.y = now.y }
    else if (travel >= MOVE_TRAVEL) { this.moving = true; was.x = now.x; was.y = now.y }
    if (this.zooming) { step.zoom = now.gap / was.gap; was.gap = now.gap }
    else if (Math.abs(now.gap - was.gap) >= PINCH_TRAVEL) { this.zooming = true; was.gap = now.gap }
    else if (this.moving) was.gap += (now.gap - was.gap) * Math.min(1, travel / DRIFT_FORGET)
    return step
  }
}
