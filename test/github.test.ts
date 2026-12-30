import { beforeEach, expect, it, vi } from 'vitest'
import { createHash } from 'node:crypto'
// @ts-ignore: plain CommonJS module of the main process
import connect from '../electron/github.cjs'

const ask = vi.hoisted(() => ({ github: vi.fn(), githubLfs: vi.fn() }))
vi.mock('../src/host', () => ({ host: ask }))
import * as gh from '../src/github'

const enc = (v: unknown) => new TextEncoder().encode(typeof v === 'string' ? v : JSON.stringify(v))
beforeEach(() => { ask.github.mockReset(); ask.githubLfs.mockReset() })

it('keeps every part of an address', () => {
  const p = { repo: 'ann/cups', ref: 'feature/50% é', path: 'my parts/a#1.stl' }
  expect(gh.placeOf(gh.addressOf(p))).toEqual(p)
  expect(gh.onGitHub(gh.addressOf(p))).toBe(true)
  expect(gh.onGitHub('/storage/emulated/0/a.stl')).toBe(false)
})
it('reads the links people paste', () => {
  expect(gh.readLink('https://github.com/ann/cups.git')).toEqual({ repo: 'ann/cups' })
  expect(gh.readLink('github.com/ann/cups/pull/12/files#diff')).toEqual({ repo: 'ann/cups', pull: 12 })
  expect(gh.readLink('https://github.com/ann/cups/blob/main/my%20parts/a.STL?raw=true')).toEqual({ repo: 'ann/cups', ref: 'main', path: 'my parts/a.STL', tail: 'main/my parts/a.STL' })
  expect(gh.readLink('https://github.com/ann/cups/tree/dev')).toEqual({ repo: 'ann/cups', ref: 'dev', path: undefined, tail: 'dev' })
  for (const t of ['cups', 'https://example.com/ann/cups', 'https://github.com/ann/cups/issues/3']) expect(gh.readLink(t)).toBeNull()
})
it('keeps companions inside the repository', () => {
  expect(gh.beside('a/b/m.gltf', '../tex\\wood.png')).toBe('a/tex/wood.png')
  expect(() => gh.beside('m.gltf', '../x')).toThrow('Outside')
})

/** GitHub with these commits per path, newest first. */
function repository(paths: Record<string, { oid: string; blob?: string; merge?: boolean }[]>, renames: Record<string, { from: string; to: string; blob: string }>) {
  ask.github.mockImplementation(async (path: string, _accept: unknown, query?: string) => {
    if (!query) { const r = renames[path.split('/').pop()!.split('?')[0]]; return enc({ files: r ? [{ filename: r.to, previous_filename: r.from, status: 'renamed' }] : [] }) }
    const { query: q, variables: v } = JSON.parse(query)
    if (q.includes('refPrefix')) return enc({ data: { repository: { refs: { nodes: [{ name: 'v1', target: { oid: 'tag', target: { oid: 'c2' } } }] } } } })
    if (q.includes('byteSize')) return enc({ data: { repository: { object: { oid: Object.values(renames).find((r) => v.at.endsWith(':' + r.from))!.blob, byteSize: 9 } } } })
    const nodes = (paths[v.path] ?? []).map((c) => ({ oid: c.oid, messageHeadline: c.oid, messageBody: '', authoredDate: '2026-01-01T00:00:00Z', author: { name: 'Ann' }, parents: { totalCount: c.merge ? 2 : 1, nodes: [{ oid: c.oid + '^' }] }, file: c.blob ? { oid: c.blob, size: 9, type: 'blob' } : null }))
    return enc({ data: { repository: { object: { history: { pageInfo: { hasNextPage: false, endCursor: null }, nodes } } } } })
  })
}
const subjects = async (path: string) => (await gh.remote.history(`github://ann/cups/main/${path}`)).revisions.map((r) => r.subject)

it('follows a model through a rename, but not into another model', async () => {
  repository({
    'cup-v2.stl': [{ oid: 'c4', blob: 'b4' }, { oid: 'm', blob: 'b4', merge: true }, { oid: 'c3', blob: 'b3' }], 'cup.stl': [{ oid: 'c2', blob: 'b2' }, { oid: 'c1', blob: 'b1' }],
    'jug.stl': [{ oid: 'c5', blob: 'b5' }], 'same.stl': [{ oid: 'c6', blob: 'b1' }],
  }, { c3: { from: 'cup.stl', to: 'cup-v2.stl', blob: 'b2' }, c5: { from: 'cup.stl', to: 'jug.stl', blob: 'b2' } })
  const h = await gh.remote.history('github://ann/cups/main/cup-v2.stl')
  expect(h.revisions.map((r) => r.subject)).toEqual(['c4', 'c3', 'c2', 'c1'])
  expect(h.revisions[1]).toMatchObject({ status: 'R', from: 'cup.stl', path: 'cup-v2.stl' })
  expect(h.revisions[2]).toMatchObject({ path: 'cup.stl', refs: ['v1'] })
  expect(h).toMatchObject({ dirty: false, truncated: false, repo: { ok: true, branch: 'main', web: 'https://github.com/ann/cups' } })
  expect(await subjects('jug.stl')).toEqual(['c5'])
  repository({ 'same.stl': [{ oid: 'c6', blob: 'b1' }], 'cup.stl': [{ oid: 'c1', blob: 'b1' }] }, { c6: { from: 'cup.stl', to: 'same.stl', blob: 'b1' } })
  expect(await subjects('same.stl')).toEqual(['c6', 'c1'])
})
it('downloads a version once and hands out its own copy each time', async () => {
  ask.github.mockResolvedValue(enc('solid'))
  const a = await gh.remote.blob('github://ann/cups', 'f'.repeat(40)), b = await gh.remote.blob('github://ann/cups', 'f'.repeat(40))
  expect(ask.github).toHaveBeenCalledTimes(1)
  expect(a).toEqual(b); expect(a.buffer).not.toBe(b.buffer)
})
it('fetches models kept in Git LFS', async () => {
  const oid = 'a'.repeat(64)
  ask.github.mockResolvedValue(enc(`version https://git-lfs.github.com/spec/v1\noid sha256:${oid}\nsize 12\n`)); ask.githubLfs.mockResolvedValue(enc('real content'))
  expect(new TextDecoder().decode(await gh.remote.blob('github://ann/cups', 'e'.repeat(40)))).toBe('real content')
  expect(ask.githubLfs).toHaveBeenCalledWith('ann/cups', oid, 12)
})
it('explains what went wrong', () => {
  expect(gh.explain(new Error("Error invoking remote method 'github': Error: 401 {\"message\":\"Bad credentials\"}"))).toMatchObject({ status: 401, message: expect.stringContaining('Sign in again') })
  expect(gh.explain(new Error('403 {"message":"API rate limit exceeded"}')).message).toContain('few minutes')
  expect(gh.explain(new Error('Unable to resolve host "api.github.com"')).message).toContain('connection')
})

// ---- The main process's half ----

const answer = (status: number, body: unknown) => new Response(typeof body === 'string' ? body : JSON.stringify(body), { status })
const memory = (t: string | null = null) => ({ t, get() { return this.t }, set(v: string | null) { this.t = v } })

it('keeps a token only when GitHub accepts it, and only ever reads', async () => {
  const store = memory(), fetch = vi.fn(async () => answer(401, { message: 'Bad credentials' }))
  const g = connect({ fetch, store })
  await expect(g.signIn('ghp_' + 'x'.repeat(30))).rejects.toThrow('401')
  expect(store.t).toBeNull()
  await expect(g.signIn('two words that are long enough')).rejects.toThrow('look like')
  fetch.mockResolvedValue(answer(200, {}))
  await g.signIn(' ghp_' + 'x'.repeat(30) + '\n')
  expect(store.t).toBe('ghp_' + 'x'.repeat(30))
  await expect(g.request('/repos/a/b/issues', null, '{}')).rejects.toThrow('Not allowed')
  await expect(g.request('@evil.com/')).rejects.toThrow('Bad address')
})
it('sends the token to GitHub but not to the server that holds an LFS file', async () => {
  const data = 'real content', oid = createHash('sha256').update(data).digest('hex'), calls: [string, any][] = []
  const fetch = async (url: string, o: any) => { calls.push([url, o]); return url.startsWith('https://github.com/') ? answer(200, { objects: [{ actions: { download: { href: 'https://cdn.example.com/x', header: { 'X-Key': '1' } } } }] }) : answer(200, data) }
  const g = connect({ fetch, store: memory('secret') })
  expect(Buffer.from(await g.lfs('ann/cups', oid, 12)).toString()).toBe(data)
  expect(calls[0][1].headers.Authorization).toBeTruthy()
  expect(calls[1]).toEqual(['https://cdn.example.com/x', { headers: { 'X-Key': '1' } }])
  await expect(g.lfs('ann/cups', 'b'.repeat(64), 12)).rejects.toThrow('damaged')
})
it('sends the token to GitHub but not to the server that holds a release file or a build', async () => {
  const fetch = vi.fn(async () => answer(200, 'zip'))
  const fetchOnce = vi.fn(async (_url: string, _o: any) => new Response(null, { status: 302, headers: { location: 'https://cdn.example.com/x' } }))
  const g = connect({ fetch, fetchOnce, store: memory('secret') }), { signal } = new AbortController()
  expect(await (await g.file('/repos/ann/cups/releases/assets/5', signal)).text()).toBe('zip')
  expect(fetchOnce.mock.calls[0][1].headers).toMatchObject({ Authorization: 'Bearer secret', Accept: 'application/octet-stream' })
  expect(fetch.mock.calls).toEqual([['https://cdn.example.com/x', { signal }]])
  fetchOnce.mockResolvedValue(new Response('{"message":"Artifact has expired"}', { status: 410 }))
  await expect(g.file('/repos/ann/cups/actions/artifacts/8/zip', signal)).rejects.toThrow('410')
})
it('lists the models of a repository once for all its models', async () => {
  const at = (path: string) => gh.addressOf({ repo: 'ann/trees', ref: 'feature/x', path })
  ask.github.mockRejectedValueOnce(new Error('500 {}'))
  await expect(gh.remote.models(at('a.stl'))).rejects.toThrow()
  ask.github.mockResolvedValue(enc({ truncated: false, tree: [{ type: 'blob', path: 'hw/b.stl' }, { type: 'tree', path: 'hw' }, { type: 'blob', path: 'readme.md' }, { type: 'blob', path: 'a.stl' }] }))
  const list = await gh.remote.models(at('a.stl'))
  expect(list).toEqual({ root: 'github://ann/trees/feature%2Fx', paths: ['a.stl', 'hw/b.stl'], cut: false })
  expect(await gh.remote.models(at('hw/b.stl'))).toBe(list)
  expect(ask.github).toHaveBeenCalledTimes(2)
})
it('tells a branch with a slash from the folders after it', async () => {
  ask.github.mockResolvedValue(enc([{ name: 'feature' }, { name: 'feature/lid' }, { name: 'main' }]))
  const at = async (url: string) => { const { ref, path } = await gh.settle(gh.readLink(url)!); return [ref, path] }
  expect(await at('https://github.com/ann/cups/blob/feature/lid/parts/a.stl')).toEqual(['feature/lid', 'parts/a.stl'])
  expect(await at('https://github.com/ann/cups/tree/feature/lid')).toEqual(['feature/lid', undefined])
  expect(await at('https://github.com/ann/cups/blob/v1.2/a.stl')).toEqual(['v1.2', 'a.stl'])
})
it('lists releases with zips or models, and builds with the run they came from', async () => {
  ask.github.mockImplementation(async (p: string) => enc(
    p.includes('/releases') ? [{ id: 1, tag_name: 'v2', name: 'Second', published_at: '2026-02-01T00:00:00Z', assets: [{ id: 5, name: 'parts.zip', size: 9 }, { id: 6, name: 'notes.pdf', size: 1 }] }, { id: 2, tag_name: 'v1', name: 'v1', assets: [] }]
    : p.includes('/artifacts') ? { artifacts: [{ id: 7, name: 'models', size_in_bytes: 3, expired: true, created_at: '2026-01-01T00:00:00Z', workflow_run: { id: 70, head_branch: 'main', head_sha: 'a'.repeat(40) } }, { id: 8, name: 'models', size_in_bytes: 3, expired: false, created_at: '2026-03-01T00:00:00Z', workflow_run: { id: 80, head_branch: 'dev', head_sha: 'b'.repeat(40) } }] }
    : { workflow_runs: [{ id: 80, name: 'Export', run_number: 12, conclusion: 'failure', run_started_at: '2026-03-01T00:00:00Z' }] }))
  expect(await gh.releases('ann/cups')).toEqual([expect.objectContaining({ title: 'v2', about: 'Second', files: [{ source: 'github:/repos/ann/cups/releases/assets/5', name: 'parts.zip', size: 9 }] })])
  expect(await gh.builds('ann/cups')).toEqual([
    expect.objectContaining({ title: 'Export #12', label: '#12', about: 'dev, bbbbbbb', state: 'failed', files: [{ source: 'github:/repos/ann/cups/actions/artifacts/8/zip', name: 'models.zip', size: 3, gone: false }] }),
    expect.objectContaining({ title: 'Build of aaaaaaa', files: [expect.objectContaining({ gone: true })] }),
  ])
})
it('shows a public model without a sign-in, but no history', async () => {
  ask.github.mockImplementation(async (p: string, _a: unknown, query?: string) => {
    if (query) throw new Error('401 Sign in to GitHub first')
    return enc(p.includes('/contents/') ? { sha: '7'.repeat(40), size: 5 } : 'solid')
  })
  expect(await gh.remote.read('github://ann/cups/main/a.stl')).toMatchObject({ size: 5, id: '7'.repeat(40) })
  expect((await gh.remote.history('github://ann/cups/main/a.stl')).repo).toMatchObject({ ok: false, reason: 'signed-out' })
})
it('keeps what an error was when it is explained again', async () => {
  ask.github.mockRejectedValue(new Error('404 {"message":"Not Found"}'))
  const e = await gh.repository('ann/cups').catch((x) => x)
  expect(gh.explain(e)).toMatchObject({ status: 404, message: e.message })
})
it('lists only the repositories a token was made for, and all of them for any other sign-in', async () => {
  const repo = (full_name: string, hidden: boolean) => ({ full_name, private: hidden, default_branch: 'main', pushed_at: '', description: null })
  ask.github.mockImplementation(async (p: string) => {
    if (p.startsWith('/user/repos')) return enc([repo('ann/chosen', true), repo('ann/hidden', true), repo('ann/open', false), repo('ann/open-chosen', false)])
    if (p === '/repos/ann/chosen/branches?per_page=1' || p === '/repos/ann/open-chosen/collaborators?per_page=1') return enc([])
    throw new Error(p.includes('/collaborators') ? '403 {"message":"Resource not accessible by personal access token"}' : '404 {"message":"Not Found"}')
  })
  expect((await gh.repositories('chosen')).map((r) => r.name)).toEqual(['ann/chosen', 'ann/open-chosen'])
  expect((await gh.repositories('all')).length).toBe(4)
  ask.github.mockImplementation(async (p: string) => { if (p.startsWith('/user/repos')) return enc([repo('ann/a', true)]); throw new Error('403 {"message":"API rate limit exceeded"}') })
  await expect(gh.repositories('chosen')).rejects.toThrow('limits how often')
})
