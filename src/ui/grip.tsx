// The edges of the side panels, which can be dragged to make them wider or narrower.
import { useRef } from 'preact/hooks'
import { effect, signal } from '@preact/signals'
import { dragPanel, fitPanels, WIDTHS, type Panel, type Widths } from './place'

const KEY_STEP = 16
const NAMES: Record<Panel, string> = { tree: 'the repository panel', view: 'the view settings', history: 'the history panel' }

const chosen = signal<Widths>((() => { try { return { ...WIDTHS, ...JSON.parse(localStorage.getItem('widths') ?? '{}') } } catch { return WIDTHS } })())
effect(() => { try { localStorage.setItem('widths', JSON.stringify(chosen.value)) } catch { /* fine */ } })
const room = signal(innerWidth)
addEventListener('resize', () => { room.value = innerWidth })

/** The style that gives the open panels their widths. */
export const panelWidths = (open: Panel[]) => {
  const w = fitPanels(chosen.value, open, room.value)
  return { '--tree': `${w.tree}px`, '--view': `${w.view}px`, '--history': `${w.history}px` }
}

export function Grip({ panel, open }: { panel: Panel; open: Panel[] }) {
  const from = useRef<{ x: number; width: number } | null>(null)
  const now = fitPanels(chosen.value, open, room.value)
  // The repository is on the left, so it grows to the right; the others grow to the left.
  const way = panel === 'tree' ? 1 : -1
  const resize = (to: number) => { chosen.value = dragPanel(now, open, room.value, panel, to) }
  const drop = () => { from.current = null }
  return (
    <div class={`grip ${panel}`} role="separator" aria-orientation="vertical" aria-label={`Width of ${NAMES[panel]}`} aria-valuenow={Math.round(now[panel])} tabIndex={0} title="Drag to resize, double-click to reset"
      // Dragging must not take the keyboard from the picture.
      onMouseDown={(e) => e.preventDefault()}
      onPointerDown={(e) => { if (e.button) return; e.currentTarget.setPointerCapture(e.pointerId); from.current = { x: e.clientX, width: now[panel] } }}
      onPointerMove={(e) => { if (from.current) resize(from.current.width + way * (e.clientX - from.current.x)) }}
      onPointerUp={drop} onPointerCancel={drop} onDblClick={() => resize(WIDTHS[panel])}
      onKeyDown={(e) => {
        const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
        // The picture's own arrow keys would open another model.
        if (d) { e.preventDefault(); e.stopPropagation(); resize(now[panel] + way * d * KEY_STEP) }
      }} />
  )
}
