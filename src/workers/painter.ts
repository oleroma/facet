// Draws the small pictures for all workers that compare versions, so that shaders are built only once.
import { Painter, type Change, type Subject } from '../view/painter'

/** A version, with its shape the first time it is mentioned. */
interface Mention { key: string; subject?: Subject }
export interface Commission { now: Mention; change: (Omit<Change, 'old'> & { old: Mention }) | null; smooth: boolean; /** The versions that will be mentioned again. */ keep: string[] }

const painter = new Painter()
/** One picture at a time; the next may start while the last is being encoded. */
let turn: Promise<unknown> = painter.warmUp().catch(() => {})

function serve(port: MessagePort) {
  const known = new Map<string, Subject>()
  const look = ({ key, subject }: Mention) => { if (subject) known.set(key, subject); return known.get(key)! }
  port.onmessage = async ({ data }: MessageEvent<Commission>) => {
    const now = look(data.now), change = data.change && { ...data.change, old: look(data.change.old) }
    const drawn = turn.then(() => painter.paint(now, change, data.smooth))
    turn = drawn.catch(() => {})
    for (const k of known.keys()) if (!data.keep.includes(k)) known.delete(k)
    try {
      const picture = await (await (await drawn).encoded).arrayBuffer()
      port.postMessage({ picture }, [picture])
    } catch (e) { port.postMessage({ err: (e as Error).message }) }
  }
}
self.onmessage = (e: MessageEvent<MessagePort>) => serve(e.data)
