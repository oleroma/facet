// The app's file calls, for paths on disk, addresses on GitHub and addresses in a zip alike.
import { host, type History, type RepoChanges, type RepoModels } from './host'
import { onGitHub, placeOf, remote } from './github'
import { inZip, repoOf as zipRepo, zipped } from './archive'

export interface Files {
  /** `id` names the content where there is no time of change. */
  read(path: string, main: boolean): Promise<{ data: Uint8Array; mtime: number; size: number; id?: string }>
  readSibling(path: string, rel: string): Promise<Uint8Array>
  history(path: string): Promise<History>
  models(path: string): Promise<RepoModels | null>
  changes(path: string): Promise<RepoChanges | null>
  blob(root: string, sha: string, local?: boolean): Promise<Uint8Array>
  blobSibling(root: string, rev: string, path: string, rel: string): Promise<Uint8Array>
  folder(path: string): Promise<string[]>
}

const at = (address: string): Files => (inZip(address) ? zipped : onGitHub(address) ? remote : host)
export const files: Files = {
  read: (p, main) => at(p).read(p, main),
  readSibling: (p, rel) => at(p).readSibling(p, rel),
  history: (p) => at(p).history(p),
  models: (p) => at(p).models(p),
  changes: (p) => at(p).changes(p),
  blob: (root, sha, local = false) => at(root).blob(root, sha, local),
  blobSibling: (root, rev, p, rel) => at(root).blobSibling(root, rev, p, rel),
  folder: (p) => at(p).folder(p),
}

/** Is it a file of its own on this device, not something on GitHub or in a zip? */
export const isLocal = (address: string) => !inZip(address) && !onGitHub(address)
/** The repository on GitHub that an address belongs to. */
export const repoOf = (address: string): string | null => (onGitHub(address) ? placeOf(address).repo : inZip(address) ? zipRepo(address) : null)
