// Where labels go on the screen.

/** How far right of and below the pointer a readout sits, in pixels, so neither covers the other. */
const RIGHT = 16, BELOW = 18

/** The style that puts a readout beside the pointer. Preact 11 sets plain numbers without a unit, which browsers ignore. */
export const besidePointer = (x: number, y: number) => ({ left: `${x + RIGHT}px`, top: `${y + BELOW}px` })

export type Panel = 'tree' | 'view' | 'history'
export type Widths = Record<Panel, number>
/** How wide the side panels are until they are dragged, in pixels, and the least they stay readable at. */
export const WIDTHS: Widths = { tree: 272, view: 272, history: 316 }
const LEAST: Widths = { tree: 200, view: 230, history: 250 }
/** What the panels leave to the picture. */
const PICTURE = 320

/** The widths of the open panels in a window this wide: as chosen, or narrower where the picture would get too little. */
export function fitPanels(chosen: Widths, open: Panel[], room: number): Widths {
  const wide = { ...chosen }
  for (const k of open) wide[k] = Math.max(LEAST[k], chosen[k])
  const over = open.reduce((n, k) => n + wide[k], PICTURE - room)
  const spare = open.reduce((n, k) => n + wide[k] - LEAST[k], 0)
  if (over <= 0 || !spare) return wide
  // Each gives up the same share of what it has to spare.
  const share = Math.min(1, over / spare)
  for (const k of open) wide[k] -= (wide[k] - LEAST[k]) * share
  return wide
}

/** The widths after one panel is dragged to `to`. The others keep theirs, so it stops where the picture has the least it needs. */
export function dragPanel(now: Widths, open: Panel[], room: number, panel: Panel, to: number): Widths {
  const most = room - PICTURE - open.reduce((n, k) => (k === panel ? n : n + now[k]), 0)
  return { ...now, [panel]: Math.round(Math.max(LEAST[panel], Math.min(most, to))) }
}
