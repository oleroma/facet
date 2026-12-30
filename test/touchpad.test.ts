import { createRequire } from 'node:module'
import { afterEach, expect, it, vi } from 'vitest'
import { Controls } from '../src/view/controls'

const { Frames, millimetres } = createRequire(import.meta.url)('../electron/touchpad.cjs')

/** An 800 by 800 view with the mouse over its middle, and two fingers 20 mm apart on the touchpad. */
function pad() {
  const dom = Object.assign(new EventTarget(), { clientHeight: 800, setPointerCapture() {}, getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 800 }) })
  const c = new Controls(dom as unknown as HTMLElement)
  const send = (type: string, more: object) => dom.dispatchEvent(Object.assign(new Event(type), { clientX: 400, clientY: 400, pointerType: 'mouse', ...more }))
  send('pointermove', {})
  const fingers = (x: number, y: number, gap = 20, keys: string[] = []) => c.touchpad([{ id: 1, x: x - gap / 2, y }, { id: 2, x: x + gap / 2, y }], keys)
  const settle = () => { for (let i = 0; i < 200 && c.tick(0.016); i++); }
  return { c, send, fingers, settle, lift: () => c.touchpad([], []) }
}

it('moves the view with two fingers without zooming or turning it', () => {
  const { c, fingers, settle } = pad()
  const { az, dist } = c, was = c.target.clone()
  fingers(50, 30); for (let i = 1; i <= 20; i++) fingers(50 + i, 30, 20 + i * 0.1)
  settle()
  expect(c.target.distanceTo(was)).toBeGreaterThan(0.1)
  expect(c.dist).toBe(dist)
  expect(c.az).toBe(az)
})

it('moves and zooms at the same time', () => {
  const { c, fingers, settle } = pad()
  const { dist } = c, was = c.target.clone()
  fingers(50, 30); for (let i = 1; i <= 20; i++) fingers(50 + i, 30, 20 + i)
  settle()
  expect(c.target.distanceTo(was)).toBeGreaterThan(0.1)
  expect(c.dist).toBeLessThan(dist * 0.5)
})

it('turns the view only while a chosen key is held', () => {
  const { c, fingers, settle } = pad()
  const { az } = c, was = c.target.clone()
  c.turnKeys = ['alt']
  fingers(50, 30, 20, ['shift']); for (let i = 1; i <= 10; i++) fingers(50 + i, 30, 20, ['alt'])
  settle()
  expect(c.az).toBeLessThan(az - 0.3)
  expect(c.target.distanceTo(was)).toBe(0)
  const turned = c.az
  for (let i = 11; i <= 20; i++) fingers(50 + i, 30, 20, ['shift'])
  settle()
  expect(c.az).toBe(turned)
  expect(c.target.distanceTo(was)).toBeGreaterThan(0.1)
})

afterEach(() => { vi.restoreAllMocks() })

/** A pad whose reports come 8 ms apart. `one` moves the finger that is left of two. */
function timed() {
  let now = 1000
  vi.spyOn(performance, 'now').mockImplementation(() => now)
  const p = pad()
  const report = (list: { id: number; x: number; y: number }[]) => { now += 8; p.c.touchpad(list, []) }
  return { ...p, fingers: (x: number) => report([{ id: 1, x, y: 30 }, { id: 2, x: x + 20, y: 30 }]), one: (x: number, id = 1) => report([{ id, x, y: 30 }]), lift: () => report([]) }
}

it('turns the view with one finger after the other lifts, and moves it again when that is back', () => {
  const { c, fingers, one, settle } = timed()
  const { az } = c, start = c.target.clone()
  for (let i = 0; i <= 10; i++) fingers(50 + i)
  settle()
  const moved = c.target.clone()
  expect(moved.distanceTo(start)).toBeGreaterThan(0.1)
  expect(c.az).toBe(az)
  for (let i = 0; i <= 40; i++) one(50 + i * 0.5)
  settle()
  const turned = c.az
  expect(turned).toBeLessThan(az - 0.3)
  expect(c.target.distanceTo(moved)).toBe(0)
  for (let i = 0; i <= 10; i++) fingers(70 + i)
  settle()
  expect(c.az).toBe(turned)
  expect(c.target.distanceTo(moved)).toBeGreaterThan(0.1)
  // Either finger may be the one that stays.
  for (let i = 0; i <= 40; i++) one(90 + i * 0.5, 2)
  settle()
  expect(c.az).toBeLessThan(turned - 0.3)
})

it('does not turn the view when both fingers leave a moment apart, or with one finger from the start', () => {
  const { c, fingers, one, lift, settle } = timed()
  const { az } = c
  for (let i = 0; i <= 10; i++) fingers(50 + i)
  for (let i = 0; i < 5; i++) one(50 + i * 2)
  lift()
  settle()
  const was = c.target.clone()
  for (let i = 0; i <= 40; i++) one(50 + i)
  settle()
  expect(c.az).toBe(az)
  expect(c.target.distanceTo(was)).toBe(0)
})

it('spreads a move over frames and ends exactly where the fingers asked', () => {
  const { c, fingers, settle } = pad()
  fingers(50, 30, 20, ['shift']); fingers(51, 30, 20, ['shift'])
  const { az } = c
  fingers(61, 30, 20, ['shift'])
  c.tick(0.008)
  const part = az - c.az
  settle()
  const all = az - c.az
  expect(part).toBeGreaterThan(0)
  expect(part).toBeLessThan(all / 2)
  expect(all).toBeCloseTo((10 * 8 * 5.2) / 800)
})

it('ignores the wheel events Windows makes of the same fingers, but not a mouse wheel', () => {
  const { c, send, fingers, settle, lift } = pad()
  fingers(50, 30); fingers(52, 30); lift(); settle()
  const { dist } = c
  send('wheel', { deltaMode: 0, deltaY: 40 })
  expect(c.dist).toBe(dist)
  const other = pad()
  other.send('wheel', { deltaMode: 0, deltaY: 100 })
  expect(other.c.dist).toBeGreaterThan(dist)
})

it('leaves three fingers, resting fingers and fingers beside the view alone', () => {
  const { c, send, fingers, settle } = pad()
  const { dist } = c, was = c.target.clone()
  for (let i = 0; i < 10; i++) c.touchpad([1, 2, 3].map((id) => ({ id, x: id * 20 + i, y: 30 })), [])
  for (let i = 0; i < 10; i++) fingers(50 + (i % 2) * 0.2, 30, 20 + (i % 2))
  c.touchpad([], [])
  send('pointerleave', {})
  fingers(50, 30); fingers(60, 30, 40)
  settle()
  expect(c.target.distanceTo(was)).toBe(0)
  expect(c.dist).toBe(dist)
})

it('puts together fingers that arrive in separate reports, without palms', () => {
  const f = new Frames()
  const slot = (id: number, more = {}) => ({ id, tip: true, sure: true, x: id, y: 0, ...more })
  expect(f.add(3, [slot(1)])).toBeNull()
  expect(f.add(0, [slot(2)])).toBeNull()
  expect(f.add(0, [slot(3, { sure: false })])).toEqual([{ id: 1, x: 1, y: 0 }, { id: 2, x: 2, y: 0 }])
  // A report with room for five fingers holds old ones after those that count.
  expect(f.add(2, [slot(1), slot(2, { tip: false }), slot(9)])).toEqual([{ id: 1, x: 1, y: 0 }])
})

it('reads the size of a touchpad from its HID units', () => {
  expect(millimetres({ unit: 0x13, exponent: 0xe, logical: 1000, physical: 400 })).toBeCloseTo(0.1016)
  expect(millimetres({ unit: 0x11, exponent: 0xfffffffe, logical: 1000, physical: 1000 })).toBeCloseTo(0.1)
  expect(millimetres({ unit: 0, exponent: 0, logical: 1000, physical: 1000 })).toBeNull()
})
