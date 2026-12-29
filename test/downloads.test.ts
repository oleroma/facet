import { afterEach, beforeEach, expect, it } from 'vitest'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
// @ts-ignore: plain CommonJS module of the main process
import keep from '../electron/downloads.cjs'

let folder = ''
beforeEach(() => { folder = fs.mkdtempSync(path.join(os.tmpdir(), 'facet-')) })
afterEach(() => fs.rmSync(folder, { recursive: true, force: true }))
const asset = (id: number) => `/repos/ann/cups/releases/assets/${id}`
const make = (fetch: (p: string, s: AbortSignal) => Promise<Response>, room = 100) => keep({ folder, fetch, tell: () => {}, room })
const text = (d: Uint8Array) => new TextDecoder().decode(d)

it('downloads a file once and reads parts of it', async () => {
  let asked = 0
  const d = make(async () => { asked++; return new Response('12345678') })
  await Promise.all([d.get(asset(1)), d.get(asset(1))]); await d.get(asset(1))
  expect(asked).toBe(1)
  const file = d.fileOf(`github:${asset(1)}`)
  expect(await d.part(file, -2, 9)).toMatchObject({ size: 8 })
  expect(text((await d.part(file, -2, 9)).data)).toBe('78')
  expect(text((await d.part(file, 2, 3)).data)).toBe('345')
  expect((await d.part(file, 20, 3)).data.length).toBe(0)
})
it('takes only release files and builds', () => {
  const d = make(async () => new Response(''))
  for (const p of ['/user', `${asset(1)}/../../x`, 'https://example.com/']) expect(() => d.get(p)).toThrow('Bad address')
  expect(d.fileOf('C:\\a.zip')).toBeNull()
})
it('leaves nothing behind when a download stops or fails', async () => {
  const endless = make(async () => new Response(new ReadableStream({ pull: (c) => { c.enqueue(new Uint8Array(9)); return new Promise((ok) => setTimeout(ok, 5)) } })))
  const run = endless.get(asset(1))
  setTimeout(() => endless.stop(asset(1)), 40)
  await expect(run).rejects.toThrow('Stopped')
  await expect(make(async () => { throw new Error('410 gone') }).get(asset(2))).rejects.toThrow('410')
  expect(fs.readdirSync(folder)).toEqual([])
})
it('drops the download that was used longest ago when there is no room', async () => {
  const d = make(async () => new Response('12345678'), 16)
  for (const id of [1, 2]) { await d.get(asset(id)); fs.utimesSync(path.join(folder, `release-${id}`), id, id) }
  await d.get(asset(3))
  expect(fs.readdirSync(folder).sort()).toEqual(['release-2', 'release-3'])
})
