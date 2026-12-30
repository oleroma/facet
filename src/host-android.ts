// The page's half of the bridge to the Android app; the other half is Bridge.kt. Calls and answers are
// JSON. Bytes for the page wait at an address of their own, bytes from it are sent ahead in pieces.
import type { Host } from './host'

interface Native {
  call(id: number, name: string, args: string): void
  upload(key: string, piece: string): void
}

const PIECE = 3 * 256 * 1024
let calls = 0
const waiting = new Map<number, { ok: (v: any) => void; no: (e: Error) => void }>()
const listeners = new Map<string, Set<(v: any) => void>>()

/** Replaces `{ $data: key }`, at the top or one level down, with the bytes it stands for. */
async function unpack(v: any): Promise<any> {
  if (v?.$data) {
    const r = await fetch(`/data/${v.$data}`)
    if (!r.ok) throw new Error('The file could not be read')
    return new Uint8Array(await r.arrayBuffer())
  }
  if (v?.data?.$data) return { ...v, data: await unpack(v.data) }
  return v
}

function base64(bytes: Uint8Array): string {
  let s = ''
  for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode(...bytes.subarray(i, i + 8192))
  return btoa(s)
}

export function androidHost(): Host {
  const native = (window as any).facetAndroid as Native
  ;(window as any).facetReply = (id: number, ok: boolean, v: any) => {
    const w = waiting.get(id)
    waiting.delete(id)
    if (ok) unpack(v).then(w?.ok, w?.no); else w?.no(new Error(v))
  }
  ;(window as any).facetEvent = (name: string, v: any) => listeners.get(name)?.forEach((f) => f(v))

  const call = (name: string) => (...args: any[]) => new Promise<any>((ok, no) => {
    const id = ++calls
    waiting.set(id, { ok, no })
    native.call(id, name, JSON.stringify(args.map((a) => a ?? null)))
  })
  /** Sends bytes ahead and returns the name to refer to them by. */
  const upload = (bytes: Uint8Array) => {
    const key = `u${++calls}`
    for (let i = 0; i < bytes.length; i += PIECE) native.upload(key, base64(bytes.subarray(i, i + PIECE)))
    return key
  }
  const on = (name: string) => (cb: (v: any) => void) => {
    const all = listeners.get(name) ?? new Set()
    listeners.set(name, all.add(cb))
    return () => { all.delete(cb) }
  }

  return {
    platform: 'android',
    ready: call('ready'),
    shown: async () => {},
    open: call('open'),
    read: call('read'),
    readSibling: call('readSibling'),
    history: call('history'),
    models: call('models'),
    changes: call('changes'),
    blob: call('blob'),
    blobSibling: call('blobSibling'),
    folder: call('folder'),
    cacheGet: call('cacheGet'),
    cachePut: (key, data) => call('cachePut')(key, upload(data)),
    cacheHas: call('cacheHas'),
    saveImage: (name, data) => call('saveImage')(name, upload(data)),
    copyImage: (data) => call('copyImage')(upload(data)),
    reveal: call('reveal'),
    makeDefault: call('makeDefault'),
    // Android itself keeps a closed app ready for as long as there is memory for it.
    settings: async () => ({ keepWarm: false }),
    setSettings: async () => {},
    newWindow: call('newWindow'),
    titleBar: call('titleBar'),
    fullscreen: call('fullscreen'),
    // Files dropped on the window are taken by the app and arrive as a `file` event.
    pathOf: () => '',
    openUrl: call('openUrl'),
    github: call('github'),
    githubSignedIn: call('githubSignedIn'),
    githubSignIn: call('githubSignIn'),
    githubSignOut: call('githubSignOut'),
    githubLfs: call('githubLfs'),
    download: call('download'),
    stopDownload: call('stopDownload'),
    onDownload: (cb) => on('download')((v) => { const { path, got } = JSON.parse(v); cb(path, got) }),
    part: call('part'),
    showing: call('showing'),
    onFile: on('file'),
    onChanged: on('changed'),
    phone: { askFileAccess: call('askFileAccess'), handlesBack: call('handlesBack'), onBack: on('back'), onError: on('error') },
  }
}
