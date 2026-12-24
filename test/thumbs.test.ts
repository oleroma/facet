import { beforeEach, expect, it, vi } from 'vitest'

const state = vi.hoisted(() => {
  // The page's own things that the queue touches.
  Object.assign(globalThis, { window: globalThis })
  return { cache: new Map<string, Uint8Array>(), histories: {} as Record<string, any[]>, drawn: [] as string[], fail: '' }
})
vi.mock('../src/host', () => ({
  host: {
    platform: 'linux',
    history: async (f: string) => ({ repo: { ok: true, root: '/r' }, revisions: state.histories[f] ?? [], dirty: false }),
    blob: async (_r: string, sha: string) => new TextEncoder().encode(sha),
    cacheGet: async (k: string) => state.cache.get(k) ?? null,
    cachePut: async (k: string, d: Uint8Array) => { state.cache.set(k, d) },
    cacheHas: async (l: string[]) => l.map((k) => state.cache.has(k)),
  },
}))
vi.mock('../src/workers/painter?worker', () => ({ default: class { postMessage() {} terminate() {} } }))
vi.mock('../src/workers/thumbs?worker', () => ({
  default: class {
    onmessage: any
    terminate() {}
    postMessage(m: any) {
      if (m.painter) return
      state.drawn.push(`${m.now.key}<${m.old?.key ?? ''}`)
      const facts = { add: 1, del: 0, moved: 0, places: 1, kind: 'changed' }
      setTimeout(() => this.onmessage({ data: state.fail === m.now.key ? { id: m.id, err: 'broken' } : { id: m.id, facts, picture: new TextEncoder().encode(m.now.key).buffer } }), 1)
    }
  },
}))
import { advance, clearThumbs, pack, prepareRepo, stopAdvance, thumbs, unpack, wantThumb } from '../src/thumbs'

const rev = (n: string, size = 10) => ({ hash: `c${n}`, blob: `blob${n}`, path: `${n}.stl`, size }) as any
beforeEach(() => { state.cache.clear(); state.drawn.length = 0; state.fail = ''; state.histories = {}; clearThumbs() })
const until = (f: () => boolean) => vi.waitFor(() => { if (!f()) throw new Error('not yet') }, { timeout: 3000, interval: 5 })

it('keeps a picture and its facts in one file', () => {
  const facts = { add: 1, del: 2, moved: 3, places: 4, kind: 'changed' as const }, d = pack(facts, new Uint8Array([9, 8, 7]).buffer)
  // Files read from disk can start in the middle of a bigger buffer.
  const inside = new Uint8Array([0, 0, 0, ...d]).subarray(3)
  expect(unpack(inside).facts).toEqual(facts); expect([...unpack(inside).picture]).toEqual([9, 8, 7])
})
it('draws a version once, and takes it from the cache after that', async () => {
  wantThumb('/r', rev('2'), rev('1'), false); wantThumb('/r', rev('2'), rev('1'), false)
  await until(() => !!thumbs.value.c2?.url)
  clearThumbs()
  expect(thumbs.value).toEqual({})
  wantThumb('/r', rev('2'), rev('1'), false)
  await until(() => !!thumbs.value.c2?.url)
  expect(state.drawn).toEqual(['blob2<blob1'])
})
it('says why a version has no picture', async () => {
  state.fail = 'blob3'
  wantThumb('/r', rev('3'), undefined, false); wantThumb('/r', rev('4', 1e9), undefined, false)
  await until(() => !!thumbs.value.c3 && !!thumbs.value.c4)
  expect(thumbs.value.c3).toEqual({ note: 'broken' }); expect(thumbs.value.c4.note).toMatch('Large')
})
it('draws every version of a repository in advance, except those it has', async () => {
  const a = Array.from({ length: 40 }, (_, i) => rev(`a${40 - i}`)), b = [rev('b2'), rev('b1'), rev('huge', 1e9)]
  state.histories = { '/r/a.stl': a, '/r/x/b.stl': b }
  state.fail = 'bloba7'
  await prepareRepo('/r', ['a.stl', 'x/b.stl', 'new.stl'], false)
  expect(advance.value).toMatchObject({ state: 'done', models: 3, done: 43, total: 43, left: 2 })
  expect(state.cache.size).toBe(41)
  const before = state.drawn.length
  state.fail = ''
  await prepareRepo('/r', ['a.stl', 'x/b.stl', 'new.stl'], false)
  expect(state.drawn.slice(before)).toEqual(['bloba7<bloba6'])
})
it('stops, goes on where it was, and lets the open model go first', async () => {
  state.histories = { '/r/a.stl': Array.from({ length: 60 }, (_, i) => rev(`s${60 - i}`)) }
  prepareRepo('/r', ['a.stl'], false)
  await until(() => state.drawn.length > 5)
  wantThumb('/r', rev('open'), undefined, false)
  await until(() => !!thumbs.value.copen)
  expect(state.drawn.length).toBeLessThan(30)
  stopAdvance()
  expect(advance.value?.state).toBe('stopped')
  await new Promise((ok) => setTimeout(ok, 30))
  const at = state.drawn.length
  await new Promise((ok) => setTimeout(ok, 30))
  expect(state.drawn.length).toBe(at)
  await prepareRepo('/r', ['a.stl'], false)
  expect(advance.value).toMatchObject({ state: 'done', done: 60, left: 0 })
  expect(new Set(state.drawn).size).toBe(state.drawn.length)
})
