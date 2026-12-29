// The other tabs of the repository panel: what pull requests change, and the files of releases and builds.
import { signal } from '@preact/signals'
import { Box, CircleCheck, CircleX, FileArchive, GitPullRequest, Tag } from 'lucide-preact'
import * as gh from '../github'
import * as st from '../store'
import { inZip, openArchive, opened, rootOf, stopArchive, zipPlace, type Archive } from '../archive'
import { addressIn, findModels, holds, matchIn } from '../tree'
import { ago, bytes } from './bits'
import { addRepository, Loading, Problem, Results, useLoad } from './github'
import { Models, openModel, Row } from './models'

/** Rows that were opened or closed by hand. The names say what they are, so they hold for every repository. */
const byHand = signal<Record<string, boolean>>({})
const isOpen = (key: string) => !!byHand.value[key]
const fold = (key: string) => { byHand.value = { ...byHand.value, [key]: !isOpen(key) } }

const pullKey = (p: gh.PullItem) => `pull ${p.head}`
/** Shows this pull request's models as soon as the list is there. */
export const openPull = (p: gh.PullItem) => { byHand.value = { ...byHand.value, [pullKey(p)]: true } }

// ---- Releases and builds ----

export function Bundles({ repo, kind, find }: { repo: string; kind: 'releases' | 'builds'; find: string }) {
  const r = useLoad(`${repo} ${kind}`, () => gh[kind](repo))
  const list = r.data?.filter((b) => foundIn(b, find))
  if (r.error && kind === 'builds') return <><Problem text={r.error} /><p class="note">GitHub shows builds only to a token that may read Actions.<button class="ghosty line" onClick={() => addRepository(repo, true)}>Use another token</button></p></>
  return (
    <Results r={{ error: r.error, data: list }} none={find ? 'Nothing with that name.' : kind === 'releases' ? 'No release has a zip or a model.' : 'No build has left files.'}>
      {(b) => <BundleRows key={b.id} b={b} find={named(b, find) ? '' : find} />}
    </Results>
  )
}
const named = (b: gh.Bundle, find: string) => holds(`${b.title} ${b.about}`, find)
const pathsOf = (source: string) => { const o = opened.value[source]; return o?.state === 'open' ? o.paths : [] }
const foundIn = (b: gh.Bundle, find: string) => !find || named(b, find) || b.files.some((f) => holds(f.name, find) || findModels(pathsOf(f.source), find).length)

function BundleRows({ b, find }: { b: gh.Bundle; find: string }) {
  const key = `${b.state} ${b.id}`, gone = b.files.every((f) => f.gone), open = !gone && (!!find || isOpen(key))
  const icon = b.state === 'release' ? <Tag size={16} /> : b.state === 'passed' ? <CircleCheck size={16} class="passed" /> : <CircleX size={16} class="failed" />
  return (
    <>
      <Row depth={0} open={gone ? undefined : open} icon={icon} title={b.title} about={gone ? 'Deleted by GitHub, which keeps builds for a time' : [b.about, ago(b.date)].filter(Boolean).join(', ')} off={gone} onClick={() => fold(key)} />
      {open && b.files.filter((f) => !f.gone).map((f) => <ArchiveRows key={f.source} zip={{ source: f.source, file: f.name, size: f.size, label: b.label }} find={find && !holds(f.name, find) ? find : ''} />)}
    </>
  )
}

/** One file of a release or a build: a zip that opens like a folder, or a model. */
function ArchiveRows({ zip, find }: { zip: Archive; find: string }) {
  const o = opened.value[zip.source], root = rootOf(zip.source), path = st.openPath.value
  if (!/\.zip$/i.test(zip.file)) {
    if (find) return null
    const address = addressIn(root, zip.file), load = (then: () => void) => async () => { try { await openArchive(zip); then() } catch (e) { st.say((e as Error).message, true) } }
    const busy = o?.state === 'loading' ? o.got / zip.size : undefined
    return <Row depth={1} icon={<Box size={16} />} title={zip.file} about={busy === undefined ? bytes(zip.size) : `Downloading, ${bytes(busy * zip.size)} of ${bytes(zip.size)}`} busy={busy} current={st.file.value === address} old={st.oldId.value === address}
      onClick={load(() => openModel(address))} compare={path && st.file.value !== address && matchIn([zip.file], path).sure ? load(() => { closePanel(); st.compare(address) }) : undefined} />
  }
  const open = o?.state === 'open' && (!!find || (byHand.value[zip.source] ?? false))
  const paths = o?.state === 'open' ? (find ? findModels(o.paths, find) : o.paths) : []
  if (find && !paths.length) return null
  const toggle = () => {
    if (o?.state === 'open') { fold(zip.source); return }
    byHand.value = { ...byHand.value, [zip.source]: true }
    openArchive(zip).catch(() => {})
  }
  const about = o?.state === 'loading' ? `Downloading, ${bytes(o.got)} of ${bytes(zip.size)}` : o?.state === 'failed' ? o.error : o?.state === 'open' && !o.paths.length ? 'No 3D models in it' : bytes(zip.size)
  // Without a model of the same name in it, the zip itself offers the comparison, and asks which model is meant.
  const unsure = open && !find && path && !isFrom(zip) && paths.length > 0 && !matchIn(paths, path).sure
  return (
    <>
      <Row depth={1} open={open} icon={<FileArchive size={16} />} title={zip.file} about={about} busy={o?.state === 'loading' ? o.got / zip.size : undefined} bad={o?.state === 'failed'} onClick={toggle}
        stop={o?.state === 'loading' ? () => stopArchive(zip.source) : undefined} compare={unsure ? () => { closePanel(); st.compareIn(zip) } : undefined} />
      {open && <Models root={root} paths={paths} depth={2} openAll={!!find} />}
    </>
  )
}

const isFrom = (zip: Archive) => { const f = st.file.value; return !!f && inZip(f) && zipPlace(f).source === zip.source }
const closePanel = () => { if (st.SMALL.matches) st.panel.value = { ...st.panel.value, tree: false } }

// ---- Pull requests ----

const STATE = { open: 'open', merged: 'merged', closed: 'closed', draft: 'draft' }
const KIND = { added: 'New model', removed: 'Removed', changed: 'Changed', renamed: 'Renamed' }

export function Pulls({ repo, find }: { repo: string; find: string }) {
  const r = useLoad(`${repo} pulls`, () => gh.pulls(repo))
  return (
    <Results r={{ ...r, data: r.data?.filter((p) => holds(`#${p.number} ${p.title} ${p.author}`, find)) }} none={find ? 'No pull request like that.' : 'No pull requests yet.'}>
      {(p) => <PullRows key={p.number} repo={repo} p={p} />}
    </Results>
  )
}

function PullRows({ repo, p }: { repo: string; p: gh.PullItem }) {
  const key = pullKey(p), open = isOpen(key)
  return (
    <>
      <Row depth={0} open={open} icon={<GitPullRequest size={16} class={`pr-${p.state}`} />} title={p.title} about={`#${p.number} by ${p.author}, ${STATE[p.state]}, ${ago(p.updated)}`} onClick={() => fold(key)} />
      {open && <Changed repo={repo} p={p} />}
    </>
  )
}

function Changed({ repo, p }: { repo: string; p: gh.PullItem }) {
  const r = useLoad(`${repo} ${p.head}`, () => gh.changesIn(repo, p))
  if (r.error) return <Problem text={r.error} />
  if (!r.data) return <Loading />
  if (!r.data.list.length) return <p class="note">It changes no 3D models.</p>
  return (
    <>
      {r.data.list.map((c) => {
        const folder = c.path.includes('/') ? ` in ${c.path.slice(0, c.path.lastIndexOf('/'))}` : ''
        return <Row key={c.path} depth={1} icon={<Box size={16} />} title={st.base(c.path)} about={KIND[c.status] + (c.status === 'renamed' ? ` from ${c.from}` : folder)} current={st.file.value === gh.addressOf({ repo, ref: p.head, path: c.path })} onClick={() => review(repo, p, r.data!.base, c)} />
      })}
    </>
  )
}

/** Shows one model of a pull request: new against old, or the only side there is. */
async function review(repo: string, p: gh.PullItem, base: string, c: gh.ChangeItem) {
  gh.nameRef(p.head, `#${p.number}`); gh.nameRef(base, `Before #${p.number}`)
  const next = gh.addressOf({ repo, ref: p.head, path: c.path }), old = gh.addressOf({ repo, ref: base, path: c.from })
  closePanel()
  if (c.status === 'removed') { await st.openFile(old); return }
  await st.openFile(next)
  if (c.status !== 'added' && st.file.value === next) st.compare(old)
}
