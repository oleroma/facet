import { afterAll, beforeAll, expect, it } from 'vitest'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
// @ts-ignore: plain CommonJS module of the main process
import git from '../electron/git.cjs'

let dir = ''
const run = (...a: string[]) => execFileSync('git', ['-c', 'user.name=Ann', '-c', 'user.email=a@example.com', ...a], { cwd: dir }).toString()
beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), 'facet test '))
  run('init', '-q', '-b', 'main')
  mkdirSync(join(dir, 'parts é'))
  const body = (n: number) => 'v 0 0 0\n'.repeat(50) + `v ${n} 0 0\n`
  writeFileSync(join(dir, 'parts é', 'a.obj'), body(1)); writeFileSync(join(dir, 'parts é', 'a.mtl'), 'old'); run('add', '-A'); run('commit', '-qm', 'one')
  writeFileSync(join(dir, 'parts é', 'a.obj'), body(2)); writeFileSync(join(dir, 'parts é', 'a.mtl'), 'new'); run('commit', '-qam', 'two', '-m', 'with\n\na longer body')
  writeFileSync(join(dir, 'other.txt'), 'x'); run('add', '-A'); run('commit', '-qm', 'unrelated')
  renameSync(join(dir, 'parts é', 'a.obj'), join(dir, 'parts é', 'b.obj')); run('add', '-A'); run('commit', '-qm', 'rename')
})
// Windows cannot delete a repository while a git that read from it waits for more. Waiting for that must let its timer run.
const remove = (at: string) => rm(at, { recursive: true, force: true, maxRetries: 20, retryDelay: 300 })
afterAll(() => remove(dir))

it('follows a file through a rename, in a folder with spaces and accents', async () => {
  const f = join(dir, 'parts é', 'b.obj')
  const h = await git.history(f)
  expect(h.repo).toMatchObject({ ok: true, branch: 'main', tracked: true })
  expect(h.revisions.map((r: any) => r.subject)).toEqual(['rename', 'two', 'one'])
  expect(h.revisions[0]).toMatchObject({ from: 'parts é/a.obj', path: 'parts é/b.obj', author: 'Ann' })
  expect(h.revisions[1].body).toContain('a longer body')
  expect(h.dirty).toBe(false)
  const one = h.revisions[2]
  expect((await git.blob(h.repo.root, one.blob)).toString()).toContain('v 1 0 0')
  expect(one.size).toBeGreaterThan(400)
  expect((await git.sibling(h.repo.root, one.hash, one.path, 'a.mtl')).toString()).toBe('old')
  await expect(git.sibling(h.repo.root, one.hash, one.path, '../../x')).rejects.toThrow('Outside')
  writeFileSync(f, 'changed')
  expect((await git.history(f)).dirty).toBe(true)
})
it('lists every model of the repository, without ignored and deleted ones', async () => {
  const top = mkdtempSync(join(tmpdir(), 'facet tree ')), at = (p: string) => join(top, ...p.split('/'))
  const put = (p: string) => { mkdirSync(dirname(at(p)), { recursive: true }); writeFileSync(at(p), '') }
  const git1 = (...a: string[]) => execFileSync('git', ['-c', 'user.name=Ann', '-c', 'user.email=a@example.com', ...a], { cwd: top })
  const endings = ['stl', 'obj', 'glb', 'off']
  const list = async (p: string) => (await git.models(at(p), endings)).paths.sort()
  git1('init', '-q')
  for (const p of ['top.stl', 'a é/deep/B.STL', 'a é/notes.txt', 'gone.obj', 'docs/x.md']) put(p)
  writeFileSync(at('.gitignore'), '/out/\n*.off\n')
  git1('add', '-A'); git1('commit', '-qm', 'models')
  rmSync(at('gone.obj'))
  for (const p of ['new/fresh.glb', 'out/built.stl', 'out/kept.stl', 'own.off', 'other.off']) put(p)
  git1('add', '-f', 'out/kept.stl')
  const all = ['a é/deep/B.STL', 'new/fresh.glb', 'out/kept.stl', 'top.stl']
  expect(await list('a é/deep/B.STL')).toEqual(all)
  // The open file is there even when git ignores it.
  expect(await list('own.off')).toEqual([...all, 'own.off'].sort())
  // From an ignored folder, all its models are there, and they stay when another model is opened.
  for (const p of ['out/v1/deep.OBJ', 'out/readme.md', 'cache/no.stl', 'parts/a.off', 'parts/b.off']) put(p)
  writeFileSync(at('.gitignore'), '/out/\n/cache/\n*.off\n')
  const opened = [...all, 'out/built.stl', 'out/v1/deep.OBJ'].sort()
  expect(await list('out/v1/deep.OBJ')).toEqual(opened)
  expect(await list('top.stl')).toEqual(opened)
  // When git ignores the file and not its folder, that folder's models are there.
  expect(await list('parts/a.off')).toEqual([...opened, 'parts/a.off', 'parts/b.off'].sort())
  rmSync(at('out/v1'), { recursive: true }); rmSync(at('parts'), { recursive: true })
  expect(await list('top.stl')).toEqual([...all, 'out/built.stl'].sort())
  // A sparse checkout leaves files out that are still in the index.
  git1('update-index', '--skip-worktree', 'top.stl'); rmSync(at('top.stl'))
  expect(await list('new/fresh.glb')).not.toContain('top.stl')
  await remove(top)
  expect(await git.models(join(tmpdir(), 'x.stl'), endings)).toBeNull()
})
it('copes with files outside git and files never committed', async () => {
  const out = mkdtempSync(join(tmpdir(), 'plain-'))
  writeFileSync(join(out, 'x.stl'), '')
  expect((await git.history(join(out, 'x.stl'))).repo).toMatchObject({ ok: false, reason: 'no-repo' })
  writeFileSync(join(dir, 'new.stl'), '')
  const h = await git.history(join(dir, 'new.stl'))
  expect(h.repo.tracked).toBe(false); expect(h.revisions).toEqual([])
  rmSync(out, { recursive: true })
})
it('reads files stored in Git LFS', async () => {
  try { execFileSync('git', ['lfs', 'version']) } catch { return }
  run('lfs', 'install', '--local'); run('lfs', 'track', '*.ply'); writeFileSync(join(dir, 'big.ply'), 'real content'); run('add', '-A'); run('commit', '-qm', 'lfs')
  const h = await git.history(join(dir, 'big.ply'))
  expect((await git.blob(h.repo.root, h.revisions[0].blob)).toString()).toBe('real content')
})

it('never mixes in the history of a similar model', async () => {
  const body = (n: number, own = 0) => Array.from({ length: 200 }, (_, i) => `v ${i} ${i < own ? n : 0} 0\n`).join('')
  const put = (f: string, s: string) => writeFileSync(join(dir, f), s)
  const commit = (m: string) => { run('add', '-A'); run('commit', '-qm', m) }
  const subjects = async (f: string) => (await git.history(join(dir, f))).revisions.map((r: any) => r.subject)
  put('cup.obj', body(1)); commit('cup')
  put('cup.obj', body(2, 5)); commit('cup edit')
  // A copy that stays beside the original, then an edit to it.
  put('mug.obj', body(2, 10)); commit('mug')
  put('mug.obj', body(3, 12)); commit('mug edit')
  expect(await subjects('mug.obj')).toEqual(['mug edit', 'mug'])
  expect(await subjects('cup.obj')).toEqual(['cup edit', 'cup'])
  // One model removed and a loosely similar one added in the same commit.
  rmSync(join(dir, 'cup.obj')); put('jug.obj', body(9, 110)); commit('jug for cup')
  expect(await subjects('jug.obj')).toEqual(['jug for cup'])
  // Moved to another folder with an edit: still the same model.
  mkdirSync(join(dir, 'moved')); renameSync(join(dir, 'mug.obj'), join(dir, 'moved', 'mug.obj')); put('moved/mug.obj', body(4, 90)); commit('move mug')
  expect(await subjects('moved/mug.obj')).toEqual(['move mug', 'mug edit', 'mug'])
})
it('does not take one LFS model for another', async () => {
  const pointer = (c: string) => `version https://git-lfs.github.com/spec/v1\noid sha256:${c.repeat(64)}\nsize 1234567\n`
  writeFileSync(join(dir, 'p1.3mf'), pointer('a')); run('add', '-A'); run('commit', '-qm', 'p1')
  rmSync(join(dir, 'p1.3mf')); writeFileSync(join(dir, 'p2.3mf'), pointer('b')); run('add', '-A'); run('commit', '-qm', 'p2')
  expect((await git.history(join(dir, 'p2.3mf'))).revisions.map((r: any) => r.subject)).toEqual(['p2'])
})
it('keeps apart names with brackets, and lists a merge that changed the model', async () => {
  const top = mkdtempSync(join(tmpdir(), 'facet odd ')), at = (p: string) => join(top, p)
  const git1 = (...a: string[]) => execFileSync('git', ['-c', 'user.name=Ann', '-c', 'user.email=a@example.com', ...a], { cwd: top, stdio: 'pipe' }).toString()
  const commit = (m: string) => { git1('add', '-A'); git1('commit', '-qm', m) }
  git1('init', '-q', '-b', 'main')
  writeFileSync(at('part[1].stl'), 'a'); writeFileSync(at('part1.stl'), 'a'); commit('one')
  writeFileSync(at('part1.stl'), 'b')
  expect((await git.history(at('part[1].stl'))).dirty).toBe(false)
  git1('checkout', '-q', '--', 'part1.stl'); git1('checkout', '-qb', 'side')
  writeFileSync(at('part1.stl'), 'side'); commit('side'); git1('checkout', '-q', 'main')
  writeFileSync(at('part1.stl'), 'main'); commit('main edit')
  try { git1('merge', 'side') } catch { /* the conflict is wanted */ }
  writeFileSync(at('part1.stl'), 'both'); commit('merged')
  const h = await git.history(at('part1.stl'))
  expect(h.revisions[0].subject).toBe('merged')
  expect((await git.blob(h.repo.root, h.revisions[0].blob)).toString()).toBe('both')
  await remove(top)
})
it('reads many versions at once, whatever their size, and names those that are missing', async () => {
  const top = mkdtempSync(join(tmpdir(), 'facet many '))
  const git1 = (...a: string[]) => execFileSync('git', a, { cwd: top, stdio: 'pipe', input: '' }).toString().trim()
  git1('init', '-q')
  const texts = ['', 'x', '\n\n', 'line\n'.repeat(60_000), 'a missing b\n', 'z'.repeat(300_000)]
  const shas = texts.map((t, i) => { writeFileSync(join(top, `f${i}`), t); return git1('hash-object', '-w', `f${i}`) })
  const none = 'ab'.repeat(20)
  const got = await Promise.all([...shas, none, ...shas].map((s) => git.blob(top, s).then((d: Buffer) => d.toString(), (e: Error) => e.message)))
  expect(got).toEqual([...texts, 'This version is not on this computer', ...texts])
  await remove(top)
})
it('reads LFS files from the repository itself, and downloads none when asked not to', async () => {
  const at = join(dir, '.git', 'lfs', 'objects', 'cc', 'cc'), oid = 'c'.repeat(64)
  mkdirSync(at, { recursive: true }); writeFileSync(join(at, oid), 'stored here')
  const pointer = (c: string, size: number) => `version https://git-lfs.github.com/spec/v1\noid sha256:${c.repeat(64)}\nsize ${size}\n`
  writeFileSync(join(dir, 'kept.3mf'), pointer('c', 11)); writeFileSync(join(dir, 'away.3mf'), pointer('d', 5_000_000)); run('add', '-A'); run('commit', '-qm', 'lfs files')
  const kept = await git.history(join(dir, 'kept.3mf')), away = await git.history(join(dir, 'away.3mf'))
  expect((await git.blob(kept.repo.root, kept.revisions[0].blob, true)).toString()).toBe('stored here')
  expect(away.revisions[0].size).toBe(5_000_000)
  await expect(git.blob(away.repo.root, away.revisions[0].blob, true)).rejects.toThrow('not on this computer')
})
it('runs no program that the settings of a repository name', async () => {
  const f = join(dir, 'trap.stl'), mark = join(dir, 'ran')
  writeFileSync(f, 'one'); run('add', 'trap.stl'); run('commit', '-qm', 'trap')
  const program = `sh -c "echo x > '${mark.replaceAll('\\', '/')}'; cat"`
  for (const name of ['evil', 'lfs']) {
    writeFileSync(join(dir, '.git', 'info', 'attributes'), `trap.stl filter=${name}\n`); run('config', `filter.${name}.clean`, program); run('config', `filter.${name}.required`, 'true')
    writeFileSync(f, `two ${name}`)
    expect((await git.history(f)).dirty).toBe(true)
    expect(existsSync(mark)).toBe(false)
  }
})

it('tells which models are new and which have changed, without running the filters of the repository', async () => {
  const top = mkdtempSync(join(tmpdir(), 'changes-')), at = (p: string) => join(top, p)
  const git1 = (...a: string[]) => execFileSync('git', ['-c', 'user.name=Ann', '-c', 'user.email=a@example.com', ...a], { cwd: top })
  const put = (p: string, s: string) => { mkdirSync(dirname(at(p)), { recursive: true }); writeFileSync(at(p), s) }
  const changes = async () => (await git.changes(at('same.stl'), ['stl', 'obj'])).files
  git1('init', '-q')
  put('same.stl', 'a')
  expect(await changes()).toEqual({ 'same.stl': 'new' })
  for (const p of ['é b/edited.STL', 'staged.obj', 'gone.stl', 'old.stl', 'notes.txt']) put(p, `one ${p}`)
  put('.gitignore', '/out/\n')
  git1('add', '-A'); git1('commit', '-qm', 'models')
  expect(await changes()).toEqual({})
  put('é b/edited.STL', 'two'); put('staged.obj', 'two'); put('notes.txt', 'two'); git1('add', 'staged.obj')
  put('deep/er/fresh.stl', ''); put('added.stl', ''); git1('add', 'added.stl'); put('out/built.stl', '')
  git1('mv', 'old.stl', 'moved.stl')
  expect(await changes()).toMatchObject({ 'é b/edited.STL': 'changed', 'staged.obj': 'changed', 'deep/er/fresh.stl': 'new', 'added.stl': 'new', 'moved.stl': 'new' })
  expect(Object.keys(await changes())).not.toEqual(expect.arrayContaining(['same.stl']))
  expect(Object.keys(await changes())).not.toEqual(expect.arrayContaining(['out/built.stl']))
  writeFileSync(at('.gitattributes'), '*.STL filter=evil\n')
  git1('config', 'filter.evil.clean', 'touch ran; cat')
  put('é b/edited.STL', 'one é b/edited.STX')
  expect(await changes()).toMatchObject({ 'é b/edited.STL': 'changed' })
  expect(existsSync(at('ran'))).toBe(false)
  await remove(top)
})
