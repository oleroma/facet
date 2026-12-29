import { expect, test } from 'vitest'
import { besidePointer, dragPanel, fitPanels, WIDTHS } from '../src/ui/place'

test('the readout sits beside the pointer, with units the browser accepts', () => {
  expect(besidePointer(100, 40.5)).toEqual({ left: '116px', top: '58.5px' })
})

test('panels keep the chosen widths while the picture has room', () => {
  expect(fitPanels({ ...WIDTHS, tree: 400 }, ['tree', 'history'], 1400)).toEqual({ ...WIDTHS, tree: 400 })
})
test('panels give way in a narrow window, but stay readable', () => {
  const w = fitPanels({ tree: 600, view: 272, history: 600 }, ['tree', 'history'], 1000)
  expect(w.tree + w.history).toBeCloseTo(680)
  expect(fitPanels({ tree: 600, view: 272, history: 600 }, ['tree', 'history'], 500)).toMatchObject({ tree: 200, history: 250 })
})
test('a dragged panel stops where the picture would get too little, and leaves the others alone', () => {
  expect(dragPanel(WIDTHS, ['tree', 'history'], 1200, 'tree', 2000)).toEqual({ ...WIDTHS, tree: 1200 - 320 - WIDTHS.history })
  expect(dragPanel(WIDTHS, ['tree', 'history'], 1200, 'tree', 5).tree).toBe(200)
})
