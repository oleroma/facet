import { androidHost } from './host-android'
import type { PadFinger } from './view/pad'

export interface Revision {
  hash: string; author: string; date: string; subject: string; body: string; refs: string[]
  blob: string; status: string; path: string; from: string | null; size: number
}
export interface Repo { ok: boolean; reason?: 'no-git' | 'no-repo' | 'unsafe' | 'no-access' | 'copy'; detail?: string; root: string; rel: string; branch: string; tracked?: boolean; /** The repository's page on GitHub. */ web?: string | null }
export interface History { repo: Repo; revisions: Revision[]; dirty: boolean; truncated?: boolean }

/** The models of a repository, as paths from its root. */
export interface RepoModels { root: string; paths: string[]; /** Too many for GitHub to list them all. */ cut?: boolean }
/** The models that differ from the last commit, by their path from the root: never committed, or changed since. */
export interface RepoChanges { root: string; files: Record<string, 'new' | 'changed'> }

export interface Host {
  platform: string
  ready(): Promise<{ file: string | null; version: string }>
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
  githubSignedIn(): Promise<boolean>
  /** Without a token, uses the GitHub sign-in that git has on this computer. */
  githubSignIn(token?: string): Promise<void>
  githubSignOut(): Promise<void>
  /** A file that the repository `name` ("owner/name") keeps in Git LFS. */
  githubLfs(name: string, oid: string, size: number): Promise<Uint8Array>
  /** Only on Android. */
  phone?: Phone
  /** The fingers on the touchpad while there are two or more, and the modifier keys held. Only on Windows. */
  onTouchpad?(cb: (fingers: PadFinger[], keys: string[]) => void): () => void
  onFile(cb: (file: string) => void): () => void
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
