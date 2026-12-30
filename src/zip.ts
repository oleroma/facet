// Reads zip files piece by piece, so that a big one never has to be in memory as a whole.

/** Reads `length` bytes from `start`, which counts from the end when it is negative, and tells the size of the whole file. */
export type Reader = (start: number, length: number) => Promise<{ data: Uint8Array; size: number }>

export interface Entry {
  /** With forward slashes, from the top of the zip. */
  path: string
  size: number
  packed: number
  /** Where its own header starts. */
  at: number
  method: number
  locked: boolean
  /** The checksum of its content. */
  crc: number
}

const END = 0x06054b50, END_64 = 0x06064b50, LOCATOR_64 = 0x07064b50, CENTRAL = 0x02014b50, LOCAL = 0x04034b50
const END_SIZE = 22, LOCATOR_64_SIZE = 20, END_64_SIZE = 56, CENTRAL_SIZE = 46, LOCAL_SIZE = 30
/** The end record can be followed by a comment this long. */
const COMMENT_MAX = 0xffff
/** Stands for a number that is kept in the zip64 fields instead. */
const IN_64 = 0xffffffff, IN_64_SHORT = 0xffff
const EXTRA_64 = 1
const STORED = 0, DEFLATED = 8
const LOCKED_FLAG = 1

const view = (d: Uint8Array) => new DataView(d.buffer, d.byteOffset, d.byteLength)
const broken = () => new Error('This zip is damaged or is not a zip')

/** Everything in the zip except folders. */
export async function listZip(read: Reader): Promise<Entry[]> {
  const tail = await read(-(END_SIZE + LOCATOR_64_SIZE + COMMENT_MAX), END_SIZE + LOCATOR_64_SIZE + COMMENT_MAX)
  const t = view(tail.data)
  let end = tail.data.length - END_SIZE
  while (end >= 0 && t.getUint32(end, true) !== END) end--
  if (end < 0) throw broken()
  let count = t.getUint16(end + 10, true), size = t.getUint32(end + 12, true), start = t.getUint32(end + 16, true)
  const locator = end - LOCATOR_64_SIZE
  if ((count === IN_64_SHORT || size === IN_64 || start === IN_64) && locator >= 0 && t.getUint32(locator, true) === LOCATOR_64) {
    const e = view((await read(Number(t.getBigUint64(locator + 8, true)), END_64_SIZE)).data)
    if (e.byteLength < END_64_SIZE || e.getUint32(0, true) !== END_64) throw broken()
    count = Number(e.getBigUint64(32, true)); size = Number(e.getBigUint64(40, true)); start = Number(e.getBigUint64(48, true))
  }
  if (start + size > tail.size) throw broken()
  return entries((await read(start, size)).data, count)
}

function entries(d: Uint8Array, count: number): Entry[] {
  const v = view(d), text = new TextDecoder(), out: Entry[] = []
  for (let i = 0, p = 0; i < count; i++) {
    if (p + CENTRAL_SIZE > d.length || v.getUint32(p, true) !== CENTRAL) throw broken()
    const name = v.getUint16(p + 28, true), extra = v.getUint16(p + 30, true), comment = v.getUint16(p + 32, true)
    const from = p + CENTRAL_SIZE + name, next = from + extra + comment
    if (next > d.length) throw broken()
    const e: Entry = {
      path: text.decode(d.subarray(p + CENTRAL_SIZE, from)).replaceAll('\\', '/').replace(/^(\.?\/)+/, ''),
      locked: !!(v.getUint16(p + 8, true) & LOCKED_FLAG), method: v.getUint16(p + 10, true), crc: v.getUint32(p + 16, true),
      packed: v.getUint32(p + 20, true), size: v.getUint32(p + 24, true), at: v.getUint32(p + 42, true),
    }
    widen(e, v, from, from + extra)
    if (e.path && !e.path.endsWith('/')) out.push(e)
    p = next
  }
  return out
}

/** Takes the numbers that did not fit in 32 bits from the zip64 field: only those that are missing are in it, in this order. */
function widen(e: Entry, v: DataView, from: number, to: number) {
  for (let p = from; p + 4 <= to; p += 4 + v.getUint16(p + 2, true)) {
    if (v.getUint16(p, true) !== EXTRA_64) continue
    let at = p + 4
    for (const k of ['size', 'packed', 'at'] as const) if (e[k] === IN_64 && at + 8 <= to) { e[k] = Number(v.getBigUint64(at, true)); at += 8 }
    return
  }
}

/** The content of one file in the zip. */
export async function readEntry(read: Reader, e: Entry): Promise<Uint8Array> {
  if (e.locked) throw new Error('This zip is locked with a password, which Facet cannot open')
  if (e.method !== STORED && e.method !== DEFLATED) throw new Error('This zip is packed in a way that Facet cannot read')
  const h = view((await read(e.at, LOCAL_SIZE)).data)
  if (h.byteLength < LOCAL_SIZE || h.getUint32(0, true) !== LOCAL) throw broken()
  const { data } = await read(e.at + LOCAL_SIZE + h.getUint16(26, true) + h.getUint16(28, true), e.packed)
  if (data.length !== e.packed) throw broken()
  const out = e.method === STORED ? data : await inflate(data, e.size)
  if (out.length !== e.size) throw broken()
  return out
}

/** Unpacks no more than `size` bytes, whatever the zip really holds. */
async function inflate(data: Uint8Array, size: number): Promise<Uint8Array> {
  const out = new Uint8Array(size)
  const parts = new Blob([data as BlobPart]).stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader()
  let at = 0
  try {
    for (;;) {
      const { done, value } = await parts.read()
      if (done) break
      if (at + value.length > size) throw broken()
      out.set(value, at); at += value.length
    }
  } catch { throw broken() }
  if (at !== size) throw broken()
  return out
}
