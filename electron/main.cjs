const { app, BrowserWindow, ipcMain, dialog, shell, Tray, Menu, clipboard, nativeImage, nativeTheme, protocol, net, safeStorage } = require('electron')
const path = require('node:path')
const fs = require('node:fs')
const fsp = require('node:fs/promises')
const { pathToFileURL } = require('node:url')
const git = require('./git.cjs')
const touchpad = require('./touchpad.cjs')
const connectGitHub = require('./github.cjs')
const fetchOnce = require('./fetch-once.cjs')
const keepDownloads = require('./downloads.cjs')

const EXT = ['stl', 'obj', 'glb', 'gltf', 'ply', '3mf', 'fbx', 'dae', 'off', '3ds', 'amf', 'wrl']
const DIST = path.join(__dirname, '..', 'build', 'dist')
const isModel = (p) => EXT.includes(path.extname(p).slice(1).toLowerCase())
const isZip = (p) => path.extname(p).toLowerCase() === '.zip'

if (process.env.FACET_USER_DATA) app.setPath('userData', process.env.FACET_USER_DATA)

// Prefer the discrete GPU on laptops, and don't let an old driver list turn WebGL off.
app.commandLine.appendSwitch('force_high_performance_gpu')
app.commandLine.appendSwitch('ignore-gpu-blocklist')

protocol.registerSchemesAsPrivileged([{ scheme: 'facet', privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true } }])

if (!app.requestSingleInstanceLock()) app.quit()
else start()

function start() {
  const settingsFile = path.join(app.getPath('userData'), 'app-settings.json')
  let settings = { keepWarm: false, bounds: null, maximized: false }
  try { settings = { ...settings, ...JSON.parse(fs.readFileSync(settingsFile, 'utf8')) } } catch { /* first run */ }
  const persist = () => {
    try { fs.mkdirSync(path.dirname(settingsFile), { recursive: true }); fs.writeFileSync(settingsFile, JSON.stringify(settings)) } catch { /* read-only profile */ }
  }

  /** win.id -> { file, unwatch, allowed: Set<dir>, ready } */
  const state = new Map()
  let spare = null // a hidden, fully loaded window, so the next file opens at once
  let tray = null
  let quitting = false

  const fileFromArgs = (argv, cwd) => {
    for (const a of argv.slice(1).reverse()) {
      if (a.startsWith('-')) continue
      const p = path.resolve(cwd, a)
      if (isModel(p) && fs.existsSync(p)) return p
    }
    return null
  }

  function createWindow({ hidden = false } = {}) {
    const b = settings.bounds
    const win = new BrowserWindow({
      width: b?.width ?? 1440, height: b?.height ?? 900, x: b?.x, y: b?.y,
      minWidth: 860, minHeight: 560, show: false,
      backgroundColor: '#15171a',
      titleBarStyle: 'hidden',
      titleBarOverlay: process.platform === 'darwin' ? undefined : { color: '#00000000', symbolColor: '#c9ced6', height: 44 },
      ...(process.platform === 'linux' ? { icon: path.join(__dirname, '..', 'packaging', 'icon.png') } : {}),
      webPreferences: { preload: path.join(__dirname, 'preload.cjs'), contextIsolation: true, sandbox: true, nodeIntegration: false, spellcheck: false, backgroundThrottling: false },
    })
    const st = { file: null, unwatch: null, allowed: new Set(), ready: false, wantShow: !hidden }
    const id = win.id
    state.set(id, st)
    win.webContents.setWindowOpenHandler(({ url }) => { if (/^https:/.test(url)) shell.openExternal(url); return { action: 'deny' } })
    win.webContents.on('will-navigate', (e) => e.preventDefault())
    touchpad.watch(win, (fingers, keys) => { if (!win.isDestroyed()) win.webContents.send('touchpad', fingers, keys) })
    win.on('close', () => {
      if (win.isVisible()) { settings.bounds = win.getNormalBounds(); settings.maximized = win.isMaximized(); persist() }
    })
    win.on('closed', () => {
      st.unwatch?.(); state.delete(id)
      if (spare === win) spare = null
      const visible = BrowserWindow.getAllWindows().filter((w) => w !== spare)
      if (!visible.length && !quitting) {
        if (settings.keepWarm) warm()
        else app.quit()
      }
    })
    // Safety net: show the window even if the page never reports its first frame.
    setTimeout(() => { if (!win.isDestroyed() && st.wantShow && !win.isVisible()) reveal(win) }, 4000)
    win.loadURL('facet://app/index.html')
    return win
  }

  function reveal(win) {
    if (settings.maximized && !win.isVisible()) win.maximize()
    win.show(); win.focus()
  }

  function warm() {
    if (spare && !spare.isDestroyed()) return
    if (!settings.keepWarm && !BrowserWindow.getAllWindows().length) return
    spare = createWindow({ hidden: true })
  }

  function openFile(file) {
    // Reuse a window that shows nothing yet, then the warm spare, then a new one.
    let win = BrowserWindow.getAllWindows().find((w) => w !== spare && state.get(w.id)?.ready && !state.get(w.id).file)
    if (!win && spare && !spare.isDestroyed() && state.get(spare.id)?.ready) { win = spare; spare = null }
    win ??= createWindow()
    const st = state.get(win.id)
    st.wantShow = true
    if (file) assign(win, file)
    if (st.ready) { win.webContents.send('file', file); if (!file) reveal(win) }
    // A hidden window may be denied animation frames, so don't rely on its first frame alone.
    setTimeout(() => { if (!win.isDestroyed() && st.ready && !win.isVisible()) reveal(win) }, 1200)
    setTimeout(warm, 2500)
  }

  function assign(win, file) {
    const st = state.get(win.id)
    st.file = file
    st.allowed.add(path.dirname(file))
    st.unwatch?.()
    st.unwatch = git.watch(file, () => { if (!win.isDestroyed()) win.webContents.send('changed', file) })
    win.setTitle(path.basename(file) + ' - Facet')
    app.addRecentDocument(file)
  }

  const of = (e) => { const win = BrowserWindow.fromWebContents(e.sender); return { win, st: state.get(win.id) } }
  /** The page may only read models, and companions beside a model it has opened. */
  const allow = (st, p) => {
    const r = path.resolve(p)
    for (const d of st.allowed) { const rel = path.relative(d, r); if (rel && !rel.startsWith('..') && !path.isAbsolute(rel)) return r }
    throw new Error('Not allowed: ' + p)
  }
  const tokenFile = path.join(app.getPath('userData'), 'github')
  /** The GitHub token, encrypted for this user of the computer. */
  const token = {
    known: undefined,
    get() {
      if (this.known === undefined) { try { this.known = safeStorage.decryptString(fs.readFileSync(tokenFile)) } catch { this.known = null } }
      return this.known
    },
    set(t) {
      if (t && !safeStorage.isEncryptionAvailable()) throw new Error('This computer has no safe place to keep the sign-in')
      if (t) fs.writeFileSync(tokenFile, safeStorage.encryptString(t)); else fs.rmSync(tokenFile, { force: true })
      this.known = t
    },
  }
  const github = connectGitHub({ fetch: (url, o) => net.fetch(url, o), fetchOnce, store: token })

  const downloads = keepDownloads({
    folder: path.join(app.getPath('userData'), 'downloads'), fetch: github.file,
    tell: (p, got) => { for (const w of BrowserWindow.getAllWindows()) w.webContents.send('download', p, got) },
  })

  const roots = new Set()
  const root = (r) => { if (!roots.has(r)) throw new Error('Unknown repository'); return r }

  let writes = 0
  const handlers = {
    ready(e) {
      const { win, st } = of(e)
      st.ready = true
      if (st.wantShow && !st.file) reveal(win)
      return { file: st.file, version: app.getVersion(), waiting: !st.wantShow }
    },
    /** First frame is on screen: show the window now, so it never flashes empty. */
    shown(e) { const { win, st } = of(e); if (st.wantShow && !win.isVisible()) reveal(win) },
    async open(e, file) {
      const { win } = of(e)
      if (!file) {
        const r = await dialog.showOpenDialog(win, { properties: ['openFile'], filters: [{ name: '3D models and zips', extensions: [...EXT, 'zip'] }] })
        if (r.canceled) return null
        file = r.filePaths[0]
      }
      if (!(isModel(file) || isZip(file)) || !fs.existsSync(file)) throw new Error('Not a model file this app can open')
      return file
    },
    async read(e, file, main) {
      const { win, st } = of(e)
      if (!isModel(file)) throw new Error('Not a model file')
      if (main) assign(win, file); else st.allowed.add(path.dirname(file))
      const s = await fsp.stat(file)
      return { data: await git.smudge(path.dirname(file), await fsp.readFile(file)), mtime: s.mtimeMs, size: s.size }
    },
    async readSibling(e, file, rel) {
      const { st } = of(e), p = path.resolve(path.dirname(file), rel)
      try { return await fsp.readFile(allow(st, p)) } catch (err) {
        const repo = st.allowed.has(path.dirname(file)) && /\.(mtl|bin|png|jpe?g|webp|tga|bmp|gif|ktx2)$/i.test(p) ? await git.info(file) : null
        const r = repo?.ok ? path.relative(repo.root, p) : '..'
        if (r.startsWith('..') || path.isAbsolute(r)) throw err
        return fsp.readFile(p)
      }
    },
    async history(_e, file) { const h = await git.history(file); if (h.repo.ok) roots.add(h.repo.root); return h },
    models: (_e, file) => { if (!isModel(file)) throw new Error('Not a model file'); return git.models(file, EXT) },
    changes: (_e, file) => { if (!isModel(file)) throw new Error('Not a model file'); return git.changes(file, EXT) },
    blob: (_e, r, sha, local) => git.blob(root(r), sha, !!local),
    blobSibling: (_e, r, rev, p, rel) => git.sibling(root(r), rev, p, rel),
    async folder(_e, file) {
      const dir = path.dirname(file)
      const names = (await fsp.readdir(dir)).filter(isModel)
      return names.sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })).map((n) => path.join(dir, n))
    },
    async cacheGet(_e, key) { try { return await fsp.readFile(cachePath(key)) } catch { return null } },
    async cachePut(_e, key, data) {
      const p = cachePath(key)
      await fsp.mkdir(path.dirname(p), { recursive: true })
      // Written aside first, so that a crash or a second window never leaves half a file.
      const aside = `${p}.${process.pid}.${++writes}`
      await fsp.writeFile(aside, Buffer.from(data))
      await fsp.rename(aside, p)
    },
    /** Which of these are in the cache. */
    async cacheHas(_e, keys) {
      const have = new Map()
      for (const d of new Set(keys.map((k) => path.dirname(cachePath(k))))) have.set(d, new Set(await fsp.readdir(d).catch(() => [])))
      return keys.map((k) => have.get(path.dirname(cachePath(k))).has(k))
    },
    async saveImage(e, name, data) {
      const { win } = of(e)
      const r = await dialog.showSaveDialog(win, { defaultPath: path.join(app.getPath('pictures'), name), filters: [{ name: 'PNG image', extensions: ['png'] }] })
      if (r.canceled) return null
      await fsp.writeFile(r.filePath, Buffer.from(data))
      return r.filePath
    },
    copyImage(_e, data) { clipboard.writeImage(nativeImage.createFromBuffer(Buffer.from(data))) },
    reveal(_e, file) { shell.showItemInFolder(path.normalize(file)) },
    makeDefault() {
      // Windows only lets the person choose a default; this opens Facet's own page there.
      if (process.platform === 'win32') return shell.openExternal('ms-settings:defaultapps?registeredAppUser=Facet').catch(() => shell.openExternal('ms-settings:defaultapps'))
    },
    settings: () => ({ keepWarm: settings.keepWarm }),
    setSettings(_e, s) { if (typeof s.keepWarm === 'boolean') settings.keepWarm = s.keepWarm; persist(); updateTray() },
    newWindow(_e, file) { openFile(file && isModel(file) ? file : null) },
    titleBar(e, dark) {
      const { win } = of(e)
      nativeTheme.themeSource = dark ? 'dark' : 'light'
      try { win.setTitleBarOverlay({ color: '#00000000', symbolColor: dark ? '#c9ced6' : '#30343a', height: 44 }) } catch { /* no overlay here */ }
    },
    openUrl(_e, url) { if (!url.startsWith('https://github.com/')) throw new Error('Not allowed'); return shell.openExternal(url) },
    github: (_e, p, accept, query) => github.request(p, accept, query),
    /** A token of the newer kind is made for chosen repositories; any other sign-in reaches all of them. */
    githubSignedIn: () => { const t = token.get(); return t ? (t.startsWith('github_pat_') ? 'chosen' : 'all') : false },
    async githubSignIn(_e, typed) {
      const t = typed ?? (await git.githubToken())
      if (!t) throw new Error('Git on this computer is not signed in to GitHub. Paste a token instead.')
      return github.signIn(t)
    },
    githubSignOut: () => token.set(null),
    githubLfs: (_e, name, oid, size) => github.lfs(name, oid, size),
    download: (_e, p) => downloads.get(p),
    stopDownload: (_e, p) => downloads.stop(p),
    part(_e, source, start, length) {
      const file = downloads.fileOf(source) ?? path.resolve(source)
      if (!downloads.fileOf(source) && !isZip(file)) throw new Error('Not a zip')
      return downloads.part(file, start, length)
    },
    /** A model from GitHub or a zip: no file of this window is watched, and a file opened next gets a window of its own. */
    showing(e, name) {
      const { win, st } = of(e)
      st.unwatch?.(); st.unwatch = null
      st.file = name
      win.setTitle(name + ' - Facet')
    },
    fullscreen(e) { const { win } = of(e); win.setFullScreen(!win.isFullScreen()) },
  }
  const cachePath = (key) => {
    if (!/^[\w.-]{8,200}$/.test(key)) throw new Error('Bad cache key')
    return path.join(app.getPath('userData'), 'thumbs', key.slice(0, 2), key)
  }
  for (const [k, f] of Object.entries(handlers)) ipcMain.handle(k, f)

  function updateTray() {
    if (settings.keepWarm && !tray && process.platform === 'win32') {
      tray = new Tray(path.join(__dirname, '..', 'packaging', 'tray.png'))
      tray.setToolTip('Facet')
      tray.on('click', () => openFile(null))
      tray.setContextMenu(Menu.buildFromTemplate([
        { label: 'Open Facet', click: () => openFile(null) },
        { label: 'Quit', click: () => { quitting = true; app.quit() } },
      ]))
    } else if (!settings.keepWarm && tray) { tray.destroy(); tray = null }
  }

  app.on('second-instance', (_e, argv, cwd) => openFile(fileFromArgs(argv, cwd)))
  app.on('window-all-closed', () => { if (!settings.keepWarm || quitting) app.quit() })
  app.on('before-quit', () => { quitting = true })

  Menu.setApplicationMenu(null)
  const first = fileFromArgs(process.argv, process.cwd())
  app.whenReady().then(() => {
    protocol.handle('facet', (req) => {
      const p = path.normalize(path.join(DIST, decodeURIComponent(new URL(req.url).pathname)))
      if (!p.startsWith(DIST)) return new Response('', { status: 403 })
      return net.fetch(pathToFileURL(p).toString())
    })
    openFile(first)
    updateTray()
    // Pictures that earlier versions made, which nothing reads any more.
    fsp.rm(path.join(app.getPath('userData'), 'thumbs', 't5'), { recursive: true, force: true }).catch(() => {})
  })
}
