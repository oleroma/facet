//! Geometry preparation: welding, adjacency, normals, feature edges and statistics.

use crate::vec::*;
use std::cell::{Cell, OnceCell};
use std::collections::HashMap;

/// Triangles as a file has them.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Flat {
    /// World-space vertex positions, xyz.
    pub pos: Vec<f32>,
    /// Triangle corners.
    pub index: Vec<u32>,
    /// Normals from the file, per vertex, if it has them.
    pub nrm: Option<Vec<f32>>,
}

/// No face on the other side of a half-edge.
pub const BORDER: i32 = -1;
/// More than two faces meet at a half-edge.
pub const CROWDED: i32 = -2;
/// The half-edge belongs to a triangle collapsed to a line or a point.
pub const GONE: i32 = -3;

pub struct Topo {
    pub n_v: usize,
    pub n_t: usize,
    /// Unique positions.
    pub pos: Vec<f32>,
    /// Unique vertex of each triangle corner.
    pub idx: Vec<u32>,
    /// Opposite half-edge of each half-edge, or `BORDER`, `CROWDED` or `GONE`.
    pub twin: Vec<i32>,
    pub face_n: Vec<f32>,
    pub face_area: Vec<f32>,
    pub edges: EdgeMap,
    pub min: V3,
    pub max: V3,
    pub diag: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub vertices: usize,
    pub triangles: usize,
    pub size: V3,
    pub min: V3,
    pub max: V3,
    pub area: f64,
    pub volume: f64,
    pub watertight: bool,
    pub open_edges: usize,
    pub shells: usize,
}

#[inline(always)]
pub fn hash3(a: i32, b: i32, c: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9e37_79b1) ^ (b as u32).wrapping_mul(0x85eb_ca77) ^ (c as u32).wrapping_mul(0xc2b2_ae3d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 13)
}

pub fn table_size(n: usize) -> usize {
    (n * 2).max(16).next_power_of_two()
}

/// The next half-edge around the same triangle.
#[inline(always)]
pub fn nxt(h: usize) -> usize {
    if h % 3 == 2 { h - 2 } else { h + 1 }
}
/// The half-edge before this one around the same triangle.
#[inline(always)]
pub fn prv(h: usize) -> usize {
    if h.is_multiple_of(3) { h + 2 } else { h - 1 }
}

/// Directed half-edge lookup: which triangles have the edge u→v? Half-edge h runs from corner h to the next corner.
pub struct EdgeMap {
    head: Vec<i32>,
    next: Vec<i32>,
    mask: usize,
}

impl EdgeMap {
    fn new(idx: &[u32]) -> Self {
        let size = table_size(idx.len());
        let mut m = EdgeMap { head: vec![-1; size], next: vec![0; idx.len()], mask: size - 1 };
        for h in 0..idx.len() {
            let k = Self::hash(idx[h], idx[nxt(h)]) & m.mask;
            m.next[h] = m.head[k];
            m.head[k] = h as i32;
        }
        m
    }
    /// Keeps edges that are near each other in the file near each other in memory, which a scrambling hash does not.
    #[inline(always)]
    fn hash(u: u32, v: u32) -> usize {
        u.wrapping_mul(11).wrapping_add(v.wrapping_mul(3)) as usize
    }
    /// Every half-edge u→v.
    #[inline(always)]
    pub fn all<'a>(&'a self, idx: &'a [u32], u: u32, v: u32) -> impl Iterator<Item = usize> + 'a {
        let mut h = self.head[Self::hash(u, v) & self.mask];
        std::iter::from_fn(move || {
            while h >= 0 {
                let at = h as usize;
                h = self.next[at];
                if idx[at] == u && idx[nxt(at)] == v {
                    return Some(at);
                }
            }
            None
        })
    }
    #[inline(always)]
    pub fn find(&self, idx: &[u32], u: u32, v: u32) -> Option<usize> {
        self.all(idx, u, v).next()
    }
}

impl Topo {
    #[inline(always)]
    pub fn p(&self, v: u32) -> V3 {
        at(&self.pos, v as usize)
    }
    /// The position of a corner.
    #[inline(always)]
    pub fn corner(&self, c: usize) -> V3 {
        self.p(self.idx[c])
    }
    #[inline(always)]
    pub fn normal(&self, f: usize) -> V3 {
        at(&self.face_n, f)
    }
    pub fn length(&self, h: usize) -> f64 {
        dist(self.corner(h), self.corner(nxt(h)))
    }
    /// The largest coordinate, which sets how many digits are left for details.
    fn far(&self) -> f64 {
        self.min.iter().chain(&self.max).fold(0., |m, x| x.abs().max(m))
    }
}

struct Welded {
    pos: Vec<f32>,
    idx: Vec<u32>,
}

fn weld(flat: &Flat) -> Welded {
    const EMPTY: u32 = u32::MAX;
    let n = flat.pos.len() / 3;
    // Most formats repeat each vertex about six times, so start small and grow: a table that fits the cache is much faster.
    let mut size = table_size(n / 8);
    let mut table = vec![EMPTY; size];
    let mut map = vec![0u32; n];
    let mut out: Vec<[u32; 3]> = Vec::with_capacity(n / 5);
    let slot = |b: &[u32; 3], size: usize| hash3(b[0] as i32, b[1] as i32, b[2] as i32) as usize & (size - 1);
    for (i, p) in flat.pos.chunks_exact(3).enumerate() {
        // "+ 0" turns -0 into 0 so both hash the same.
        let b = [(p[0] + 0.).to_bits(), (p[1] + 0.).to_bits(), (p[2] + 0.).to_bits()];
        let mut k = slot(&b, size);
        while table[k] != EMPTY && out[table[k] as usize] != b {
            k = (k + 1) & (size - 1);
        }
        if table[k] != EMPTY {
            map[i] = table[k];
            continue;
        }
        table[k] = out.len() as u32;
        map[i] = table[k];
        out.push(b);
        if out.len() * 2 > size {
            size *= 2;
            table = vec![EMPTY; size];
            for (j, b) in out.iter().enumerate() {
                let mut q = slot(b, size);
                while table[q] != EMPTY {
                    q = (q + 1) & (size - 1);
                }
                table[q] = j as u32;
            }
        }
    }
    Welded { pos: out.into_iter().flatten().map(f32::from_bits).collect(), idx: flat.index.iter().map(|&c| map[c as usize]).collect() }
}

pub fn topo(flat: &Flat) -> Topo {
    let Welded { pos, idx } = weld(flat);
    let (n_v, n_t) = (pos.len() / 3, idx.len() / 3);
    let edges = EdgeMap::new(&idx);
    let gone: Vec<bool> = idx.chunks_exact(3).map(|t| t[0] == t[1] || t[1] == t[2] || t[2] == t[0]).collect();
    let mut twin: Vec<i32> = (0..n_t * 3)
        .map(|h| {
            if gone[h / 3] {
                return GONE;
            }
            let mut others = edges.all(&idx, idx[nxt(h)], idx[h]).filter(|o| !gone[o / 3]);
            match (others.next(), others.next()) {
                (None, _) => BORDER,
                (Some(o), None) => o as i32,
                _ => CROWDED,
            }
        })
        .collect();
    // Two faces on one side and one on the other: none of them is a pair.
    for h in 0..twin.len() {
        if twin[h] >= 0 && twin[twin[h] as usize] != h as i32 {
            twin[h] = CROWDED;
        }
    }
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for i in 0..n_v {
        let p = at(&pos, i);
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if n_v == 0 {
        (min, max) = ([0.; 3], [0.; 3]);
    }
    let (mut face_n, mut face_area) = (Vec::with_capacity(n_t * 3), Vec::with_capacity(n_t));
    for t in idx.chunks_exact(3) {
        let a = at(&pos, t[0] as usize);
        let n = cross(sub(at(&pos, t[1] as usize), a), sub(at(&pos, t[2] as usize), a));
        face_area.push((len(n) / 2.) as f32);
        face_n.extend(f32s(unit(n)));
    }
    let diag = match dist(min, max) {
        0. => 1.,
        d => d,
    };
    Topo { n_v, n_t, pos, idx, twin, face_n, face_area, edges, min, max, diag }
}

/// Unshared corner positions, the layout every inspection mode draws.
pub fn soup(flat: &Flat) -> Vec<f32> {
    let mut out = Vec::with_capacity(flat.index.len() * 3);
    for &v in &flat.index {
        out.extend_from_slice(&flat.pos[v as usize * 3..v as usize * 3 + 3]);
    }
    out
}

/// Stands for 1 in a packed normal.
pub const PACKED_ONE: f64 = 32767.;

pub fn pack(n: V3) -> [i16; 4] {
    let l = match len(n) {
        0. => 1.,
        l => l,
    };
    let q = |x: f64| (x / l * PACKED_ONE) as i16;
    [q(n[0]), q(n[1]), q(n[2]), 0]
}

/// Edges flatter than this many degrees are smoothed.
const CREASE: f64 = 32.;
/// A vertex with a huge fan (a cone tip) would make smoothing quadratic.
const FAN: usize = 256;

/// Per-corner normals packed as normalized i16 xyzw. Smooths across edges flatter than `CREASE`.
pub fn corner_normals(flat: &Flat, t: &Topo) -> Vec<[i16; 4]> {
    if let Some(nrm) = &flat.nrm {
        return flat
            .index
            .iter()
            .enumerate()
            .map(|(c, &v)| {
                let n = at(nrm, v as usize);
                pack(if n == [0.; 3] { t.normal(c / 3) } else { n })
            })
            .collect();
    }
    // Corners grouped by welded vertex.
    let mut start = vec![0u32; t.n_v + 1];
    for &v in &t.idx {
        start[v as usize + 1] += 1;
    }
    for i in 0..t.n_v {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut list = vec![0u32; t.idx.len()];
    for (c, &v) in t.idx.iter().enumerate() {
        list[fill[v as usize] as usize] = c as u32;
        fill[v as usize] += 1;
    }
    let cos = CREASE.to_radians().cos();
    t.idx
        .iter()
        .enumerate()
        .map(|(c, &v)| {
            let n = t.normal(c / 3);
            let (from, to) = (start[v as usize] as usize, start[v as usize + 1] as usize);
            let sum = list[from..to.min(from + FAN)].iter().map(|&o| o as usize / 3).fold([0.; 3], |s, g| {
                let m = t.normal(g);
                if dot(m, n) >= cos { add(s, scale(m, t.face_area[g] as f64)) } else { s }
            });
            pack(if sum == [0.; 3] { n } else { sum })
        })
        .collect()
}

pub fn sliver_size(t: &Topo) -> f64 {
    (t.diag * 1e-4).max(t.far() * 1e-6)
}

/// Is this face so thin that its normal is mostly rounding noise?
fn is_sliver(t: &Topo, f: usize, size: f64) -> bool {
    /// Faces thinner than this share of their length can be slivers.
    const THIN: f64 = 0.02;
    let l2 = (0..3).map(|k| len2(sub(t.corner(f * 3 + k), t.corner(f * 3 + (k + 1) % 3)))).fold(0., f64::max);
    let area = t.face_area[f] as f64;
    // Nearly every face is far from being one, and that shows without a square root.
    let d = 4. * area * area;
    if d > size * size * l2 * 1.001 || d > THIN * THIN * l2 * l2 * 1.001 {
        return false;
    }
    let long = l2.sqrt();
    let height = if long > 0. { 2. * area / long } else { 0. };
    height <= size && height <= long * THIN
}

/// The face whose normal to draw face f with: itself, or for a sliver the proper face beside it.
pub fn proper_face(t: &Topo, f: usize, size: f64) -> usize {
    let mut g = f;
    for _ in 0..6 {
        if !is_sliver(t, g, size) {
            break;
        }
        let mut best = None;
        let mut long = -1.;
        for h in g * 3..g * 3 + 3 {
            let l = t.length(h);
            if l > long && t.twin[h] >= 0 && t.twin[h] as usize / 3 != f {
                long = l;
                best = Some(t.twin[h] as usize / 3);
            }
        }
        let Some(b) = best else { break };
        g = b;
    }
    g
}

/// The normal of each face, for every corner, packed like `corner_normals`. Slivers take theirs from the face beside them.
pub fn facet_normals(t: &Topo) -> Vec<[i16; 4]> {
    let size = sliver_size(t);
    (0..t.n_t)
        .flat_map(|f| {
            let n = t.normal(proper_face(t, f, size)).map(|x| (x * PACKED_ONE) as i16);
            [[n[0], n[1], n[2], 0]; 3]
        })
        .collect()
}

/// Edges sharper than this many degrees are outlined.
const FEATURE: f64 = 28.;

/// Which edges are visible ones: real borders and creases sharper than `FEATURE` degrees.
///
/// Exported and boolean-cut meshes are full of edges that look like borders or creases on paper only:
/// slivers whose normal is rounding noise, seams whose two sides differ in the last digit, seams split
/// at different points on each side, neighbours wound the other way, doubled faces. An edge that fails
/// the plain test is therefore checked again by shape: if the surface carries straight on past it, it is not drawn.
pub struct Features<'a> {
    t: &'a Topo,
    cos: f64,
    sliver: f64,
    gap: f64,
    seams: OnceCell<SeamGrid>,
}

impl<'a> Features<'a> {
    pub fn new(t: &'a Topo) -> Self {
        Features { t, cos: FEATURE.to_radians().cos(), sliver: sliver_size(t), gap: (t.diag * 2e-5).max(t.far() * 5e-7), seams: OnceCell::new() }
    }

    pub fn has(&self, h: usize) -> bool {
        let t = self.t;
        if t.twin[h] >= 0 {
            let (f, g) = (h / 3, t.twin[h] as usize / 3);
            if dot(t.normal(f), t.normal(g)) >= self.cos {
                return false;
            }
            if !self.is_sliver(f) && !self.is_sliver(g) {
                return true;
            }
        }
        !self.carries_on(h)
    }

    fn is_sliver(&self, f: usize) -> bool {
        is_sliver(self.t, f, self.sliver)
    }

    /// Half-edges on the other side of h, whichever way they are wound.
    fn across(&self, h: usize) -> Vec<usize> {
        let t = self.t;
        if t.twin[h] >= 0 {
            return vec![t.twin[h] as usize];
        }
        let (u, v) = (t.idx[h], t.idx[nxt(h)]);
        t.edges.all(&t.idx, v, u).chain(t.edges.all(&t.idx, u, v).filter(|&o| o != h)).collect()
    }

    /// Unit direction from the line through h into the first proper face behind half-edge `from`, passing over slivers.
    fn into(&self, h: usize, mut from: usize) -> Option<V3> {
        let t = self.t;
        let a = t.corner(h);
        let e = unit(sub(t.corner(nxt(h)), a));
        if e == [0.; 3] {
            return None;
        }
        for _ in 0..12 {
            if !self.is_sliver(from / 3) {
                let q = sub(t.corner(prv(from)), a);
                let p = sub(q, scale(e, dot(q, e)));
                return (len(p) > 0.).then(|| unit(p));
            }
            // Leave the sliver by the longer of its other two edges.
            let (i, j) = (nxt(from), prv(from));
            let out = if t.length(i) >= t.length(j) { i } else { j };
            from = match self.across(out).first() {
                Some(&o) => o,
                None => *self.seam(out, 0.5).first()?,
            };
        }
        None
    }

    fn seam(&self, h: usize, at: f64) -> Vec<usize> {
        self.seams.get_or_init(|| SeamGrid::new(self.t, self.gap)).find(self.t, h, at)
    }

    fn carries_on(&self, h: usize) -> bool {
        if self.t.length(h) <= self.gap {
            return true;
        }
        let Some(here) = self.into(h, h) else { return false };
        let straight = |others: &[usize]| {
            let mut on = false;
            for &o in others {
                let Some(d) = self.into(h, o) else { return false };
                let k = dot(d, here);
                if k <= -self.cos {
                    on = true;
                } else if k < self.cos {
                    return false;
                }
            }
            on
        };
        let direct = self.across(h);
        if !direct.is_empty() {
            return straight(&direct);
        }
        // No face shares both ends: look for the other side of a seam all along the edge.
        [0.5, 0.15, 0.85].iter().all(|&at| straight(&self.seam(h, at)))
    }
}

/// Finds border edges that run along another border edge without sharing its vertices.
struct SeamGrid {
    gap: f64,
    cell: f64,
    cells: HashMap<u32, Vec<usize>>,
    /// Comparisons left before giving up. Only a tangle of loose triangles gets there, and those are all borders anyway.
    budget: Cell<i64>,
}

const SEAM_BUDGET: i64 = 12_000_000;

impl SeamGrid {
    fn new(t: &Topo, gap: f64) -> Self {
        let open: Vec<usize> = (0..t.twin.len()).filter(|&h| t.twin[h] == BORDER).collect();
        let sum: f64 = open.iter().map(|&h| t.length(h)).sum();
        let cell = (gap * 4.).max(t.diag / 1024.).max(sum / open.len().max(1) as f64 / 2.);
        let mut g = SeamGrid { gap, cell, cells: HashMap::new(), budget: Cell::new(SEAM_BUDGET) };
        for h in open {
            let (a, b) = (t.corner(h), t.corner(nxt(h)));
            let n = (t.length(h) / cell).ceil() as usize;
            let mut last = None;
            for i in 0..=n {
                let k = g.key(mix(a, b, if n > 0 { i as f64 / n as f64 } else { 0. }), [0; 3]);
                if last != Some(k) {
                    last = Some(k);
                    g.cells.entry(k).or_default().push(h);
                }
            }
        }
        g
    }
    fn key(&self, p: V3, off: [i32; 3]) -> u32 {
        let q = |k: usize| ((p[k] / self.cell).floor() as i32).wrapping_add(off[k]);
        hash3(q(0), q(1), q(2))
    }

    /// Border half-edges, other than h, that pass within the gap of the point `at` along h, in line with it.
    fn find(&self, t: &Topo, h: usize, at: f64) -> Vec<usize> {
        let mut out = Vec::new();
        if self.budget.get() <= 0 {
            return out;
        }
        let (a, b) = (t.corner(h), t.corner(nxt(h)));
        let (d, p) = (sub(b, a), mix(a, b, at));
        for off in around() {
            let Some(list) = self.cells.get(&self.key(p, off)) else { continue };
            self.budget.set(self.budget.get() - list.len() as i64);
            for &o in list {
                if o == h || out.contains(&o) {
                    continue;
                }
                let (c, e) = (t.corner(o), t.corner(nxt(o)));
                let q = sub(e, c);
                let l = len(q);
                if l == 0. || dot(q, d).abs() < 0.98 * l * len(d) {
                    continue;
                }
                let s = (dot(sub(p, c), q) / (l * l)).clamp(0., 1.);
                if dist(mix(c, e, s), p) <= self.gap {
                    out.push(o);
                }
            }
        }
        out
    }
}

/// A cell of a grid and the 26 beside it.
pub fn around() -> impl Iterator<Item = [i32; 3]> {
    (0..27).map(|i| [i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1])
}

/// The lines to outline a model with, two points each.
pub fn feature_edges(t: &Topo) -> Vec<f32> {
    let features = Features::new(t);
    (0..t.idx.len())
        .filter(|&h| {
            let o = t.twin[h];
            let twice = (o >= 0 && (o as usize) < h) || o == GONE || (o == CROWDED && t.idx[h] > t.idx[nxt(h)]);
            !twice && features.has(h)
        })
        .flat_map(|h| [f32s(t.corner(h)), f32s(t.corner(nxt(h)))])
        .flatten()
        .collect()
}

pub struct UnionFind(Vec<u32>);

impl UnionFind {
    pub fn new(n: usize) -> Self {
        UnionFind((0..n as u32).collect())
    }
    pub fn find(&mut self, a: u32) -> u32 {
        let p = &mut self.0;
        let mut a = a as usize;
        while p[a] as usize != a {
            p[a] = p[p[a] as usize];
            a = p[a] as usize;
        }
        a as u32
    }
    pub fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Connected pieces.
pub struct Shells {
    /// The piece of each triangle.
    pub label: Vec<u32>,
    pub count: usize,
}

pub fn shells(t: &Topo) -> Shells {
    let mut uf = UnionFind::new(t.n_v);
    for c in t.idx.chunks_exact(3) {
        uf.join(c[0], c[1]);
        uf.join(c[0], c[2]);
    }
    let mut id = vec![u32::MAX; t.n_v];
    let mut count = 0;
    let label = (0..t.n_t)
        .map(|f| {
            let r = uf.find(t.idx[f * 3]) as usize;
            if id[r] == u32::MAX {
                id[r] = count;
                count += 1;
            }
            id[r]
        })
        .collect();
    Shells { label, count: count as usize }
}

pub fn stats(t: &Topo) -> Stats {
    let volume: f64 = (0..t.n_t)
        .map(|f| {
            let [a, b, c] = [0, 1, 2].map(|k| sub(t.corner(f * 3 + k), t.min));
            dot(a, cross(b, c))
        })
        .sum();
    let open_edges = t.twin.iter().filter(|&&o| o == BORDER || o == CROWDED).count();
    Stats {
        vertices: t.n_v,
        triangles: t.n_t,
        size: sub(t.max, t.min),
        min: t.min,
        max: t.max,
        area: t.face_area.iter().map(|&a| a as f64).sum(),
        volume: (volume / 6.).abs(),
        watertight: open_edges == 0 && t.n_t > 0,
        open_edges,
        shells: shells(t).count,
    }
}
