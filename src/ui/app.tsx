import { useEffect, useRef, useState } from 'preact/hooks'
import { computed, signal } from '@preact/signals'
import {
  Blend, Box, Camera, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Columns2, Copy, Crosshair, Eye, FolderOpen, GitBranch, GitCommitHorizontal, Grid3x3, House, History as HistoryIcon, Image as ImageIcon, Layers, Maximize, Moon,
  Move3d, PanelLeft, PanelRight, RotateCcw, Ruler, Scissors, SlidersHorizontal, SplitSquareHorizontal, Sun, Thermometer, Triangle, X, Zap, CircleAlert, Spline, Expand, ExternalLink, FolderKey, FolderGit2,
} from 'lucide-preact'
import * as st from '../store'
import { set, settings } from '../store'
import { host, type Revision } from '../host'
import { noiseFloor } from '../engine/diff'
import { HOME, Viewer, type Mode, type Shade } from '../view/viewer'
import { Overlay, kindName, points } from './overlay'
import { ago, bytes, Checks, int, num, Seg, Slider, Tip, Toggle } from './bits'
import { addRepository, GitHubWindow, back as githubBack, openGitHub, pages as githubPages } from './github'
import { choosing, goFind, TreePanel } from './tree'
import { closeMatch, Match } from './match'
import { isLocal } from '../files'
import { reread } from '../shelf'
import { Grip, panelWidths } from './grip'
import type { Panel } from './place'
import { onGitHub, placeOf, refName } from '../github'
import { inZip, labelOf } from '../archive'
import { thumbs } from '../thumbs'
import type { Facts } from '../workers/thumbs'

const MODES: [Mode, string, any, string][] = [
  ['changes', 'Changes', Zap, 'New version, with added material in green and removed material in red'],
  ['heat', 'Heatmap', Thermometer, 'Distance between the two surfaces as a colour scale'],
  ['overlay', 'Overlay', Layers, 'Both versions in the same space'],
  ['swipe', 'Swipe', SplitSquareHorizontal, 'Drag a line between old and new'],
  ['side', 'Side by side', Columns2, 'Two views that move together'],
  ['morph', 'Morph', Blend, 'Watch the old shape turn into the new one'],
  ['blink', 'Blink', Eye, 'Switch back and forth, so differences jump out'],
]
const SHADES: [Shade, string][] = [['original', 'Original'], ['studio', 'Studio'], ['clay', 'Clay'], ['metal', 'Metal'], ['zebra', 'Zebra'], ['normals', 'Normals'], ['flat', 'Flat'], ['xray', 'X-ray']]

const small = signal(st.SMALL.matches)
st.SMALL.addEventListener('change', () => { small.value = st.SMALL.matches; if (small.value) st.panel.value = { ...st.panel.value, view: false, tree: false } })
/** Windows without room for the picture and three panels: the repository and the view settings take turns. */
const NARROW = matchMedia('(max-width: 1100px)')
const makeRoom = () => { if (NARROW.matches && st.panel.value.view && st.panel.value.tree) st.panel.value = { ...st.panel.value, view: false } }
NARROW.addEventListener('change', makeRoom)
makeRoom()

/** The panels to show. On a small screen the repository lies over the picture, and below it there is room for one, the last one asked for. */
const shown = computed<st.Panels>(() => {
  const p = st.panel.value, has = !!st.model.value
  const tree = p.tree && hasTree(), view = has && p.view
  return { tree, view, history: has && p.history && !(small.value && view) }
})
/** On a small screen the panel is also the way to open something. */
function hasTree() { return !!st.tree.value || !!st.opening.value || small.value }

/** What the Back gesture and Esc close, from the front layer to the back. */
function closeTop(): (() => void) | null {
  if (githubPages.value) return githubBack
  if (st.choosing.value) return closeMatch
  if (small.value && shown.value.tree) return choosing.value && st.tree.value ? () => { choosing.value = false } : () => toggle('tree')
  if (st.tool.value !== 'none') return measure
  if (small.value && shown.value.view) return () => toggle('view')
  if (st.comparing.value) return st.stopCompare
  return null
}

export function App() {
  const canvas = useRef<HTMLCanvasElement>(null)
  const stage = useRef<HTMLDivElement>(null)
  const [up, setUp] = useState(false)
  const [err, setErr] = useState('')
  const [drag, setDrag] = useState(false)
  useEffect(() => {
    try {
      const v = new Viewer(canvas.current!, stage.current!)
      st.setViewer(v)
      ;(window as any).viewer = v
      setUp(true)
    } catch { setErr(host.phone ? 'This phone could not start WebGL 2, which Facet needs to draw. Updating Android System WebView may fix it.' : 'This computer could not start WebGL 2, which Facet needs to draw. Updating the graphics driver usually fixes it.'); host.shown(); return }
    host.onTouchpad?.((fingers, keys) => st.viewer.controls.touchpad(fingers, keys))
    host.onFile((f) => { if (f) st.open(f); else st.goHome() })
    host.onChanged((f) => { if (f === st.file.value) st.openFile(f, true) })
    host.phone?.onBack(() => closeTop()?.())
    host.phone?.onError((t) => st.say(t, true))
    host.ready().then((r) => { if (r.file) st.open(r.file); else if (!r.waiting) st.goHome() })
    const over = (e: DragEvent) => { e.preventDefault(); setDrag(true) }
    const drop = (e: DragEvent) => {
      e.preventDefault(); setDrag(false)
      const f = e.dataTransfer?.files[0]
      if (!f) return
      const p = host.pathOf(f)
      // Dropping with Ctrl held compares with the open model instead of replacing it.
      if (e.ctrlKey && st.file.value) st.compareWith(p); else st.open(p)
    }
    const out = (e: DragEvent) => { if (!e.relatedTarget) setDrag(false) }
    addEventListener('dragover', over); addEventListener('drop', drop); addEventListener('dragleave', out)
    addEventListener('keydown', keys); addEventListener('keyup', keyUp)
    addEventListener('blur', () => hold(false))
    addEventListener('focus', st.refreshTree)
    addEventListener('storage', reread)
  }, [])
  const closes = !!closeTop()
  useEffect(() => { host.phone?.handlesBack(closes) }, [closes])
  const s = settings.value
  useEffect(() => { document.documentElement.dataset.theme = s.dark ? 'dark' : 'light'; host.titleBar(s.dark) }, [s.dark])
  const has = !!st.model.value
  const p = shown.value
  const open = (['tree', 'view', 'history'] as Panel[]).filter((k) => p[k])
  return (
    <div style={panelWidths(open)} class={`app ${has && st.comparing.value ? 'comparing' : ''} ${p.history || p.view ? 'with-panel' : ''}`}>
      <Title />
      {p.tree && small.value && <div class="shade" onClick={() => toggle('tree')} />}
      {p.tree && <TreePanel pick={pickFile} />}
      <main>
        <canvas ref={canvas} />
        <div class="stage" ref={stage} />
        {up && has && <Overlay />}
        {has && <Rail />}
        {has && st.comparing.value && <CompareBar />}
        {has && <Dock />}
        {has && <div class={s.section !== 'off' ? 'cut-open' : ''}><Corner /></div>}
        {!has && !st.busy.value && !err && <Empty />}
        {err && <div class="empty"><CircleAlert size={28} /><p>{err}</p></div>}
        {st.busy.value && <div class="busy" role="status"><span>{st.busy.value.text}</span><i style={{ '--p': st.busy.value.p }} class={st.busy.value.p ? '' : 'run'} /></div>}
        {st.toast.value && <div class={`toast ${st.toast.value.bad ? 'bad' : ''}`} role="alert">{st.toast.value.bad && <CircleAlert size={16} />}{st.toast.value.text}<button aria-label="Dismiss" onClick={() => { st.toast.value = null }}><X size={14} /></button></div>}
        {drag && !host.phone && <div class="drop">{has ? 'Drop to open. Hold Ctrl to compare with the open model.' : 'Drop to open'}</div>}
      </main>
      {p.view && <ViewPanel />}
      {p.history && <HistoryPanel />}
      {!small.value && open.map((k) => <Grip key={k} panel={k} open={open} />)}
      <Match />
      <GitHubWindow />
    </div>
  )
}

const hold = (v: boolean) => { if (st.holdOld.value !== v && (st.comparing.value || !v)) { st.holdOld.value = v; if (st.viewer) { st.viewer.holdOld = v; st.viewer.invalidate(true) } } }
function keyUp(e: KeyboardEvent) {
  if (e.code === 'Space') hold(false)
  // Letting go of Alt after turning the view with it would move the focus to the window's menu.
  if (e.key === 'Alt' && settings.value.turnKeys.includes('alt')) e.preventDefault()
}
const letter = (e: KeyboardEvent) => (e.key.length === 1 && e.key > '~' && /^(Key|Digit)/.test(e.code) ? e.code.slice(-1) : e.key).toLowerCase()
function keys(e: KeyboardEvent) {
  const t = e.target as HTMLElement
  if (e.ctrlKey && letter(e) === 'o') { e.preventDefault(); pickFile(); return }
  if (e.ctrlKey && e.shiftKey && letter(e) === 'c') { e.preventDefault(); st.snapshot(true, 1); return }
  if (e.key === 'F11') { host.fullscreen(); return }
  if (githubPages.value) { if (e.key === 'Escape') githubBack(); return }
  if (st.choosing.value) { if (e.key === 'Escape') closeMatch(); return }
  if (e.ctrlKey && letter(e) === 'f') { e.preventDefault(); if (st.tree.value) { if (!shown.value.tree) toggle('tree'); goFind() } return }
  if (e.ctrlKey || e.metaKey || e.altKey || !st.model.value) return
  const kind = t.tagName === 'INPUT' ? (t as HTMLInputElement).type : ''
  // What is typed into the search is not a shortcut.
  if (kind === 'search') return
  const range = kind === 'range'
  if (range && e.key.startsWith('Arrow')) return
  const s = settings.value, k = letter(e)
  const cmp = st.comparing.value
  if (e.code === 'Space') { if (cmp) { e.preventDefault(); if (!e.repeat) hold(true) } return }
  if (cmp && /^[1-7]$/.test(k)) { setMode(MODES[+k - 1][0]); return }
  const act: Record<string, () => void> = {
    f: () => st.viewer.frame(), e: () => set({ edges: !s.edges }), w: () => set({ wire: !s.wire }), g: () => set({ grid: !s.grid }), o: () => set({ ortho: !s.ortho }), b: () => set({ bounds: !s.bounds }),
    x: () => set({ section: s.section === 'off' ? 'x' : 'off' }), m: measure, t: () => toggle('tree'), h: () => toggle('history'), v: () => toggle('view'), s: () => cycleShade(e.shiftKey ? -1 : 1),
    n: () => st.goRegion(st.picked.value + 1), p: () => st.goRegion(st.picked.value < 0 ? -1 : st.picked.value - 1),
    arrowdown: () => stepRev(1), arrowup: () => stepRev(-1), arrowright: () => st.step(1), arrowleft: () => st.step(-1),
    escape: () => closeTop()?.(),
    home: () => st.viewer.frame(false, HOME),
  }
  if (act[k]) { e.preventDefault(); act[k]() }
}
const pickFile = async () => { try { const f = await host.open(); if (f) await st.open(f) } catch (e) { st.say((e as Error).message, true) } }
const pickOther = async () => { try { const f = await host.open(); if (f) await st.compareWith(f) } catch (e) { st.say((e as Error).message, true) } }
function toggle(k: keyof st.Panels) {
  if (k === 'tree' && !hasTree()) return
  choosing.value = false
  const p = st.panel.value, on = !shown.value[k]
  if (small.value) st.panel.value = { history: k === 'history' ? on : p.history, view: k === 'view' && on, tree: k === 'tree' && on }
  else if (NARROW.matches && on && k !== 'history') st.panel.value = { ...p, view: k === 'view', tree: k === 'tree' }
  else st.panel.value = { ...p, [k]: on }
}
const measure = () => { const on = st.tool.value === 'measure'; st.tool.value = on ? 'none' : 'measure'; points.value = [] }
const cycleShade = (d: number) => { const l = SHADES.filter(([x]) => x !== 'original' || st.model.value?.scene).map((x) => x[0]); setShade(l[(l.indexOf(settings.value.shade) + d + l.length) % l.length]) }
const blended = (m: Mode) => !['swipe', 'side', 'blink'].includes(m)
function setMode(m: Mode) {
  const s = settings.value
  // Half the width needs more distance to show the same; stacked halves of a tall screen fit as they are.
  if (m !== s.mode && (m === 'side' || s.mode === 'side') && !st.viewer.stacked) { const c = st.viewer.controls; c.go({ dist: c.dist * (m === 'side' ? 1.55 : 1 / 1.55) }) }
  set({ mode: m, ...(s.shade === 'original' && blended(m) ? { shade: 'studio' as Shade } : {}), ...(m === 'morph' || m === 'overlay' ? { blend: 0.5 } : {}) })
}
function setShade(shade: Shade) { set({ shade, ...(shade === 'original' && st.comparing.value && blended(settings.value.mode) ? { mode: 'swipe' as Mode } : {}) }) }
function stepRev(d: number) {
  const l = st.revisions.value
  if (!l.length) return
  const i = l.findIndex((r) => r.hash === st.oldId.value)
  const j = i < 0 ? (d > 0 ? 0 : -1) : i + d
  if (j < 0) st.stopCompare()
  else if (j < l.length) { st.compare(l[j].hash); document.getElementById('rev-' + l[j].hash)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }) }
}

function Title() {
  const p = shown.value
  const f = st.file.value, r = st.repo.value, s = settings.value
  return (
    <header>
      <span class="mark" aria-hidden="true"><svg viewBox="0 0 24 24" width="20" height="20"><path d="M12 2 21 7v10l-9 5-9-5V7z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" /><path d="M12 12v10l9-5V7z" fill="var(--add)" /><path d="M12 12 3 7v10l9 5z" fill="var(--del)" /></svg></span>
      {hasTree() && <button class={`ico ${p.tree ? 'on' : ''}`} aria-pressed={p.tree} aria-label="Models in this repository" title="Models in this repository (T)" onClick={() => toggle('tree')}><PanelLeft size={16} /></button>}
      {!small.value && <><button class="ghosty" onClick={pickFile} title="Open a model (Ctrl+O)"><FolderOpen size={15} /><span>Open</span></button>
      <button class="ghosty" onClick={openGitHub} title="Open a model from GitHub"><FolderGit2 size={15} /><span>GitHub</span></button></>}
      <div class="crumb">
        {f && <><strong title={f}>{st.base(f)}</strong>
          {r?.ok && <span class="branch"><GitBranch size={13} />{r.branch}</span>}
          {st.dirty.value && <span class="dirty">Uncommitted changes</span>}
          {small.value && <Whence />}</>}
      </div>
      <nav>
        {st.siblings.value.length > 1 && <span class="folder"><button aria-label="Previous model in this folder" title="Previous model in this folder (←)" onClick={() => st.step(-1)}><ChevronLeft size={16} /></button>{st.siblings.value.indexOf(f!) + 1} of {st.siblings.value.length}<button aria-label="Next model in this folder" title="Next model in this folder (→)" onClick={() => st.step(1)}><ChevronRight size={16} /></button></span>}
        <button class="ico theme" aria-label={s.dark ? 'Light theme' : 'Dark theme'} title={s.dark ? 'Light theme' : 'Dark theme'} onClick={() => set({ dark: !s.dark })}>{s.dark ? <Sun size={16} /> : <Moon size={16} />}</button>
        {f && <><button class={`ico ${p.view ? 'on' : ''}`} aria-pressed={p.view} aria-label="View settings" title="View settings (V)" onClick={() => toggle('view')}><SlidersHorizontal size={16} /></button>
          <button class={`ico ${p.history ? 'on' : ''}`} aria-pressed={p.history} aria-label="History" title="History (H)" onClick={() => toggle('history')}><PanelRight size={16} /></button></>}
      </nav>
    </header>
  )
}

/** Under the name on a small screen: the two versions that are compared, or where the model is from. */
function Whence() {
  if (st.comparing.value) return <small class="pair"><em class="old">{st.sideName(st.oldId.value!)}</em><ChevronRight size={12} /><em class="new">{st.sideName(st.newId.value)}</em></small>
  const f = st.file.value!, r = st.repo.value
  const from = inZip(f) ? labelOf(f) : onGitHub(f) ? `${placeOf(f).repo.split('/')[1]}, ${refName(placeOf(f).ref)}` : r?.ok ? r.branch : ''
  return from ? <small>{from}</small> : null
}

function Empty() {
  const way = st.opening.value
  if (way && !way.error) return <div class="empty"><p>Opening {way.name}</p></div>
  if (small.value && shown.value.tree) return null
  if (st.tree.value) return <div class="empty"><Box size={28} /><p>Choose a model from the list.</p>{!shown.value.tree && <button class="primary" onClick={() => toggle('tree')}>Show the list</button>}</div>
  return (
    <div class="empty">
      <svg viewBox="0 0 120 120" width="112" height="112" aria-hidden="true"><path d="M60 12 102 36v48L60 108 18 84V36z" class="e0" /><path d="M60 60v48l42-24V36z" class="e1" /><path d="M60 60 18 36v48l42 24z" class="e2" /><path d="M18 36 60 60l42-24M60 60v48" class="e0" /></svg>
      <h1>Open a 3D model</h1>
      <p>{host.phone ? 'Choose a file, or tap one in your file manager.' : 'Drop a file or a zip here, or choose one.'} If it lives in a git repository, its history appears beside it.</p>
      <button class="primary" onClick={pickFile}>Choose a file</button>
      <button class="ghosty line" onClick={openGitHub}><FolderGit2 size={15} />Open from GitHub</button>
      <small>STL, OBJ, GLB, glTF, PLY, 3MF, FBX, DAE, OFF, 3DS, AMF, WRL</small>
    </div>
  )
}

function Rail() {
  const s = settings.value
  return (
    <div class="rail">
      <Tip t="Home view" k="Home" click={() => st.viewer.frame(false, HOME)}><House size={18} /></Tip>
      <Tip t="Fit to view" k="F" click={() => st.viewer.frame()}><Maximize size={18} /></Tip>
      <Tip t={s.ortho ? 'Perspective' : 'Orthographic'} k="O" on={s.ortho} click={() => set({ ortho: !s.ortho })}><Box size={18} /></Tip>
      <hr />
      <Tip t="Outline edges" k="E" on={s.edges} click={() => set({ edges: !s.edges })}><Spline size={18} /></Tip>
      <Tip t="Wireframe" k="W" on={s.wire} click={() => set({ wire: !s.wire })}><Triangle size={18} /></Tip>
      <Tip t="Grid" k="G" on={s.grid} click={() => set({ grid: !s.grid })}><Grid3x3 size={18} /></Tip>
      <Tip t="Dimensions" k="B" on={s.bounds} click={() => set({ bounds: !s.bounds })}><Move3d size={18} /></Tip>
      <hr />
      <Tip t="Cut open" k="X" on={s.section !== 'off'} click={() => set({ section: s.section === 'off' ? 'x' : 'off' })}><Scissors size={18} /></Tip>
      <Tip t="Measure" k="M" on={st.tool.value === 'measure'} click={measure}><Ruler size={18} /></Tip>
      <Tip t="Save picture" click={() => st.snapshot(false)}><Camera size={18} /></Tip>
      <Tip t="Copy picture" k="Ctrl Shift C" click={() => st.snapshot(true, 1)}><Copy size={18} /></Tip>
      {host.phone && <Tip t="Full screen" click={() => host.fullscreen()}><Expand size={18} /></Tip>}
    </div>
  )
}

function Shades() {
  const s = settings.value
  return (
    <div class="bar shades" role="radiogroup" aria-label="Shading">
      {SHADES.filter(([k]) => k !== 'original' || st.model.value!.scene).map(([k, n]) => <button role="radio" aria-checked={s.shade === k} onClick={() => setShade(k)}><i class={`ball b-${k}`} />{n}</button>)}
    </div>
  )
}

function Dock() {
  const s = settings.value
  const cutting = s.section !== 'off'
  return (
    <div class="dock">
      {cutting && (
        <div class="bar cut">
          <Seg value={s.section as 'x'} items={[['x', 'X'], ['y', 'Y'], ['z', 'Z']]} on={(v) => set({ section: v })} />
          <Slider label="Cut position" value={s.sectionAt} min={0} max={1} step={0.002} show={(v) => `${Math.round(v * 100)}%`} on={(v) => set({ sectionAt: v })} />
          <button class="ghosty" onClick={() => set({ sectionFlip: !s.sectionFlip })}>Flip</button>
        </div>
      )}
      {/* A small screen needs the room while comparing; the shading is in the View panel too. */}
      {!(small.value && st.comparing.value) && <Shades />}
    </div>
  )
}

/** On a small screen the corner shows its first lines until it is tapped. */
const brief = signal(true)
const corner = (kind: string) => ({ class: `corner ${kind} ${small.value ? 'folds' : ''} ${small.value && brief.value ? 'brief' : ''}`, onClick: () => { brief.value = !brief.value } })

/** Bottom left: what the open model is, or what changed. */
function Corner() {
  const m = st.model.value!, d = st.diff.value, s = settings.value
  if (d) return <Summary />
  const [x, y, z] = m.stats.size
  const [n, of] = st.samples.value
  return (
    <div {...corner('stats')}>
      <dl>
        <div><dt>Size</dt><dd>{num(x)} × {num(y)} × {num(z)}</dd></div>
        <div><dt>Triangles</dt><dd>{int(m.stats.triangles)}</dd></div>
        <div><dt>Vertices</dt><dd>{int(m.stats.vertices)}</dd></div>
        {m.stats.watertight ? <div><dt>Volume</dt><dd>{num(m.stats.volume)}</dd></div> : <div><dt>Open edges</dt><dd class="warn">{int(m.stats.openEdges)}</dd></div>}
      </dl>
      <span class="render" title={`${s.msaa}× multisampling, refined to ${of} samples when still. Loaded in ${Math.round(m.ms)} ms.`}><i style={{ '--p': of ? n / of : 1 }} /></span>
    </div>
  )
}

function Summary() {
  const d = st.diff.value!, r = st.regs.value, s = settings.value, mats = st.matDiff.value
  const c = d.shown, tol = s.tol
  const shape = d.maxDev > tol
  const head = d.identical ? (mats.length ? 'Same geometry, different materials' : 'No difference')
    : d.unrelated && !st.aligned.value && !d.rigid ? 'These versions share almost no geometry'
    : d.rigid ? (d.rigid.angle > 0.002 ? 'The whole model was turned and moved' : 'The whole model was moved')
    : !shape ? 'Same shape, different triangles' : `${r.length >= 200 ? 'Over 200' : r.length} ${r.length === 1 ? 'place' : 'places'} changed`
  const pct = d.shown.same
  const dv = st.model.value!.stats.volume - st.oldModel.value!.stats.volume
  const solid = st.model.value!.stats.watertight && st.oldModel.value!.stats.watertight
  return (
    <div {...corner('summary')}>
      <h2>{head}</h2>
      {shape && <p class="big">up to <b>{num(d.maxDev)}</b><small> model units</small></p>}
      {d.rigid && <p>By {d.rigid.move.map((v) => num(Math.abs(v) < d.diag * 1e-6 ? 0 : v, d.diag / 10)).join(', ')}{d.rigid.angle > 0.002 && `, ${num((d.rigid.angle * 180) / Math.PI, 1)}°`}</p>}
      {(d.rigid || d.unrelated) && !st.aligned.value && <button class="ghosty line" onClick={() => st.compare(st.oldId.value!, st.newId.value, { align: true })}><Crosshair size={14} />Line them up</button>}
      {st.aligned.value && <button class="ghosty line on" onClick={() => st.compare(st.oldId.value!, st.newId.value)}><Crosshair size={14} />Lined up. Undo</button>}
      {!d.identical && (
        <ul class="tally">
          <li class="add"><b>{int(c.added)}</b> new faces</li><li class="del"><b>{int(c.removed)}</b> removed</li><li class="mod"><b>{int(c.moved)}</b> moved</li><li><b>{pct >= 0.9995 && pct < 1 ? '>99.9' : (pct * 100).toFixed(1)}%</b> unchanged</li>
        </ul>
      )}
      {d.noise > 0 && tol >= d.noise * 0.999 && <p title="The model was exported with other triangles. Curved surfaces differ by about this much without any change to the design.">Ignoring up to {num(d.noise)}, from new triangles</p>}
      {solid && Math.abs(dv) > st.model.value!.stats.volume * 1e-7 && <p>Volume {dv > 0 ? '+' : '−'}{num(Math.abs(dv))}</p>}
      {mats.slice(0, 4).map((m) => <p class="mat"><b>{m.name}</b> {m.what}</p>)}
      {mats.length > 4 && <p class="mat">and {mats.length - 4} more materials</p>}
      {s.mode === 'heat' && shape && <Scale />}
      {r.length > 0 && (
        <div class="walk" onClick={(e) => e.stopPropagation()}>
          <button class="ico" aria-label="Previous change" title="Previous change (P)" onClick={() => st.goRegion(st.picked.value < 0 ? -1 : st.picked.value - 1)}><ChevronUp size={16} /></button>
          <button class="ico" aria-label="Next change" title="Next change (N)" onClick={() => st.goRegion(st.picked.value + 1)}><ChevronDown size={16} /></button>
          <span>{st.picked.value >= 0 ? `${kindName(r[st.picked.value])}, up to ${num(r[st.picked.value].maxDev)}` : 'Step through the changes'}</span>
        </div>
      )}
    </div>
  )
}

function Scale() {
  const s = settings.value
  const t = [1, 0.5, 0.25].map((f) => f * s.range)
  return (
    <div class={`scale ${s.heatSigned ? 'signed' : ''}`}>
      <i />
      <div>{(s.heatSigned ? [-t[0], 0, t[0]] : [0, t[1], t[0]]).map((v) => <span>{v > 0 && s.heatSigned ? '+' : v < 0 ? '−' : ''}{num(Math.abs(v), s.range)}</span>)}</div>
    </div>
  )
}

function CompareBar() {
  const s = settings.value, d = st.diff.value!
  const label = (id: string | null) => (id ? st.sideName(id) : '')
  const [play, setPlay] = useState(false)
  useEffect(() => {
    if (!play || s.mode !== 'morph') return
    let on = true, t0 = performance.now()
    const f = (t: number) => { if (!on) return; const x = ((t - t0) / 1600) % 2; set({ blend: x < 1 ? ease(x) : ease(2 - x) }); requestAnimationFrame(f) }
    requestAnimationFrame(f)
    return () => { on = false }
  }, [play, s.mode])
  const lo = d.diag * 1e-6, hi = Math.max(d.maxDev, d.diag * 1e-4)
  return (
    <div class="compare">
      <div class="bar modes" role="radiogroup" aria-label="How to compare">
        {MODES.map(([k, n, I, t], i) => <button role="radio" aria-checked={s.mode === k} title={`${t} (${i + 1})`} onClick={() => setMode(k)}><I size={15} /><span>{n}</span></button>)}
        <button class="close" aria-label="Stop comparing" title="Stop comparing (Esc)" onClick={st.stopCompare}><X size={16} /></button>
      </div>
      <div class="bar tune">
        <button class={`ghosty line peek ${st.holdOld.value ? 'on' : ''}`} onPointerDown={() => hold(true)} onPointerUp={() => hold(false)} onPointerCancel={() => hold(false)} onPointerLeave={() => hold(false)}>Hold for old</button>
        <span class="pair"><em class="old">{label(st.oldId.value)}</em><ChevronRight size={13} /><em class="new">{label(st.newId.value)}</em></span>
        {(s.mode === 'morph' || s.mode === 'overlay') && <Slider label={s.mode === 'morph' ? 'Old to new' : 'Mix'} value={s.blend} min={0} max={1} step={0.005} show={(v) => `${Math.round(v * 100)}%`} on={(v) => { setPlay(false); set({ blend: v }) }} />}
        {s.mode === 'morph' && <button class={`ghosty ${play ? 'on' : ''}`} onClick={() => setPlay(!play)}>{play ? 'Stop' : 'Play'}</button>}
        {(s.mode === 'changes' || s.mode === 'heat') && <Slider label="Exaggerate" value={s.exaggerate} min={1} max={100} log reset={1} show={(v) => (v < 1.02 ? 'Off' : `×${v < 10 ? v.toFixed(1) : Math.round(v)}`)} on={(v) => set({ exaggerate: v < 1.02 ? 1 : v })} />}
        {blended(s.mode) && s.mode !== 'morph' && <Slider label="Unchanged" value={s.fade} min={0} max={1} step={0.01} reset={1} show={(v) => `${Math.round(v * 100)}%`} on={(v) => set({ fade: v })} />}
        {s.mode === 'blink' && <Slider label="Speed" value={1400 - s.blinkMs} min={200} max={1250} show={(v) => `${((1400 - v) / 1000).toFixed(2)} s`} on={(v) => set({ blinkMs: 1400 - v })} />}
        <Slider label="Ignore below" value={Math.max(s.tol, lo)} min={lo} max={hi} log reset={noiseFloor(d)} on={st.setTolerance} />
        <span class="hint"><kbd>Space</kbd> hold for old</span>
      </div>
    </div>
  )
}
const ease = (x: number) => x * x * (3 - 2 * x)

// ---- History ------------------------------------------------------------------

function HistoryPanel() {
  const [tab, setTab] = useState<'history' | 'changes'>('history')
  const l = st.revisions.value, r = st.repo.value, regs = st.regs.value, cmp = st.comparing.value
  useEffect(() => { if (!cmp) setTab('history') }, [cmp])
  return (
    <aside class="history">
      <div class="tabs" role="tablist">
        <button role="tab" aria-selected={tab === 'history'} onClick={() => setTab('history')}>History{l.length > 0 && <small>{l.length}{st.truncated.value ? '+' : ''}</small>}</button>
        <button role="tab" aria-selected={tab === 'changes'} disabled={!cmp} onClick={() => setTab('changes')}>Changes{cmp && <small>{regs.length}</small>}</button>
        <button class="other" title="Compare with a file on disk" onClick={pickOther}><FolderOpen size={14} />Compare with</button>
      </div>
      {tab === 'changes' ? (
        <div class="list places">
          {regs.length ? regs.map((g, i) => (
            <button class={`place ${g.kind} ${st.picked.value === i ? 'on' : ''}`} onClick={() => st.goRegion(i)}>
              <b>{i + 1}</b><span><strong>{kindName(g)}</strong><small>{g.max.map((v, k) => num(v - g.min[k])).join(' × ')}</small></span><em>{num(g.maxDev)}</em>
              <i style={{ width: `${Math.max(3, (100 * g.maxDev) / regs[0].maxDev)}%` }} />
            </button>
          )) : <p class="note">Nothing differs by more than the limit you set.</p>}
        </div>
      ) : (
        <div class="list">
          {!r && <p class="note">Looking for git history</p>}
          {r && !r.ok && <div class="note"><HistoryIcon size={22} />{{
            'no-repo': <p>This file is not in a git repository, so it has no history to show. You can still compare it with another file.</p>,
            'no-git': <p>Git is not installed, or is not on your PATH. Install Git for Windows to see this file's history.</p>,
            'no-access': <><p>Android has not let Facet read the folders around this model. Allow it to see the model's git history, its textures and the other models beside it.</p><button class="ghosty line" onClick={() => host.phone!.askFileAccess()}><FolderKey size={15} />Allow file access</button></>,
            copy: <p>Another app handed over a copy of this model, so its folder and history are not known. Open it with Choose a file, or from the phone's own file manager.</p>,
            unsafe: <p>Git does not trust this folder because another user owns it. Run <code>git config --global --add safe.directory</code> with its path, then reopen the file.</p>,
            zip: <p>A model in a zip has no history of its own. Use Compare with to see it beside another file.</p>,
            'signed-out': <><p>GitHub shows the history of a file only after a sign-in.</p><button class="ghosty line" onClick={() => addRepository(st.slug.value ?? '', true)}>Add a token</button></>,
            failed: <p>{r.detail}</p>,
          }[r.reason!]}</div>}
          {r?.ok && !l.length && <div class="note"><GitCommitHorizontal size={22} /><p>{r.tracked === false ? 'This file has not been committed yet. Its versions will show here once it is.' : 'No commits have changed this file yet.'}</p></div>}
          {l.length > 0 && <Work />}
          <div class="revs">{l.map((x, i) => <Rev key={x.hash} r={x} i={i} last={i === l.length - 1} />)}</div>
          {st.truncated.value && <p class="note">Showing the latest {l.length} versions.</p>}
        </div>
      )}
    </aside>
  )
}

function Work() {
  const on = !st.oldId.value
  return (
    <button class={`work ${on ? 'on' : ''}`} onClick={() => st.stopCompare()}>
      <i /><span><strong>{st.dirty.value ? 'Current file' : 'Current file, committed'}</strong><small>{bytes(st.model.value!.bytes)}{st.dirty.value ? ', with uncommitted changes' : ''}</small></span>
    </button>
  )
}

function Rev({ r, i, last }: { r: Revision; i: number; last: boolean }) {
  const el = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const o = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) { st.wantThumb(i); o.disconnect() } }, { rootMargin: '900px' })
    o.observe(el.current!)
    return () => o.disconnect()
  }, [r.hash])
  const t = thumbs.value[r.hash]
  const old = st.oldId.value === r.hash, nw = st.newId.value === r.hash
  const prev = st.revisions.value[i + 1]
  const own = nw && st.oldId.value === prev?.hash
  const web = st.repo.value?.web
  return (
    <div id={'rev-' + r.hash} class={`rev ${old ? 'old' : ''} ${nw ? 'new' : ''}`} ref={el}>
      <button class="card" aria-pressed={old} onClick={() => (old && st.newId.value === st.WORK ? st.stopCompare() : st.compare(r.hash))} title="Overlay this version on the current file">
        <div class={`pic ${t ? '' : 'wait'}`}>
          {t?.url && <img src={t.url} alt="" decoding="async" draggable={false} />}
          {t && !t.url && <span><ImageIcon size={18} />{t.note ?? 'No preview'}</span>}
          {old && <em>Old</em>}{nw && <em>New</em>}
        </div>
        <div class="msg"><strong>{r.subject || 'No message'}</strong>
          <small>{r.author}, <time dateTime={r.date} title={new Date(r.date).toLocaleString()}>{ago(r.date)}</time></small>
          <div class="meta"><code>{r.hash.slice(0, 7)}</code>{r.refs.slice(0, 2).map((x) => <span class="ref">{x.replace('tag: ', '')}</span>)}<Delta t={t?.facts} />{r.from && <span title={r.from}>renamed</span>}</div>
        </div>
      </button>
      {(!last || web) && <div class="foot">
        {!last && <button class={`own ${own ? 'on' : ''}`} onClick={() => (own ? st.stopCompare() : st.compare(prev.hash, r.hash))}>{own ? 'Showing this commit' : 'What this commit changed'}</button>}
        {web && <button class="ico end" aria-label="Show this commit on GitHub" title="Show this commit on GitHub" onClick={() => host.openUrl(`${web}/commit/${r.hash}`)}><ExternalLink size={14} /></button>}
      </div>}
    </div>
  )
}
function Delta({ t }: { t?: Facts }) {
  if (!t || t.kind === 'failed') return null
  if (t.kind === 'first') return <span>first version</span>
  if (t.kind === 'same') return <span>same geometry</span>
  if (t.kind === 'topo') return <span>same shape, new triangles</span>
  return <span class="delta">{t.add > 0 && <b class="add">+{int(t.add)}</b>}{t.del > 0 && <b class="del">−{int(t.del)}</b>}{t.moved > 0 && <b class="mod">~{int(t.moved)}</b>}<span>{t.places >= 200 ? '200+' : t.places} {t.places === 1 ? 'place' : 'places'}</span></span>
}

// ---- View settings ----------------------------------------------------------------

const page = (p: { repo: string; ref: string; path: string }) => `https://github.com/${p.repo}/blob/${[p.ref, p.path].map((x) => x.split('/').map(encodeURIComponent).join('/')).join('/')}`
function ViewPanel() {
  const s = settings.value
  const [warm, setWarm] = useState(false)
  useEffect(() => { host.settings().then((x) => setWarm(x.keepWarm)) }, [])
  const T = (k: keyof typeof s, label: string, hint?: string) => <Toggle label={label} hint={hint} on={s[k] as boolean} set={(v) => set({ [k]: v } as any)} />
  const f = st.file.value!, remote = !isLocal(f), r = st.repo.value
  const web = onGitHub(f) ? page(placeOf(f)) : r?.ok && r.web && st.revisions.value[0] ? page({ repo: r.web.slice('https://github.com/'.length), ref: st.revisions.value[0].hash, path: r.rel }) : null
  const is = (l: object) => Object.entries(l).every(([k, v]) => (s as any)[k] === v)
  return (
    <aside class="view">
      <div class="tabs"><b>View</b><button class="other" onClick={() => { set({ ...st.DEFAULTS, tol: s.tol, range: s.range, dark: s.dark, mode: s.mode }) }}><RotateCcw size={13} />Reset</button></div>
      <div class="list">
        <section><h3>Look</h3>
          <Seg value={is(st.CLEAN) ? 'clean' : is(st.DETAILED) ? 'detailed' : 'own'} items={[['clean', 'Clean'], ['detailed', 'Detailed']]} on={(v) => set(v === 'clean' ? st.CLEAN : st.DETAILED)} />
          <p class="about">Clean is the fastest and shows changes only. Detailed adds shadows, corner shading and markers.</p>
          <Seg label="Antialiasing" value={s.msaa} items={[[0, 'Off'], [2, '2×'], [4, '4×'], [8, '8×']]} on={(v) => set({ msaa: v })} />
          <Seg label="Refine when still" value={s.samples} items={[[1, 'Off'], [8, '8'], [24, '24'], [64, '64']]} on={(v) => set({ samples: v })} />
          <Seg label="Resolution" value={s.scale} items={[[0.5, '50%'], [0.75, '75%'], [1, '100%'], [1.5, '150%']]} on={(v) => set({ scale: v })} />
        </section>
        <section><h3>Light</h3>
          <Seg value={s.env} items={[['studio', 'Studio'], ['soft', 'Soft'], ['contrast', 'Contrast'], ['daylight', 'Daylight']]} on={(v) => set({ env: v })} />
          <Slider label="Brightness" value={s.light} min={0} max={2.5} step={0.02} reset={1} show={(v) => v.toFixed(2)} on={(v) => set({ light: v })} />
          <Slider label="Direction" value={s.envRot} min={0} max={360} step={1} reset={0} show={(v) => `${v}°`} on={(v) => set({ envRot: v })} />
          <Slider label="Exposure" value={s.exposure} min={0.3} max={3} log reset={1} show={(v) => v.toFixed(2)} on={(v) => set({ exposure: v })} />
          <Slider label="Corner shading" value={s.ao} min={0} max={1.5} step={0.02} reset={0.7} show={(v) => (v ? v.toFixed(2) : 'Off')} on={(v) => set({ ao: v })} />
          <Slider label="Corner radius" value={s.aoRadius} min={0.02} max={0.5} log reset={0.12} show={(v) => v.toFixed(2)} on={(v) => set({ aoRadius: v })} />
          {T('shadow', 'Shadows')}
          <Seg label="Tone" value={s.tone} items={[['neutral', 'Neutral'], ['aces', 'Film'], ['agx', 'Soft'], ['none', 'Off']]} on={(v) => set({ tone: v })} />
        </section>
        <section><h3>Model</h3>
          {small.value && <Shades />}
          <div class="field"><span>Colour</span><div class="swatches">{['#b4bac4', '#e8e4dc', '#d8a679', '#7fa6c9', '#8fb58d', '#5b6069'].map((c) => <button aria-label={`Colour ${c}`} aria-pressed={s.color === c} style={{ background: c }} onClick={() => set({ color: c })} />)}<input type="color" aria-label="Another colour" value={s.color} onInput={(e) => set({ color: e.currentTarget.value })} /></div></div>
          {T('smooth', 'Smooth shading', 'Hide the facets of curved surfaces')}
          {T('edges', 'Outline edges')}
          {s.edges && <Slider label="Edge width" value={s.edgeWidth} min={0.5} max={4} step={0.1} reset={1.1} show={(v) => v.toFixed(1)} on={(v) => set({ edgeWidth: v })} />}
          {T('wire', 'Wireframe')}
          {T('backfaces', 'Mark inside-out faces', 'Paint faces seen from behind, which usually means flipped normals')}
        </section>
        <section><h3>Camera and backdrop</h3>
          <Slider label="Field of view" value={s.fov} min={10} max={90} step={1} reset={32} show={(v) => `${v}°`} on={(v) => { const c = st.viewer.controls; c.dist *= Math.tan((s.fov * Math.PI) / 360) / Math.tan((v * Math.PI) / 360); set({ fov: v }) }} />
          {T('ortho', 'Orthographic')}{T('inertia', 'Keep turning after release', 'The view glides to a stop when you let go of the mouse')}{T('grid', 'Grid')}
          <Seg label="Backdrop" value={s.bg} items={[['auto', 'Theme'], ['black', 'Black'], ['white', 'White'], ['blueprint', 'Blue']]} on={(v) => set({ bg: v })} />
          <Seg label="Up axis" value={st.model.value!.up} items={[['y', 'Y'], ['z', 'Z']]} on={(v) => { const m = st.model.value!; m.up = v; st.model.value = { ...m }; st.viewer.b!.model.up = v; const o = st.oldModel.value, d = st.diff.value; st.viewer.setModel(st.model.value, false); if (o && d) { o.up = v; st.viewer.setDiff(o, d) } }} />
        </section>
        {!host.phone && <section><h3>Trackpad</h3>
          <p class="about">Two fingers move the view and pinch to zoom. Hold a key to turn it instead.</p>
          <Checks label="Turn while holding" value={s.turnKeys} items={[['shift', 'Shift'], ['ctrl', 'Ctrl'], ['alt', 'Alt']]} on={(v) => set({ turnKeys: v })} />
          <Slider label="Speed" value={s.padSpeed} min={0.25} max={4} log reset={1} show={(v) => `${v.toFixed(2)}×`} on={(v) => set({ padSpeed: v })} />
        </section>}
        <section><h3>Differences</h3>
          <Seg label="Colours" value={s.palette} items={[['git', 'Git'], ['safe', 'Colour-blind'], ['neon', 'Neon']]} on={(v) => set({ palette: v })} />
          {T('tinyPins', 'Point out tiny changes', 'A numbered ring around changes too small to notice')}{T('pins', 'Number every change')}{T('diffEdges', 'Changed edges')}{T('diffPoints', 'Changed points')}{T('travel', 'Lines from old to new points')}{T('ghost', 'Removed material')}{T('xrayChanges', 'Show changes through the model')}
          <Toggle label="Count new triangles as changes" hint="Also show the small differences that a new export causes on curved surfaces" on={s.meshNoise} set={(v) => { set({ meshNoise: v }); if (st.oldId.value) st.compare(st.oldId.value, st.newId.value, { align: st.aligned.value }) }} />
          {T('topo', 'Re-triangulated faces', 'Faces whose triangles changed while the shape did not')}{T('heatSigned', 'Heatmap shows direction', 'Blue is inside the old surface, red is outside')}
        </section>
        <section><h3>App</h3>
          {small.value && T('dark', 'Dark theme')}
          {!remote && <button class="ghosty wide" onClick={() => host.makeDefault(st.file.value!)}>Make Facet the default viewer</button>}
          {!remote && <button class="ghosty wide" onClick={() => host.reveal(st.file.value!).catch((e) => st.say(e.message, true))}>Show file in folder</button>}
          {web && <button class="ghosty wide" onClick={() => host.openUrl(web)}>Show on GitHub</button>}
          {!host.phone && <Toggle label="Stay ready in the background" hint="Keeps one hidden window, so files open at once" on={warm} set={(v) => { setWarm(v); host.setSettings({ keepWarm: v }) }} />}
        </section>
      </div>
    </aside>
  )
}
