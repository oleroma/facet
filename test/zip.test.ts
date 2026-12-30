import { beforeEach, expect, it, vi } from 'vitest'
import { crc32, deflateRawSync } from 'node:zlib'

const host = vi.hoisted(() => ({ part: vi.fn(), download: vi.fn(async () => {}), stopDownload: vi.fn(), onDownload: vi.fn(() => () => {}) }))
vi.mock('../src/host', () => ({ host }))
import { listZip, readEntry, type Reader } from '../src/zip'
import * as ar from '../src/archive'
import { files, repoOf } from '../src/files'

const text = (d: Uint8Array) => new TextDecoder().decode(d)
/** A zip of these files, as programs write it. `wide` puts the numbers in the zip64 fields. */
function zip(list: Record<string, string>, { wide = false, flags = 0, comment = '' } = {}): Buffer {
  const u16 = (...n: number[]) => { const b = Buffer.alloc(n.length * 2); n.forEach((x, i) => b.writeUInt16LE(x, i * 2)); return b }
  const u32 = (...n: number[]) => { const b = Buffer.alloc(n.length * 4); n.forEach((x, i) => b.writeUInt32LE(x >>> 0, i * 4)); return b }
  const u64 = (...n: number[]) => { const b = Buffer.alloc(n.length * 8); n.forEach((x, i) => b.writeBigUInt64LE(BigInt(x), i * 8)); return b }
  const local: Buffer[] = [], central: Buffer[] = []
  let at = 0
  for (const [name, body] of Object.entries(list)) {
    const raw = Buffer.from(body), packed = deflateRawSync(raw), method = packed.length < raw.length ? 8 : 0, data = method ? packed : raw, n = Buffer.from(name)
    const head = Buffer.concat([u32(0x04034b50), u16(20, flags, method, 0, 0), u32(crc32(raw), data.length, raw.length), u16(n.length, 3), n, Buffer.from('xyz'), data])
    const extra = wide ? Buffer.concat([u16(1, 24), u64(raw.length, data.length, at)]) : Buffer.alloc(0)
    central.push(Buffer.concat([u32(0x02014b50), u16(20, 20, flags, method, 0, 0), u32(crc32(raw), ...(wide ? [-1, -1] : [data.length, raw.length])), u16(n.length, extra.length, 0, 0, 0), u32(0, wide ? -1 : at), n, extra]))
    local.push(head); at += head.length
  }
  const dir = Buffer.concat(central), count = central.length
  const end64 = wide ? Buffer.concat([u32(0x06064b50), u64(44), u16(45, 45), u32(0, 0), u64(count, count, dir.length, at), u32(0x07064b50, 0), u64(at + dir.length), u32(1)]) : Buffer.alloc(0)
  return Buffer.concat([...local, dir, end64, u32(0x06054b50), u16(0, 0, wide ? 0xffff : count, wide ? 0xffff : count), u32(wide ? -1 : dir.length, wide ? -1 : at), u16(comment.length), Buffer.from(comment)])
}
const reader = (d: Buffer): Reader => async (start, length) => { const from = start < 0 ? Math.max(0, d.length + start) : start; return { data: new Uint8Array(d.subarray(from, from + length)), size: d.length } }
const long = 'solid '.repeat(500)

it.each([{}, { wide: true }, { comment: 'made by CI' }])('reads packed and plain files %o', async (how) => {
  const r = reader(zip({ 'a/long.stl': long, 'a\\b\\é.stl': 'x', 'empty/': '' }, how)), l = await listZip(r)
  expect(l.map((e) => e.path)).toEqual(['a/long.stl', 'a/b/é.stl'])
  expect(text(await readEntry(r, l[0]))).toBe(long)
  expect(text(await readEntry(r, l[1]))).toBe('x')
})
it('says what is wrong with a zip it cannot read', async () => {
  await expect(listZip(reader(Buffer.from('solid cube')))).rejects.toThrow('not a zip')
  const cut = zip({ 'a.stl': long }), r = reader(zip({ 'a.stl': long }, { flags: 1 }))
  await expect(listZip(reader(cut.subarray(20)))).rejects.toThrow('damaged')
  await expect(readEntry(r, (await listZip(r))[0])).rejects.toThrow('password')
})
it('never unpacks more than a file says it holds', async () => {
  const r = reader(zip({ 'a.stl': long })), [e] = await listZip(r)
  await expect(readEntry(r, { ...e, size: 100 })).rejects.toThrow('damaged')
  await expect(readEntry(r, { ...e, size: e.size + 1 })).rejects.toThrow('damaged')
})

beforeEach(() => { host.part.mockReset(); host.download.mockClear() })
it('opens models in a zip like files', async () => {
  const d = zip({ 'top.stl': 'one', 'case/shell.obj': 'two', 'case/shell.mtl': 'three', 'readme.md': '-', '__MACOSX/case/._shell.obj': '-' })
  host.part.mockImplementation((_s, start, length) => reader(d)(start, length))
  const zipFile = ar.onDisk('D:\\my files\\v2#1.zip')
  expect(await ar.openArchive(zipFile)).toEqual(['case/shell.obj', 'top.stl'])
  const root = ar.rootOf(zipFile.source), address = `${root}/case/shell.obj`
  expect(ar.zipPlace(address)).toEqual({ source: 'D:\\my files\\v2#1.zip', path: 'case/shell.obj' })
  const read = await files.read(address, true)
  expect([text(read.data), read.size]).toEqual(['two', 3])
  expect(text(await files.readSibling(address, 'SHELL.mtl'))).toBe('three')
  await expect(files.readSibling(address, '../../x')).rejects.toThrow()
  expect(text(await files.blob(root, read.id!))).toBe('two')
  expect(await files.folder(address)).toEqual([address])
  expect((await files.history(address)).repo).toMatchObject({ ok: false, reason: 'zip' })
  expect(ar.labelOf(address)).toBe('v2#1.zip')
  expect(repoOf(address)).toBeNull()
  expect(host.download).not.toHaveBeenCalled()
})
it('downloads what is on GitHub once, and takes a model on its own as a zip of one', async () => {
  host.part.mockImplementation((_s, start, length) => reader(Buffer.from('solid'))(start, length))
  const asset = { source: ar.releaseFile('ann/cups', 5), file: 'cup.stl', size: 5, label: 'v1' }
  expect(await Promise.all([ar.openArchive(asset), ar.openArchive(asset)])).toEqual([['cup.stl'], ['cup.stl']])
  expect(host.download.mock.calls).toEqual([['/repos/ann/cups/releases/assets/5']])
  const address = `${ar.rootOf(asset.source)}/cup.stl`
  expect(text((await files.read(address, true)).data)).toBe('solid')
  expect(ar.labelOf(address)).toBe('v1')
  expect(repoOf(address)).toBe('ann/cups')
})
it('can try a failed download again', async () => {
  host.download.mockRejectedValueOnce(new Error('offline'))
  host.part.mockImplementation((_s, start, length) => reader(zip({ 'a.stl': 'x' }))(start, length))
  const build = { source: ar.buildFile('ann/cups', 9), file: 'models.zip', size: 5, label: '#3' }
  await expect(ar.openArchive(build)).rejects.toThrow('offline')
  await vi.waitFor(() => expect(ar.opened.value[build.source]).toEqual({ state: 'failed', error: 'offline' }))
  expect(await ar.openArchive(build)).toEqual(['a.stl'])
})
