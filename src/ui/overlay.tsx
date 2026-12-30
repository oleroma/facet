// Labels drawn over the 3D picture: change pins, measurements, the axis ball, the split handle and the cursor readout.
import { useEffect, useRef } from 'preact/hooks'
import { signal } from '@preact/signals'
import { Vector3 } from 'three'
import * as st from '../store'
import { num } from './bits'
import { besidePointer } from './place'
import type { Region } from '../engine/diff'

const KIND = { added: 'Added', removed: 'Removed', reshaped: 'Reshaped' }
export const kindName = (r: Region) => KIND[r.kind]

export const points = signal<Vector3[]>([])
const splitPos = signal(0.5)
const hover = signal<{ x: number; y: number; text: string; tone: string } | null>(null)

/** How near a corner a click must be to measure from it, in pixels. */
const MOUSE_SNAP = 12, TOUCH_SNAP = 28

export function Overlay() {
  const box = useRef<HTMLDivElement>(null)
  const pins = useRef<(HTMLButtonElement | null)[]>([])
  const svg = useRef<SVGSVGElement>(null)
  const gizmo = useRef<SVGSVGElement>(null)
  const s = st.settings.value
  const cmp = st.comparing.value

  useEffect(() => {
    const v = st.viewer
    v.onSamples = (n, of) => { const c = st.samples.peek(); if (n === of || n % 4 === 1) { if (c[0] !== n || c[1] !== of) st.samples.value = [n, of] } }
    v.onFrame = () => {
      place(); drawMeasure(); drawGizmo()
    }
    const at = new Vector3(), edge = new Vector3()
    const place = () => {
      const list = st.regs.peek(), side = st.settings.peek().mode === 'side'
      const W = v.canvas.clientWidth, H = v.canvas.clientHeight
      const stacked = side && v.stacked
      /** The new version has the right half, or the lower one. */
      const half = (p: { x: number; y: number }) => { if (!side) return; if (stacked) p.y = (H + p.y) / 2; else p.x = (W + p.x) / 2 }
      if (side) v.controls.update(stacked ? W / (H / 2) : W / 2 / H)
      const { right } = v.controls.basis()
      const used: { x: number; y: number }[] = []
      for (let i = 0; i < pins.current.length; i++) {
        const el = pins.current[i], r = list[i]
        if (!el || !r) continue
        at.set(...r.center).applyMatrix4(v.root.matrixWorld)
        const p = v.project(at)
        const q = v.project(edge.copy(at).addScaledVector(right, r.radius))
        half(p); half(q)
        const size = Math.max(26, Math.min(420, Math.hypot(q.x - p.x, q.y - p.y) * 2 + 14))
        // A big place gets its number at the largest change; a small one gets a ring around it.
        const wide = size > 60 && i !== st.picked.peek()
        if (wide) { const k = v.project(edge.set(...r.peak).applyMatrix4(v.root.matrixWorld)); half(k); p.x = k.x; p.y = k.y }
        const up = wide ? 28 : size
        const out = !p.front || p.x < -20 || p.y < -20 || p.x > W + 20 || p.y > H + 20
        el.style.transform = `translate(${p.x}px,${p.y}px)`
        el.style.setProperty('--s', up + 'px')
        // Pins on top of each other would hide their numbers, so later ones step aside.
        let dx = 0
        while (used.some((u) => Math.abs(u.x - (p.x + dx)) < 22 && Math.abs(u.y - (p.y - up / 2)) < 20) && dx < 200) dx += 23
        used.push({ x: p.x + dx, y: p.y - up / 2 })
        el.style.setProperty('--dx', dx + 'px')
        el.dataset.small = size <= 60 ? '1' : '0'
        const cfg = st.settings.peek(), tiny = size < 40
        const wanted = !out && (cfg.pins || (cfg.tinyPins && tiny))
        const hid = wanted && !v.controls.dragging && list.length <= 60 && v.occluded(at.set(...r.peak).applyMatrix4(v.root.matrixWorld))
        el.style.visibility = !wanted || (hid && !cfg.xrayChanges) ? 'hidden' : 'visible'
        el.dataset.hid = hid ? '1' : '0'
      }
      if (side) v.controls.update(W / H)
    }
    const drawMeasure = () => {
      const l = points.peek(), g = svg.current
      if (!g) return
      const p = l.map((x) => v.project(x))
      g.innerHTML = ''
      const add = (n: string, a: Record<string, any>, t?: string) => { const e = document.createElementNS('http://www.w3.org/2000/svg', n); for (const k in a) e.setAttribute(k, a[k]); if (t) e.textContent = t; g.append(e); return e }
      const tag = (x: number, y: number, t: string) => { add('rect', { x: x - t.length * 4 - 9, y: y - 12, width: t.length * 8 + 18, height: 24, rx: 6, class: 'mbox' }); add('text', { x, y: y + 4.5, class: 'mtext' }, t) }
      const cfg = st.settings.peek()
      if (cfg.bounds && st.model.peek() && !(st.comparing.peek() && cfg.mode === 'side')) {
        const { min, max } = v.box, mid = v.center
        const nx = v.controls.dir().x > 0 ? max.x : min.x, nz = v.controls.dir().z > 0 ? max.z : min.z
        const far = nx === max.x ? min.x : max.x
        for (const [q, n] of [[new Vector3(mid.x, min.y, nz), max.x - min.x], [new Vector3(nx, min.y, mid.z), max.z - min.z], [new Vector3(far, mid.y, nz), max.y - min.y]] as const) { const c = v.project(q); if (c.front) tag(c.x, c.y, num(n)) }
      }
      for (let i = 0; i + 1 < p.length; i += 2) {
        add('line', { x1: p[i].x, y1: p[i].y, x2: p[i + 1].x, y2: p[i + 1].y, class: 'mline0' }); add('line', { x1: p[i].x, y1: p[i].y, x2: p[i + 1].x, y2: p[i + 1].y, class: 'mline' })
        const x = (p[i].x + p[i + 1].x) / 2, y = (p[i].y + p[i + 1].y) / 2, t = num(l[i].distanceTo(l[i + 1]))
        tag(x, y, t)
      }
      for (const q of p) add('circle', { cx: q.x, cy: q.y, r: 4, class: 'mdot' })
    }
    const drawGizmo = () => {
      const g = gizmo.current
      if (!g) return
      const { right, up } = v.controls.basis(), f = v.controls.dir()
      const zup = v.b?.model.up === 'z'
      const ax = [['X', new Vector3(1, 0, 0), 'x'], ['Y', zup ? new Vector3(0, 0, -1) : new Vector3(0, 1, 0), 'y'], ['Z', zup ? new Vector3(0, 1, 0) : new Vector3(0, 0, 1), 'z']] as const
      const items = ax.flatMap(([n, d, c]) => [1, -1].map((sg) => ({ n: sg > 0 ? n : '', c, x: d.dot(right) * sg * 27, y: -d.dot(up) * sg * 27, z: d.dot(f) * sg, sg, d }))).sort((a, b) => a.z - b.z)
      g.innerHTML = items.map((i) => `${i.sg > 0 ? `<line x1="0" y1="0" x2="${i.x}" y2="${i.y}" class="g${i.c}"/>` : ''}<circle data-a="${i.c}${i.sg}" cx="${i.x}" cy="${i.y}" r="${i.sg > 0 ? 9 : 6}" class="g${i.c} ${i.sg > 0 ? 'pos' : 'neg'}"/>${i.n ? `<text x="${i.x}" y="${i.y + 3.6}">${i.n}</text>` : ''}`).join('')
    }
    v.invalidate()
  }, [])

  useEffect(() => { points.value = [] }, [st.file.value])
  // Cursor: exact distance while comparing, and clicks for the measuring tool.
  useEffect(() => {
    // The stage under this layer gets the pointer; this layer only holds labels.
    const el = box.current!, v = st.viewer, stage = v.controls.dom
    let busy = false
    /** Says how far the surface at this place is from the other version. */
    const tell = (x: number, y: number) => {
      const h = v.hit(x, y), d = h && st.tool.peek() === 'none' ? st.measureAt(h.local, h.model) : null
      if (!h || d === null) { hover.value = null; return }
      const r = el.getBoundingClientRect()
      const onNew = h.model.key === st.model.peek()?.key, tol = st.settings.peek().tol
      const same = Math.abs(d) <= tol, grow = onNew ? d > 0 : d < 0
      const side = d > 0 ? 'outside' : 'inside'
      hover.value = { x: x - r.left, y: y - r.top, text: same ? 'Unchanged' : `${num(Math.abs(d))} ${side} the ${onNew ? 'old' : 'new'} surface`, tone: same ? '' : grow ? 'add' : 'del' }
    }
    const move = (e: PointerEvent) => {
      // A finger has no place to rest above the glass: a tap asks instead, and turning the view ends it.
      if (e.pointerType === 'touch') { if (v.controls.dragging) hover.value = null; return }
      if (busy || v.controls.dragging || e.buttons) { hover.value = null; return }
      if (!st.comparing.peek() && st.tool.peek() === 'none') { hover.value = null; return }
      busy = true
      requestAnimationFrame(() => { busy = false; tell(e.clientX, e.clientY) })
    }
    const leave = (e: PointerEvent) => { if (e.pointerType !== 'touch') hover.value = null }
    stage.addEventListener('pointermove', move); stage.addEventListener('pointerleave', leave)
    v.controls.onClick = (e) => {
      if (st.tool.peek() !== 'measure') { if (e.pointerType === 'touch' && st.comparing.peek()) tell(e.clientX, e.clientY); return }
      const h = v.hit(e.clientX, e.clientY)
      if (!h) return
      let p = h.point
      // Snap to a corner of the triangle under the cursor when it is close on screen.
      const t = h.model.topo
      const r = v.canvas.getBoundingClientRect()
      if (t && !e.altKey) {
        let best = e.pointerType === 'touch' ? TOUCH_SNAP : MOUSE_SNAP
        for (let k = 0; k < 3; k++) {
          const c = t.idx[h.face * 3 + k] * 3
          const w = new Vector3(t.pos[c], t.pos[c + 1], t.pos[c + 2]).applyMatrix4(v.root.matrixWorld), q = v.project(w)
          const d = Math.hypot(q.x - (e.clientX - r.left), q.y - (e.clientY - r.top))
          if (d < best) { best = d; p = w }
        }
      }
      points.value = [...points.value, p]
      v.onFrame()
    }
    return () => { stage.removeEventListener('pointermove', move); stage.removeEventListener('pointerleave', leave) }
  }, [])

  useEffect(() => { st.viewer.onFrame() }, [st.regs.value, st.picked.value, s.pins, points.value])

  const look = (e: MouseEvent) => {
    const a = (e.target as Element).getAttribute('data-a')
    if (!a) return
    const zup = st.viewer.b?.model.up === 'z'
    const v: Record<string, [number, number]> = zup
      ? { x1: [Math.PI / 2, 0], 'x-1': [-Math.PI / 2, 0], y1: [Math.PI, 0], 'y-1': [0, 0], z1: [0, 1.6], 'z-1': [0, -1.6] }
      : { x1: [Math.PI / 2, 0], 'x-1': [-Math.PI / 2, 0], y1: [0, 1.6], 'y-1': [0, -1.6], z1: [0, 0], 'z-1': [Math.PI, 0] }
    st.viewer.controls.go({ az: v[a][0], el: v[a][1] })
  }
  const swipe = (e: PointerEvent) => {
    const r = box.current!.getBoundingClientRect()
    splitPos.value = Math.max(0.02, Math.min(0.98, (e.clientX - r.left) / r.width))
    st.viewer.split = splitPos.value
    st.viewer.invalidate()
  }
  const live = { onPointerDown: (e: PointerEvent) => { (e.currentTarget as Element).setPointerCapture(e.pointerId) }, onPointerMove: (e: PointerEvent) => { if (e.buttons) swipe(e) } }
  const pinsOn = cmp && (s.pins || s.tinyPins) && !st.holdOld.value && s.mode !== 'blink'
  const list = pinsOn ? st.regs.value.slice(0, 60) : []
  pins.current.length = list.length
  return (
    <div class="overlay" ref={box}>
      {list.map((r, i) => (
        <button key={i} ref={(e) => { pins.current[i] = e }} class={`pin ${r.kind} ${i === st.picked.value ? 'on' : ''}`} title={`${kindName(r)}, up to ${num(r.maxDev)}`} onClick={() => st.goRegion(i)}><i /><b>{i + 1}</b></button>
      ))}
      <svg class="measure" ref={svg} />
      {cmp && s.mode === 'swipe' && !st.holdOld.value && <>
        <div class="swipe" style={{ left: `${splitPos.value * 100}%` }} {...live}><i /></div>
        <span class="sidetag old" style={{ right: `calc(${100 - splitPos.value * 100}% + 14px)` }}>Old</span><span class="sidetag new" style={{ left: `calc(${splitPos.value * 100}% + 14px)` }}>New</span></>}
      {cmp && s.mode === 'side' && !st.holdOld.value && <><div class={`halves ${st.viewer.stacked ? 'stacked' : ''}`} /><span class="sidetag old side">Old</span><span class="sidetag new side">New</span></>}
      {st.holdOld.value && <span class="sidetag old" style={{ left: '50%', transform: 'translateX(-50%)' }}>Showing the old version</span>}
      {hover.value && <div class={`readout ${hover.value.tone}`} style={besidePointer(hover.value.x, hover.value.y)}>{hover.value.text}</div>}
      <svg class="gizmo" viewBox="-40 -40 80 80" ref={gizmo} onClick={look} role="img" aria-label="View direction. Click an axis to look along it." />
    </div>
  )
}
