// Files of releases and builds, downloaded from GitHub once and kept until newer ones need the room.
const path = require('node:path')
const fsp = require('node:fs/promises')
const { createWriteStream } = require('node:fs')
const { Readable } = require('node:stream')
const { pipeline } = require('node:stream/promises')

/** What all kept downloads together may take. */
const ROOM = 2 * 1024 ** 3
/** How often progress is told, in ms. */
const TELL_EVERY = 100
const SOURCE = 'github:'
const RELEASE = /^\/repos\/[\w.-]+\/[\w.-]+\/releases\/assets\/(\d+)$/
const BUILD = /^\/repos\/[\w.-]+\/[\w.-]+\/actions\/artifacts\/(\d+)\/zip$/

/** `fetch(path, signal)` answers with the file at that path of GitHub's API; `tell(path, got)` hears how much of it is here. */
module.exports = function downloads({ folder, fetch, tell, room = ROOM }) {
  const running = new Map()

  function place(p) {
    const release = RELEASE.exec(p), build = BUILD.exec(p)
    if (!release && !build) throw new Error('Bad address')
    return path.join(folder, release ? `release-${release[1]}` : `build-${build[1]}`)
  }

  async function load(p, file, signal) {
    const now = new Date()
    if (await fsp.utimes(file, now, now).then(() => true, () => false)) return
    await fsp.mkdir(folder, { recursive: true })
    const aside = `${file}.${process.pid}.part`
    try {
      const r = await fetch(p, signal)
      let got = 0, told = 0
      const count = async function* (parts) {
        for await (const x of parts) {
          got += x.length
          if (Date.now() - told > TELL_EVERY) { told = Date.now(); tell(p, got) }
          yield x
        }
      }
      await pipeline(Readable.fromWeb(r.body), count, createWriteStream(aside), { signal })
      await fsp.rename(aside, file)
    } catch (e) {
      await fsp.rm(aside, { force: true })
      throw signal.aborted ? new Error('Stopped') : e
    }
    await tidy(file)
  }

  /** Removes the downloads that were used longest ago, until the rest fits. */
  async function tidy(last) {
    const names = (await fsp.readdir(folder)).filter((n) => !n.endsWith('.part'))
    const all = await Promise.all(names.map(async (n) => { const f = path.join(folder, n), s = await fsp.stat(f); return { f, size: s.size, used: s.mtimeMs } }))
    let total = all.reduce((n, x) => n + x.size, 0)
    for (const x of all.sort((a, b) => a.used - b.used)) {
      if (total <= room) return
      if (x.f === last) continue
      await fsp.rm(x.f, { force: true })
      total -= x.size
    }
  }

  return {
    get(p) {
      const file = place(p)
      if (!running.has(p)) {
        const stop = new AbortController()
        running.set(p, { stop, done: load(p, file, stop.signal).finally(() => running.delete(p)) })
      }
      return running.get(p).done
    },
    stop(p) { running.get(p)?.stop.abort() },
    /** Where a download is, by its source, or null for any other file. */
    fileOf: (source) => (source.startsWith(SOURCE) ? place(source.slice(SOURCE.length)) : null),
    /** `length` bytes from `start`, which counts from the end when it is negative. */
    async part(file, start, length) {
      const f = await fsp.open(file).catch(() => { throw new Error(`${path.basename(file)} is not there any more`) })
      try {
        const { size } = await f.stat()
        const from = Math.min(size, start < 0 ? Math.max(0, size + start) : start), data = new Uint8Array(Math.max(0, Math.min(length, size - from)))
        let at = 0
        while (at < data.length) {
          const { bytesRead } = await f.read(data, at, data.length - at, from + at)
          if (!bytesRead) throw new Error(`${path.basename(file)} ended too early`)
          at += bytesRead
        }
        return { data, size }
      } finally { await f.close() }
    },
  }
}
