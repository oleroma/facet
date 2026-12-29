import { expect, it, vi } from 'vitest'

vi.mock('../src/host', () => ({ host: {} }))
import { addressIn, findModels, folderTree, holdsPath, matchIn, modelsIn, repoName } from '../src/tree'

it('sorts folders and models by name, numbers in counting order', () => {
  const t = folderTree(['b/part10.stl', 'b/part2.stl', 'a/x.obj', 'top.glb', 'Base.stl'])
  expect(t.models).toEqual(['Base.stl', 'top.glb'])
  expect(t.folders.map((f) => f.name)).toEqual(['a', 'b'])
  expect(t.folders[1].models).toEqual(['b/part2.stl', 'b/part10.stl'])
})
it('puts a folder that only holds one folder on the same row as it', () => {
  const t = folderTree(['hw/case/left/a.stl', 'hw/case/right/b.stl', 'one/two/c.stl', 'one/d.stl'])
  expect(t.folders.map((f) => [f.name, f.path])).toEqual([['hw/case', 'hw/case'], ['one', 'one']])
  expect(t.folders[0].folders.map((f) => f.name)).toEqual(['left', 'right'])
  expect(t.folders[1].folders[0].models).toEqual(['one/two/c.stl'])
})
it('is empty without models', () => expect(folderTree([])).toEqual({ name: '', path: '', folders: [], models: [] }))
it('knows what is inside a folder', () => {
  expect(holdsPath('hw/case', 'hw/case/left/a.stl')).toBe(true)
  expect(holdsPath('hw/case', 'hw/case-old/a.stl')).toBe(false)
})
it('addresses models on Windows, on Android and on GitHub', () => {
  expect(addressIn('D:\\dev\\grip', 'hw/a b.stl')).toBe('D:\\dev\\grip\\hw\\a b.stl')
  expect(addressIn('D:\\', 'a.stl')).toBe('D:\\a.stl')
  expect(addressIn('/storage/emulated/0/grip', 'hw/a.stl')).toBe('/storage/emulated/0/grip/hw/a.stl')
  expect(addressIn('github://olex/grip/feature%2Fx', 'hw/a.stl')).toBe('github://olex/grip/feature%2Fx/hw/a.stl')
  expect([repoName('D:\\dev\\grip'), repoName('/storage/grip'), repoName('github://olex/grip/main')]).toEqual(['grip', 'grip', 'grip'])
})
it('finds models by words of their file and folder names', () => {
  const paths = ['hw/Case/left.stl', 'hw/case/right.stl', 'hw/lid.obj']
  expect(findModels(paths, 'case')).toEqual(paths.slice(0, 2))
  expect(findModels(paths, 'RIGHT hw')).toEqual(['hw/case/right.stl'])
  expect(findModels(paths, 'case\\ri')).toEqual(['hw/case/right.stl'])
  expect(findModels(paths, '.obj')).toEqual(['hw/lid.obj'])
  expect(findModels(paths, 'case lid')).toEqual([])
})
it('lists models in the order they are shown, folders first', () => {
  expect(modelsIn(folderTree(['top.stl', 'b/2.stl', 'a/c/1.stl', 'a/z.stl']))).toEqual(['a/c/1.stl', 'a/z.stl', 'b/2.stl', 'top.stl'])
})
it('finds the open model in a zip by its name, then by its folders', () => {
  expect(matchIn(['stl/Bracket.STL', 'stl/lid.stl'], 'hw/bracket.stl')).toMatchObject({ sure: 'stl/Bracket.STL' })
  expect(matchIn(['out/left/a.stl', 'out/right/a.stl'], 'hw/right/a.stl').sure).toBe('out/right/a.stl')
  expect(matchIn(['x/a.stl', 'y/a.stl', 'b.stl'], 'hw/a.stl')).toEqual({ sure: null, close: ['x/a.stl', 'y/a.stl'] })
})
it('suggests models with a similar name, the same format first', () => {
  expect(matchIn(['bracket.obj', 'bracket-v1.stl', 'lid.stl'], 'bracket-v2.stl')).toEqual({ sure: null, close: ['bracket-v1.stl', 'bracket.obj'] })
  expect(matchIn(['lid.stl'], 'bracket.stl')).toEqual({ sure: null, close: [] })
})
