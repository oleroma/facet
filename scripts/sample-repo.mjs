// Builds a small git repository with a mechanical part that evolves over several commits.
//   node scripts/sample-repo.mjs <folder>
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync, existsSync } from 'node:fs'
import { join, resolve } from 'node:path'
import * as T from 'three'
import Module from 'manifold-3d'

const dir = resolve(process.argv[2] ?? 'facet-sample')
if (existsSync(dir)) throw new Error(dir + ' already exists')
mkdirSync(dir, { recursive: true })
const git = (...a) => execFileSync('git', ['-c', 'user.name=Mara Lind', '-c', 'user.email=mara@example.com', ...a], { cwd: dir, env: { ...process.env, GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date } })
let date = '2026-11-02T09:00:00+01:00'

const wasm = await Module()
wasm.setup()
const { Manifold } = wasm
const box = (w, d, h, x, y, z) => Manifold.cube([w, d, h], true).translate([x, y, z])
const cyl = (r, h, x, y, z, n = 64, axis = 'z') => { const c = Manifold.cylinder(h, r, r, n, true); return (axis === 'x' ? c.rotate([0, 90, 0]) : c).translate([x, y, z]) }
const slab = (w, d, h, r) => Manifold.hull([-1, 1].flatMap((x) => [-1, 1].map((y) => cyl(r, h, x * (w / 2 - r), y * (d / 2 - r), h / 2))))

function bracket(o) {
  let b = slab(80, 50, 8, 8).add(cyl(14, o.boss + 1, 0, 0, 7 + (o.boss + 1) / 2, 96))
  if (o.ribs) for (const s of [-1, 1]) b = b.add(box(22, 5, 15, s * 21, 0, 14.5))
  b = b.subtract(cyl(o.bore, 90, 0, 0, 20, 72))
  for (const [x, y] of o.holes) b = b.subtract(cyl(3.2, 30, x, y, 4, 40))
  if (o.slot) b = b.subtract(Manifold.hull([cyl(3, 30, -8, 18.5, 4, 32), cyl(3, 30, 8, 18.5, 4, 32)]))
  if (o.grub) b = b.subtract(cyl(1.6, 40, 20, 0, 8 + o.boss - 5, 32, 'x'))
  const m = b.getMesh(), g = new T.BufferGeometry()
  g.setAttribute('position', new T.BufferAttribute(m.vertProperties, m.numProp)); g.setIndex(new T.BufferAttribute(m.triVerts, 1))
  return g
}
function stl(g) {
  const p = (g.index ? g.toNonIndexed() : g).getAttribute('position'), n = p.count / 3
  const buf = Buffer.alloc(84 + n * 50)
  buf.write('bracket'); buf.writeUInt32LE(n, 80)
  // Round to a tenth of a micron, as CAD exporters effectively do.
  for (let i = 0; i < n; i++) for (let k = 0; k < 9; k++) buf.writeFloatLE(Math.round(p.array[i * 9 + k] * 1e4) / 1e4, 84 + i * 50 + 12 + k * 4)
  return buf
}
const H = [[-32, -17], [32, -17], [-32, 17], [32, 17]]
const steps = [
  ['First plate and boss', { boss: 16, bore: 7, holes: [] }],
  ['Add mounting holes', { boss: 16, bore: 7, holes: H }],
  ['Raise boss for the longer bearing', { boss: 22, bore: 7, holes: H }],
  ['Stiffening ribs', { boss: 22, bore: 7, holes: H, ribs: 1 }],
  ['Cable slot', { boss: 22, bore: 7, holes: H, ribs: 1, slot: 1 }],
  ['Nudge front right hole by 0.3 mm to match the frame', { boss: 22, bore: 7, holes: [H[0], [32.3, -17], H[2], H[3]], ribs: 1, slot: 1 }],
  ['Open bore to 8 mm, add grub screw', { boss: 22, bore: 8, holes: [H[0], [32.3, -17], H[2], H[3]], ribs: 1, slot: 1, grub: 1 }],
]
date = '2026-11-02T09:00:00+01:00'; git('init', '-q', '-b', 'main')
steps.forEach(([msg, o], i) => {
  writeFileSync(join(dir, i < 3 ? 'bracket.stl' : 'bracket-v2.stl'), stl(bracket(o)))
  date = `2026-${i < 4 ? 11 : 12}-${String([3, 5, 12, 26, 4, 15, 21][i]).padStart(2, '0')}T1${i}:20:00+01:00`
  if (i === 3) git('rm', '-q', '--cached', 'bracket.stl'), execFileSync('rm', [join(dir, 'bracket.stl')])
  git('add', '-A'); git('commit', '-q', '-m', msg)
})
// An organic mesh with a smooth, small sculpting edit, to show vertex level changes.
const knot = new T.IcosahedronGeometry(20, 40), P = knot.getAttribute('position'), v = new T.Vector3()
const sculpt = (amt) => { const g = knot.clone(), p = g.getAttribute('position'); for (let i = 0; i < p.count; i++) { v.fromBufferAttribute(P, i); let k = 1 + 0.12 * Math.sin(v.x * 0.22) * Math.cos(v.y * 0.19 + 1) + 0.05 * Math.sin(v.z * 0.5); const d = v.distanceTo(new T.Vector3(9, 14, 11)); k += amt * Math.exp(-d * d / 16); const e = v.distanceTo(new T.Vector3(-14, 4, 13)); k -= amt * 0.6 * Math.exp(-e * e / 9); v.multiplyScalar(k); p.setXYZ(i, v.x, v.y, v.z) } return g }
;[['Blob base mesh', 0], ['Sculpt: raise the brow, press the cheek', 0.03], ['Sculpt: go further', 0.12]].forEach(([m, a], i) => { writeFileSync(join(dir, 'blob.stl'), stl(sculpt(a))); date = `2026-12-1${i}T12:00:00+01:00`; git('add', '-A'); git('commit', '-q', '-m', m) })
// Leave an uncommitted edit in the working folder.
writeFileSync(join(dir, 'bracket-v2.stl'), stl(bracket({ boss: 22, bore: 8, holes: [H[0], [32.3, -17], H[2], H[3]], ribs: 1, slot: 1, grub: 1 })))
console.log('Sample repository written to ' + dir)
