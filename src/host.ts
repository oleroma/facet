import { androidHost } from './host-android'
import type { PadFinger } from './view/pad'

export interface Revision {
  hash: string; author: string; date: string; subject: string; body: string; refs: string[]
  blob: string; status: string; path: string; from: string | null; size: number
}
export interface Repo { ok: boolean; reason?: 'no-git' | 'no-repo' | 'unsafe' | 'no-access' | 'copy' | 'zip' | 'signed-out' | 'failed'; detail?: string; root: string; rel: string; branch: string; tracked?: boolean; /** The repository's page on GitHub. */ web?: string | null }
export interface History { repo: Repo; revisions: Revision[]; dirty: boolean; truncated?: boolean }

/** The models of a repository, as paths from its root. */
export interface RepoModels { root: string; paths: string[]; /** Too many for GitHub to list them all. */ cut?: boolean }
/** The models that differ from the last commit, by their path from the root: never committed, or changed since. */
export interface RepoChanges { root: string; files: Record<string, 'new' | 'changed'> }

/** What a sign-in to GitHub is for: everything the person has, or only repositories chosen when the token was made. */
export type Reach = 'all' | 'chosen'
export interface Host {
  platform: string
  /** `waiting` is a hidden window that nobody has asked for yet; it gets a `file` event later, with null when there is no file. */
  ready(): Promise<{ file: string | null; version: string; waiting?: boolean }>
  shown(): Promise<void>
  open(file?: string): Promise<string | null>
  read(file: string, main: boolean): Promise<{ data: Uint8Array; mtime: number; size: number }>
  readSibling(file: string, rel: string): Promise<Uint8Array>
  history(file: string): Promise<History>
  /** Every model in the repository around a file, or null when there is none. */
  models(file: string): Promise<RepoModels | null>
  changes(file: string): Promise<RepoChanges | null>
  /** `local` refuses what would have to be downloaded first. */
  blob(root: string, sha: string, local?: boolean): Promise<Uint8Array>
  blobSibling(root: string, rev: string, path: string, rel: string): Promise<Uint8Array>
  folder(file: string): Promise<string[]>
  cacheGet(key: string): Promise<Uint8Array | null>
  cachePut(key: string, data: Uint8Array): Promise<void>
  /** Which of these are in the cache. */
  cacheHas(keys: string[]): Promise<boolean[]>
  saveImage(name: string, data: Uint8Array): Promise<string | null>
  copyImage(data: Uint8Array): Promise<void>
  reveal(file: string): Promise<void>
  makeDefault(file: string): Promise<void>
  settings(): Promise<{ keepWarm: boolean }>
  setSettings(s: { keepWarm: boolean }): Promise<void>
  newWindow(file?: string): Promise<void>
  titleBar(dark: boolean): Promise<void>
  fullscreen(): Promise<void>
  pathOf(f: File): string
  /** Opens a page of github.com in the browser. */
  openUrl(url: string): Promise<void>
  /** Reads a path of GitHub's API, or sends it a GraphQL query. The token stays on the other side. */
  github(path: string, accept?: string | null, query?: string | null): Promise<Uint8Array>
  githubSignedIn(): Promise<Reach | false>
  /** Without a token, uses the GitHub sign-in that git has on this computer. */
  githubSignIn(token?: string): Promise<void>
  githubSignOut(): Promise<void>
  /** A file that the repository `name` ("owner/name") keeps in Git LFS. */
  githubLfs(name: string, oid: string, size: number): Promise<Uint8Array>
  /** Downloads a release file or a build's zip from this path of GitHub's API and keeps it, or does nothing if it is here already. */
  download(path: string): Promise<void>
  stopDownload(path: string): Promise<void>
  /** Tells how many bytes of a download are here. */
  onDownload(cb: (path: string, got: number) => void): () => void
  /** Bytes of a zip on disk, or of a download, named `github:` and its path. A negative start counts from the end. */
  part(source: string, start: number, length: number): Promise<{ data: Uint8Array; size: number }>
  /** The window now shows something that is no file on this device. */
  showing(name: string): Promise<void>
  /** Only on Android. */
  phone?: Phone
  /** The fingers on the touchpad, from when there are two until the last one leaves, and the modifier keys held. Only on Windows. */
  onTouchpad?(cb: (fingers: PadFinger[], keys: string[]) => void): () => void
  onFile(cb: (file: string | null) => void): () => void
  onChanged(cb: (file: string) => void): () => void
}
/** What only a phone has. */
export interface Phone {
  /** Opens the setting that lets Facet read the folders around a model. */
  askFileAccess(): Promise<void>
  /** Says whether the page has something open that the Back gesture should close. */
  handlesBack(wanted: boolean): Promise<void>
  onBack(cb: () => void): () => void
  onError(cb: (text: string) => void): () => void
}
export const host: Host = (window as any).facet ?? androidHost()
