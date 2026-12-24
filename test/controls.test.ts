import { expect, it } from 'vitest'
import { Controls } from '../src/view/controls'

/** A 400 by 800 screen that events can be sent to. */
function screen() {
  const dom = Object.assign(new EventTarget(), { clientHeight: 800, setPointerCapture() {}, getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 800 }) })
  const c = new Controls(dom as unknown as HTMLElement)
  let taps = 0
  c.onClick = () => { taps++ }
  const send = (type: string, pointerId: number, clientX: number, clientY: number) =>
    dom.dispatchEvent(Object.assign(new Event(type), { pointerId, clientX, clientY, button: 0, pointerType: 'touch' }))
  return { c, send, taps: () => taps }
}

it('turns the view with one finger and moves and zooms it with two', () => {
  const { c, send, taps } = screen()
  const { az, dist } = c
  send('pointerdown', 1, 200, 400); send('pointermove', 1, 240, 400)
  expect(c.az).not.toBe(az)
  const turned = c.az
  send('pointerdown', 2, 340, 400)
  send('pointermove', 1, 190, 400); send('pointermove', 2, 390, 400)
  expect(c.az).toBe(turned)
  expect(c.dist).toBeCloseTo(dist / 2)
  // Both fingers move the same way: the view follows and the zoom stays.
  const { x, y, z } = c.target
  send('pointermove', 1, 190, 500); send('pointermove', 2, 390, 500)
  expect(c.dist).toBeCloseTo(dist / 2)
  expect(Math.hypot(c.target.x - x, c.target.y - y, c.target.z - z)).toBeGreaterThan(0)
  // The finger that stays goes on turning, without a jump.
  send('pointerup', 2, 390, 500)
  expect(c.az).toBe(turned)
  send('pointermove', 1, 200, 500)
  expect(c.az).toBeCloseTo(turned - (10 * 5.2) / 800)
  send('pointerup', 1, 200, 500)
  expect(taps()).toBe(0)
  expect(c.dragging).toBe(false)
})

it('takes an unsteady press for a tap, and two fingers for none', () => {
  const { send, taps } = screen()
  send('pointerdown', 1, 200, 400); send('pointermove', 1, 206, 403); send('pointerup', 1, 206, 403)
  expect(taps()).toBe(1)
  send('pointerdown', 1, 200, 400); send('pointerdown', 2, 300, 400); send('pointerup', 1, 200, 400); send('pointerup', 2, 300, 400)
  expect(taps()).toBe(1)
})
