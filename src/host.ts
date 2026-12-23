export interface Revision {
  hash: string; author: string; date: string; subject: string; body: string; refs: string[]
  blob: string; status: string; path: string; from: string | null; size: number
}
export interface Repo { ok: boolean; reason?: 'no-git' | 'no-repo' | 'unsafe'; detail?: string; root: string; rel: string; branch: string; tracked?: boolean }
export interface History { repo: Repo; revisions: Revision[]; dirty: boolean; truncated?: boolean }

export interface Host {
  platform: string
  ready(): Promise<{ file: string | null; version: string }>
  shown(): Promise<void>
  open(file?: string): Promise<string | null>
  read(file: string, main: boolean): Promise<{ data: Uint8Array; mtime: number; size: number }>
  readSibling(file: string, rel: string): Promise<Uint8Array>
  history(file: string): Promise<History>
  blob(root: string, sha: string): Promise<Uint8Array>
  blobSibling(root: string, rev: string, path: string, rel: string): Promise<Uint8Array>
  folder(file: string): Promise<string[]>
  cacheGet(key: string): Promise<Uint8Array | null>
  cachePut(key: string, data: Uint8Array): Promise<void>
  saveImage(name: string, data: Uint8Array): Promise<string | null>
  copyImage(data: Uint8Array): Promise<void>
  reveal(file: string): Promise<void>
  makeDefault(): Promise<void>
  settings(): Promise<{ keepWarm: boolean }>
  setSettings(s: { keepWarm: boolean }): Promise<void>
  newWindow(file?: string): Promise<void>
  titleBar(dark: boolean): Promise<void>
  fullscreen(): Promise<void>
  pathOf(f: File): string
  onFile(cb: (file: string) => void): () => void
  onChanged(cb: (file: string) => void): () => void
}
export const host = (window as any).facet as Host
