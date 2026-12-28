import type { ComponentChildren, RefObject } from 'preact'
import { useRef } from 'preact/hooks'
import { Search } from 'lucide-preact'

/** Lengths come from the file, which has no unit, so none is shown. */
export function num(v: number, ref = Math.abs(v)): string {
  const a = Math.abs(ref)
  if (!v) return '0'
  if (a >= 1e6 || a < 1e-4) return v.toExponential(2)
  return v.toLocaleString('en-US', { maximumFractionDigits: a >= 1000 ? 0 : a >= 100 ? 1 : a >= 10 ? 2 : a >= 0.1 ? 3 : 5 })
}
export const int = (v: number) => v.toLocaleString('en-US')
export const bytes = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1048576).toFixed(1)} MB`)
export function ago(iso: string): string {
  const s = (Date.now() - new Date(iso).getTime()) / 1000
  for (const [n, w] of [[31536000, 'year'], [2592000, 'month'], [604800, 'week'], [86400, 'day'], [3600, 'hour'], [60, 'minute']] as const) if (s >= n) { const k = Math.floor(s / n); return `${k} ${w}${k > 1 ? 's' : ''} ago` }
  return 'just now'
}

export function Slider(p: { label: string; value: number; min: number; max: number; step?: number; log?: boolean; show?: (v: number) => string; on: (v: number) => void; reset?: number }) {
  const lo = p.log ? Math.log(p.min) : p.min, hi = p.log ? Math.log(p.max) : p.max
  const v = p.log ? Math.log(Math.max(p.value, p.min)) : p.value
  const f = (v - lo) / (hi - lo || 1)
  return (
    <label class="slider" onDblClick={() => p.reset !== undefined && p.on(p.reset)}>
      <span>{p.label}</span><output>{(p.show ?? ((x) => num(x)))(p.value)}</output>
      <input type="range" aria-label={p.label} min={lo} max={hi} step={p.log ? (hi - lo) / 400 : p.step ?? (hi - lo) / 200} value={v} style={{ '--f': `${Math.max(0, Math.min(1, f)) * 100}%` }}
        onInput={(e) => { const x = +e.currentTarget.value; p.on(p.log ? Math.exp(x) : x) }} />
    </label>
  )
}
export function Toggle(p: { label: string; on: boolean; set: (v: boolean) => void; hint?: string }) {
  return <label class="toggle" title={p.hint}><span>{p.label}{p.hint && <small>{p.hint}</small>}</span><input type="checkbox" role="switch" checked={p.on} onChange={(e) => p.set(e.currentTarget.checked)} /><i /></label>
}
export function Seg<T extends string | number>(p: { label?: string; value: T; items: readonly (readonly [T, string])[]; on: (v: T) => void }) {
  return (
    <div class="field">{p.label && <span>{p.label}</span>}
      <div class="seg" role="radiogroup" aria-label={p.label}>{p.items.map(([v, t]) => <button role="radio" aria-checked={v === p.value} onClick={() => p.on(v)}>{t}</button>)}</div>
    </div>
  )
}
/** Like Seg, but any number of the choices can be on. */
export function Checks<T extends string>(p: { label: string; value: T[]; items: readonly (readonly [T, string])[]; on: (v: T[]) => void }) {
  const flip = (v: T) => p.on(p.value.includes(v) ? p.value.filter((x) => x !== v) : [...p.value, v])
  return (
    <div class="field"><span>{p.label}</span>
      <div class="seg" role="group" aria-label={p.label}>{p.items.map(([v, t]) => <button role="checkbox" aria-checked={p.value.includes(v)} onClick={() => flip(v)}>{t}</button>)}</div>
    </div>
  )
}
export const Find = (p: { value: string; on: (v: string) => void; hint: string; title?: string; go?: () => void; onKeyDown?: (e: KeyboardEvent) => void; field?: RefObject<HTMLInputElement | null> }) => (
  <form class="find" title={p.title} onSubmit={(e) => { e.preventDefault(); p.go?.() }}><Search size={15} /><input ref={p.field} type="search" aria-label={p.hint} placeholder={p.hint} spellcheck={false} value={p.value} onInput={(e) => p.on(e.currentTarget.value)} onKeyDown={p.onKeyDown} /></form>
)
export function Tip(p: { t: string; k?: string; on?: boolean; click: () => void; children: ComponentChildren; off?: boolean; side?: string }) {
  return <button class={`tool ${p.on ? 'on' : ''}`} aria-label={p.t} aria-pressed={p.on} disabled={p.off} onClick={p.click}>{p.children}<span class={`tip ${p.side ?? 'right'}`}>{p.t}{p.k && <kbd>{p.k}</kbd>}</span></button>
}
export function useDrag(on: (e: PointerEvent) => void) {
  const live = useRef(false)
  return {
    onPointerDown: (e: PointerEvent) => { (e.currentTarget as Element).setPointerCapture(e.pointerId); live.current = true; e.stopPropagation() },
    onPointerMove: (e: PointerEvent) => { if (live.current) on(e) },
    onPointerUp: () => { live.current = false },
  }
}
