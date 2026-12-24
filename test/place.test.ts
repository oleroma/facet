import { expect, test } from 'vitest'
import { besidePointer } from '../src/ui/place'

test('the readout sits beside the pointer, with units the browser accepts', () => {
  expect(besidePointer(100, 40.5)).toEqual({ left: '116px', top: '58.5px' })
})
