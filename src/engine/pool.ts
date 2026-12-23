import MeshWorker from '../workers/worker?worker'

/** One worker with a promise per call. */
export class Pipe {
  private w = new MeshWorker()
  private n = 0
  private wait = new Map<number, { ok: (v: any) => void; no: (e: Error) => void; p?: (x: number) => void }>()
  constructor() {
    this.w.onmessage = (e) => {
      const { id, out, err, p } = e.data
      const c = this.wait.get(id)
      if (!c) return
      if (p !== undefined) { c.p?.(p); return }
      this.wait.delete(id)
      if (err !== undefined) c.no(new Error(err)); else c.ok(out)
    }
    this.w.onerror = (e) => { for (const c of this.wait.values()) c.no(new Error(e.message || 'The geometry worker stopped')); this.wait.clear() }
  }
  call<T = any>(op: string, m: any, transfer: Transferable[] = [], progress?: (x: number) => void): Promise<T> {
    const id = ++this.n
    return new Promise((ok, no) => { this.wait.set(id, { ok, no, p: progress }); this.w.postMessage({ id, op, ...m }, transfer) })
  }
}
