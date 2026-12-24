// Git access for the main process. Shells out to the user's own `git`, so their
// config, worktrees, LFS and partial clones behave exactly as on the command line.
const { execFile, spawn } = require('node:child_process')
const path = require('node:path')
const fs = require('node:fs')
const os = require('node:os')

const ENV = { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0', LC_ALL: 'C' }
// Opening a model must never run programs that a repository's config names.
const SAFE = ['-c', 'core.fsmonitor=false', '-c', 'log.showSignature=false', '--no-pager']

// Windows looks in the working folder before PATH, so a repository could bring its own
// "git.exe". Resolve the real one from PATH first and always run that.
let exe
function gitPath() {
  if (exe) return exe
  const names = process.platform === 'win32' ? ['git.exe'] : ['git']
  const dirs = (process.env.PATH ?? process.env.Path ?? '').split(path.delimiter).map((d) => d.replace(/^"|"$/g, '')).filter((d) => path.isAbsolute(d))
  if (process.platform === 'win32') {
    for (const v of ['ProgramFiles', 'ProgramW6432', 'LOCALAPPDATA']) if (process.env[v]) dirs.push(path.join(process.env[v], ...(v === 'LOCALAPPDATA' ? ['Programs'] : []), 'Git', 'cmd'))
  }
  for (const d of dirs) for (const n of names) { const p = path.join(d, n); if (fs.existsSync(p)) return (exe = p) }
  throw Object.assign(new Error('Git was not found'), { code: 'ENOENT' })
}

function git(cwd, args, { input, env = ENV, maxBuffer = 1024 * 1024 * 1024 } = {}) {
  return new Promise((resolve, reject) => {
    // A missing git throws here, which rejects the promise.
    const p = execFile(gitPath(), [...SAFE, ...args],
      { cwd, env, encoding: 'buffer', maxBuffer, windowsHide: true },
      (err, stdout, stderr) => {
        if (err) {
          const e = new Error(stderr?.toString().trim() || err.message)
          e.code = err.code
          reject(e)
        } else resolve(stdout)
      })
    if (input !== undefined) p.stdin.end(input)
  })
}

const text = async (cwd, args, o) => (await git(cwd, args, o)).toString('utf8')

/** Describe the repository that holds `file`, or say why there is none. */
const known = new Map()
function info(file) {
  const dir = path.dirname(file)
  let p = known.get(dir)
  if (!p) { known.set(dir, p = where(dir)); setTimeout(() => known.delete(dir), 1000).unref?.() }
  return p.then((r) => (r.ok ? { ...r, rel: r.prefix + path.basename(file) } : r))
}
async function where(dir) {
  try {
    const [root, prefix = '', gitDir] = (await text(dir, ['rev-parse', '--show-toplevel', '--show-prefix', '--absolute-git-dir'])).split(/\r?\n/)
    const branch = /^ref: refs\/heads\/(.+)/.exec(fs.readFileSync(path.join(gitDir, 'HEAD'), 'utf8'))?.[1] ?? 'detached'
    return { ok: true, root: path.normalize(root), prefix, branch }
  } catch (e) {
    if (e.code === 'ENOENT') return { ok: false, reason: 'no-git' }
    if (/dubious ownership/.test(e.message)) return { ok: false, reason: 'unsafe', detail: e.message }
    return { ok: false, reason: 'no-repo' }
  }
}

/** The repository's page on GitHub, if that is where it comes from. */
async function webPage(root) {
  try {
    const m = GITHUB.exec((await text(root, ['remote', 'get-url', 'origin'])).trim())
    return m && `https://github.com/${m[1]}/${m[2]}`
  } catch { return null }
}
const GITHUB = /^(?:https:\/\/(?:[^@/]+@)?github\.com\/|(?:ssh:\/\/)?git@github\.com[:/])([\w.-]+)\/([\w.-]+?)(?:\.git)?\/?$/

/** The GitHub token that git itself uses, or null. Never opens a sign-in window. */
async function githubToken() {
  const quiet = { ...ENV, GCM_INTERACTIVE: 'never', GIT_ASKPASS: '', SSH_ASKPASS: '' }
  try {
    const out = (await git(os.homedir(), ['-c', 'core.askPass=', 'credential', 'fill'], { input: 'protocol=https\nhost=github.com\n\n', env: quiet })).toString('utf8')
    return /^password=(.+)$/m.exec(out)?.[1].trim() ?? null
  } catch { return null }
}

const RAW = ['--raw', '--no-abbrev', '-z', '--no-ext-diff', '--no-textconv']

/** Commits reachable from `rev` that changed this exact path, newest first. */
async function commits(cwd, rev, rel, limit) {
  const out = await text(cwd, ['--literal-pathspecs', 'log', `-n${limit}`, ...RAW, '--no-renames',
    '--diff-merges=first-parent', '--format=%x1e%H%x1f%an%x1f%aI%x1f%D%x1f%s%x1f%b%x1f', rev, '--', rel])
  const list = []
  for (const rec of out.split('\x1e').slice(1)) {
    const [hash, author, date, refs, subject, body, raw = ''] = rec.split('\x1f')
    // raw, NUL separated: ":<mode> <mode> <old> <new> <status>" path
    const f = raw.split('\0').map((s) => s.replace(/^\n+/, '')).filter(Boolean)
    const i = f.findIndex((s) => s.startsWith(':'))
    if (i < 0) continue
    const [, , , blob, status] = f[i].split(' ')
    list.push({
      hash, author, date, subject, body: body.trim(),
      refs: refs ? refs.split(', ').map((s) => s.replace('HEAD -> ', '')).filter((s) => s !== 'HEAD') : [],
      blob, status: status[0], path: f[i + 1], from: null, size: 0,
    })
  }
  return list
}

/**
 * The path a file had before the commit that added it, or null if it was new there.
 * `git log --follow` is no use for this: it also accepts copies, so any new model that resembles
 * another one in the repository inherits that model's history. Here the old file must be gone
 * after the commit, and a file that changed its name as well as its content must be mostly the same.
 */
async function renamedFrom(cwd, rev) {
  // Reading every moved file to compare them takes seconds, so try the ones with the same name first.
  const gone = (await text(cwd, ['diff-tree', '-r', '--no-commit-id', '--name-only', '-z', '--no-renames', '--diff-filter=D', rev.hash])).split('\0').filter(Boolean)
  if (!gone.length) return null
  const same = gone.filter((p) => path.posix.basename(p) === path.posix.basename(rev.path))
  if (same.length && (await text(cwd, ['--literal-pathspecs', 'diff-tree', '-r', '--no-commit-id', ...RAW, '-M30%', '--diff-filter=R', rev.hash, '--', rev.path, ...same])).includes('\0' + rev.path + '\0')) return same.length === 1 ? same[0] : renames(cwd, rev)
  return renames(cwd, rev)
}
async function renames(cwd, rev) {
  const f = (await text(cwd, ['diff-tree', '-r', '--no-commit-id', ...RAW, '-M30%', '--diff-filter=R', rev.hash])).split('\0')
  for (let i = 0; i + 2 < f.length; i += 3) {
    if (f[i + 2] !== rev.path) continue
    const from = f[i + 1], alike = Number(f[i].split(' ')[4].slice(1))
    if (alike === 100) return from
    if (path.posix.extname(from).toLowerCase() !== path.posix.extname(rev.path).toLowerCase()) return null
    if (path.posix.basename(from) === path.posix.basename(rev.path)) return from
    if (related(from, rev.path)) return from
    // All LFS pointers look alike, whatever they point to.
    return alike >= 60 && !(await isPointer(cwd, rev.blob)) ? from : null
  }
  return null
}

/** bracket.stl and bracket-v2.stl are versions of one model; part-1.stl and part-2.stl need not be. */
function related(a, b) {
  const [x, y] = [a, b].map((p) => path.posix.parse(p).name.toLowerCase()).sort((p, q) => p.length - q.length)
  return x.length > 2 && y.startsWith(x) && /^([\s._(-]|v?\d)/.test(y.slice(x.length))
}

async function isPointer(cwd, sha) {
  if (Number(await text(cwd, ['cat-file', '-s', sha])) > 1024) return false
  return (await git(cwd, ['cat-file', 'blob', sha])).subarray(0, LFS.length).equals(LFS)
}

/** Every commit that changed the file, newest first, following renames. */
async function history(file, { limit = 300 } = {}) {
  const repo = await info(file)
  if (!repo.ok) return { repo, revisions: [], dirty: false }
  const cwd = repo.root
  const web = webPage(cwd)
  const state = text(cwd, ['--literal-pathspecs', 'status', '--porcelain', '-z', '--ignored', '--', repo.rel]).catch(() => '')
  const revisions = []
  try {
    let rev = 'HEAD', rel = repo.rel
    while (revisions.length < limit) {
      const part = await commits(cwd, rev, rel, limit - revisions.length)
      revisions.push(...part)
      const first = part.at(-1)
      if (first?.status !== 'A') break
      const from = await renamedFrom(cwd, first)
      if (!from) break
      first.status = 'R'; first.from = from
      rev = `${first.hash}^`; rel = from
    }
  } catch { /* a repository with no commits yet */ }
  const live = revisions.filter((r) => !/^0+$/.test(r.blob))
  if (live.length) {
    // Never download every version of a partial clone just to learn its size.
    const sizes = (await text(cwd, ['cat-file', '--batch-check=%(objectsize)'], { input: live.map((r) => r.blob).join('\n') + '\n', env: { ...ENV, GIT_NO_LAZY_FETCH: '1' } }).catch(() => '')).split('\n')
    live.forEach((r, i) => { r.size = Number(sizes[i]) || 0 })
  }
  let dirty = false, tracked = true
  try {
    const st = await state
    tracked = !/^(\?\?|!!)/.test(st)
    dirty = tracked && st.length > 0
  } catch { /* leave clean */ }
  return { repo: { ...repo, tracked, web: await web }, revisions: live, dirty, truncated: revisions.length >= limit }
}

/**
 * Every model in the repository around `file`, as paths from its root, or null when there is none.
 * `endings` are the file formats. Models that git ignores are left out, except `file` itself.
 */
async function models(file, endings) {
  const repo = await info(file)
  if (!repo.ok) return null
  const out = await text(repo.root, ['ls-files', '-z', '-t', '--cached', '--deleted', '--others', '--exclude-standard', '--', ...endings.map((e) => `:(icase)*.${e}`)])
  const entries = out.split('\0').filter(Boolean).map((s) => ({ tag: s[0], path: s.slice(2) }))
  // Deleted files, and those that a sparse checkout leaves out, are only in the index.
  const missing = new Set(entries.filter((e) => e.tag === 'R' || e.tag === 'S').map((e) => e.path))
  const paths = new Set(entries.map((e) => e.path).filter((p) => !missing.has(p)))
  return { root: repo.root, paths: [...paths.add(repo.rel)] }
}

const LFS = Buffer.from('version https://git-lfs.github.com/spec/')

async function smudge(cwd, buf) {
  if (buf.length > 1024 || !buf.subarray(0, LFS.length).equals(LFS)) return buf
  return new Promise((resolve, reject) => {
    const p = spawn(gitPath(), [...SAFE, 'lfs', 'smudge'], { cwd, env: ENV, windowsHide: true })
    const out = [], err = []
    p.stdout.on('data', (d) => out.push(d))
    p.stderr.on('data', (d) => err.push(d))
    p.on('error', reject)
    p.on('close', (code) => {
      const res = Buffer.concat(out)
      if (code !== 0 || res.subarray(0, LFS.length).equals(LFS))
        reject(new Error('This version is stored in Git LFS and could not be downloaded. ' + Buffer.concat(err).toString().trim().split('\n').pop()))
      else resolve(res)
    })
    p.stdin.end(buf)
  })
}

const isHash = (s) => /^[0-9a-f]{40,64}$/.test(s)

async function blob(root, sha) {
  if (!isHash(sha)) throw new Error('Bad object name')
  return smudge(root, await git(root, ['cat-file', 'blob', sha]))
}

/** A file next to the model (.mtl, .bin, textures) as it was in the same commit. */
async function sibling(root, rev, modelPath, rel) {
  if (!isHash(rev)) throw new Error('Bad revision')
  const p = path.posix.normalize(path.posix.join(path.posix.dirname(modelPath), rel.replace(/\\/g, '/')))
  if (p.startsWith('..') || p.startsWith('/')) throw new Error('Outside the repository')
  const sha = (await text(root, ['rev-parse', '--verify', '--end-of-options', `${rev}:${p}`])).trim()
  return blob(root, sha)
}

/** Watch one file through its directory, because exporters replace files instead of writing to them. */
function watch(file, cb) {
  let timer, last = ''
  const stamp = () => { try { const s = fs.statSync(file); return `${s.mtimeMs}:${s.size}` } catch { return '' } }
  last = stamp()
  const check = () => {
    const s = stamp()
    if (!s || s === last) return
    // Wait until the size settles: big exports take several writes.
    clearTimeout(timer)
    timer = setTimeout(() => { const t = stamp(); if (t === s) { last = t; cb() } else check() }, 250)
  }
  let w
  try {
    w = fs.watch(path.dirname(file), (_e, name) => { if (!name || name === path.basename(file)) check() })
    w.on('error', () => {})
  } catch { /* network drives may refuse; live reload is then off */ }
  return () => { clearTimeout(timer); w?.close() }
}

module.exports = { smudge, info, history, models, blob, sibling, watch, githubToken }
