import { expect, it } from 'vitest'
import { withFirst } from '../src/shelf'

const list = [{ name: 'ann/cups', ref: 'main', path: 'cup.stl' }, { name: 'ann/jugs', ref: 'main' }]
it('puts the repository that is open first, once', () => {
  expect(withFirst(list, { name: 'Ann/Jugs', ref: 'dev', path: 'jug.stl' })).toEqual([{ name: 'Ann/Jugs', ref: 'dev', path: 'jug.stl' }, list[0]])
})
it('remembers the last model of a branch, but not on another branch', () => {
  expect(withFirst(list, { name: 'ann/cups', ref: 'main' })[0]).toEqual(list[0])
  expect(withFirst(list, { name: 'ann/cups', ref: 'dev' })[0]).toEqual({ name: 'ann/cups', ref: 'dev' })
})
