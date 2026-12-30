//! The mesh diff.
//!
//! Two questions are answered separately, because they have different answers:
//!
//!   1. Topology: which vertex and face of the old mesh is which of the new one?
//!      Vertices pair up by position; edited ones are then found by walking outward
//!      from paired neighbours, so a dragged vertex is "moved", not "deleted + added".
//!   2. Shape: how far is each point of one surface from the other surface?
//!      Faces that did not pair up unchanged are finely subdivided and measured, so a
//!      hole in the middle of one big triangle shows as a hole, and a re-triangulated
//!      flat face shows as no change at all.

use crate::bvh::{Bvh, on_face};
use crate::mesh::*;
use crate::model::Model;
use crate::rigid::{Rigid, find_rigid};
use crate::vec::*;
use std::collections::HashMap;
use std::sync::Arc;

/// One version, with the parts of it that the other does not have.
#[derive(Default, Clone)]
pub struct Side {
    /// Faces that are identical in both versions.
    pub same: Vec<u32>,
    /// Subdivided triangles of every other face, unshared corners.
    pub mesh: Corners,
    /// Changed edges: two points each.
    pub edges: Vec<f32>,
    pub edge_to: Vec<f32>,
    /// The size of the change at each edge; below zero for an edge in a flat face.
    pub edge_val: Vec<f32>,
    /// Changed vertices.
    pub points: Vec<f32>,
    pub point_to: Vec<f32>,
    pub point_val: Vec<f32>,
    /// Whether the vertex has a counterpart and moved, or is new.
    pub point_moved: Vec<bool>,
}

/// Unshared triangle corners, with everything the picture needs at each.
#[derive(Default, Clone)]
pub struct Corners {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    /// Normal of the original triangle.
    pub face: Vec<[f32; 3]>,
    /// Signed distance to the other surface: above 0 is outside it.
    pub dev: Vec<f32>,
    /// Where this point is on the other version.
    pub to: Vec<[f32; 3]>,
    /// Whether the face has a counterpart that only moved.
    pub paired: Vec<bool>,
}

impl Corners {
    fn truncate(&mut self, n: usize) {
        self.pos.truncate(n);
        self.nrm.truncate(n);
        self.face.truncate(n);
        self.dev.truncate(n);
        self.to.truncate(n);
        self.paired.truncate(n);
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Counts {
    pub v_same: usize,
    pub v_moved: usize,
    pub v_added: usize,
    pub v_removed: usize,
    pub f_same: usize,
    pub f_moved: usize,
    pub f_added: usize,
    pub f_removed: usize,
}

/// Faces that differ in shape, leaving out those that only got other triangles.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Shown {
    pub added: usize,
    pub removed: usize,
    pub moved: usize,
    /// The share of the new surface that is unchanged.
    pub same: f64,
}

#[derive(Clone)]
pub struct Diff {
    pub a: Side,
    pub b: Side,
    pub counts: Counts,
    /// Largest surface distance in either direction.
    pub max_dev: f64,
    /// Largest distance between a vertex and its counterpart.
    pub max_move: f64,
    pub diag: f64,
    /// Size of a voxel when grouping changes into places.
    cell: f64,
    /// Set when the whole model was only moved or turned.
    pub rigid: Option<Rigid>,
    pub shown: Shown,
    /// Above zero when the model was meshed again: differences below this may come from the triangles alone.
    pub noise: f64,
    pub identical: bool,
    /// Nothing paired up at all: these are probably different models.
    pub unrelated: bool,
}

impl Diff {
    /// Differences up to this size are not worth showing: rounding, or the triangles of a model that was meshed again.
    pub fn noise_floor(&self) -> f64 {
        (self.diag * 1e-5).max(self.noise)
    }
}

/// Cosine of the largest angle between two triangles that look like one flat surface.
const FLAT: f64 = 0.999;
/// How many facet errors two surfaces may be apart and still count as the same curve.
const FACET: f64 = 2.;

/// What is needed to search a mesh. Making it takes a while, so it is kept with the model.
pub struct Tree {
    pub bvh: Bvh,
    /// The first corner around each vertex, and the next one after each corner; a vertex normal is worked out only when it is asked for.
    first: Vec<i32>,
    next: Vec<i32>,
    thin: f64,
}

impl Tree {
    pub fn new(t: &Topo) -> Self {
        Self::with(t, Bvh::new(t))
    }
    fn with(t: &Topo, bvh: Bvh) -> Self {
        let mut first = vec![-1; t.n_v];
        let mut next = vec![-1; t.idx.len()];
        for c in (0..t.idx.len()).rev() {
            let v = t.idx[c] as usize;
            next[c] = first[v];
            first[v] = c as i32;
        }
        Tree { bvh, first, next, thin: sliver_size(t) }
    }
}

/// The faces of a mesh inside a box, and the box.
struct Part {
    faces: Vec<u32>,
    min: V3,
    max: V3,
}

/// The part of `o` around the changed faces of `t`. A tree of it is built in no time when only one place changed. None when it is not worth it.
fn part_near(o: &Topo, t: &Topo, state: &[Face]) -> Option<Part> {
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for f in (0..t.n_t).filter(|&f| state[f] != Face::Same) {
        for c in f * 3..f * 3 + 3 {
            let p = t.corner(c);
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
    }
    if min[0] > max[0] {
        return None;
    }
    let room = dist(min, max) / 4. + o.diag * 1e-3;
    let (min, max) = (min.map(|x| x - room), max.map(|x| x + room));
    let faces: Vec<u32> = (0..o.n_t as u32)
        .filter(|&f| {
            let c = [0, 1, 2].map(|k| o.corner(f as usize * 3 + k));
            (0..3).all(|k| c.iter().any(|p| p[k] >= min[k]) && c.iter().any(|p| p[k] <= max[k]))
        })
        .collect();
    (!faces.is_empty() && faces.len() < o.n_t / 2).then_some(Part { faces, min, max })
}

/// The closest point of a surface and the signed distance to it.
#[derive(Clone, Copy)]
pub struct Near {
    /// Above 0 outside the surface.
    pub d: f64,
    pub p: V3,
    /// Facet error at the point, where it matters.
    slack: f64,
}

/// Measures distances to a mesh.
pub struct Probe<'a> {
    pub t: &'a Topo,
    tree: Arc<Tree>,
    /// The box around the faces in the tree, when those are not all of them.
    part: Option<(V3, V3)>,
    /// Facet error per vertex, if it matters.
    slack: Option<&'a [f32]>,
    last: usize,
    whole: Option<Box<Probe<'a>>>,
}

impl<'a> Probe<'a> {
    pub fn new(t: &'a Topo, tree: Arc<Tree>) -> Self {
        Probe { t, last: tree.bvh.first(), tree, part: None, slack: None, whole: None }
    }
    fn partial(t: &'a Topo, part: Option<Part>) -> Self {
        let Some(part) = part else { return Self::new(t, Arc::new(Tree::new(t))) };
        let tree = Tree::with(t, Bvh::of(t, part.faces));
        Probe { part: Some((part.min, part.max)), ..Self::new(t, Arc::new(tree)) }
    }

    /// Angle-weighted vertex normals give the right sign next to corners.
    fn vertex_normal(&self, v: u32) -> V3 {
        let t = self.t;
        let mut n = [0.; 3];
        let mut c = self.tree.first[v as usize];
        while c >= 0 {
            let h = c as usize;
            c = self.tree.next[h];
            let (a, b) = (sub(t.corner(nxt(h)), t.p(v)), sub(t.corner(prv(h)), t.p(v)));
            let l = (len2(a) * len2(b)).sqrt();
            if l > 0. {
                n = add(n, scale(t.normal(h / 3), (dot(a, b) / l).clamp(-1., 1.).acos()));
            }
        }
        n
    }

    /// The closest point, looked for within `limit` first.
    pub fn at(&mut self, p: V3, limit: f64) -> Near {
        let t = self.t;
        // Points mostly come in order along the surface, so the last face is close by and bounds the search.
        let max = if limit.is_finite() { limit * limit } else { on_face(t, self.last, p).d2 * 1.0001 + 1e-30 };
        let Some(c) = self.tree.bvh.closest(t, p, max).or_else(|| self.tree.bvh.closest(t, p, f64::INFINITY)) else {
            return Near { d: 0., p, slack: 0. };
        };
        let d = c.d2.sqrt();
        if let Some((min, max)) = self.part {
            let room = (0..3).fold(f64::INFINITY, |m, k| m.min(p[k] - min[k]).min(max[k] - p[k]));
            if d >= room {
                // A face outside this part may be closer.
                let whole = self.whole.get_or_insert_with(|| Box::new(Probe::partial(t, None)));
                whole.slack = self.slack;
                return whole.at(p, f64::INFINITY);
            }
        }
        self.last = c.face;
        if d == 0. {
            return Near { d, p: c.p, slack: 0. };
        }
        let (normal, slack) = self.facing(c.face, c.p);
        Near { d: if dot(sub(p, c.p), normal) >= 0. { d } else { -d }, p: c.p, slack }
    }

    /// Which way the surface looks at a point of face f, and the facet error there.
    fn facing(&self, f: usize, p: V3) -> (V3, f64) {
        /// A share of a corner below this is none: the point is on the edge or vertex opposite.
        const ZERO: f64 = 1e-4;
        let t = self.t;
        let ids = [t.idx[f * 3], t.idx[f * 3 + 1], t.idx[f * 3 + 2]];
        let n = t.normal(f);
        let thin = self.tree.thin;
        if proper_face(t, f, thin) != f {
            // A sliver's own normal is rounding noise, so take those of the faces around it.
            let around = (f * 3..f * 3 + 3).filter(|&h| t.twin[h] >= 0).map(|h| t.normal(proper_face(t, t.twin[h] as usize / 3, thin)));
            let slack = self.slack.map_or(0., |s| ids.iter().fold(0f32, |m, &v| m.max(s[v as usize])) as f64);
            return (around.fold([0.; 3], add), slack);
        }
        let (e0, e1, q) = (sub(t.p(ids[1]), t.p(ids[0])), sub(t.p(ids[2]), t.p(ids[0])), sub(p, t.p(ids[0])));
        let (d00, d01, d11, d20, d21) = (dot(e0, e0), dot(e0, e1), dot(e1, e1), dot(q, e0), dot(q, e1));
        let den = d00 * d11 - d01 * d01;
        if den <= 0. {
            return (n, 0.);
        }
        let (v, w) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
        let share = [1. - v - w, v, w];
        let slack = self.slack.map_or(0., |s| (0..3).map(|k| s[ids[k] as usize] as f64 * share[k]).sum::<f64>().max(0.));
        let edge = |h: usize| if t.twin[h] >= 0 { add(n, t.normal(t.twin[h] as usize / 3)) } else { n };
        let normal = match share.map(|x| x < ZERO) {
            [_, true, true] => self.vertex_normal(ids[0]),
            [true, _, true] => self.vertex_normal(ids[1]),
            [true, true, _] => self.vertex_normal(ids[2]),
            [_, _, true] => edge(f * 3),
            [true, _, _] => edge(f * 3 + 1),
            [_, true, _] => edge(f * 3 + 2),
            _ => n,
        };
        (normal, slack)
    }
}

/// How far the flat triangles around each vertex are from the smooth surface they stand for.
///
/// Exporting a curved surface again gives other triangles, and the two sets differ by about this much
/// everywhere although the design did not change. Sharp edges are not taken for curves, so flat faces have none.
fn facet_error(t: &Topo) -> Vec<f32> {
    /// Sharper than this many degrees is an edge, not a curve.
    const EDGE: f64 = 40.;
    let mut out = vec![0f32; t.n_v];
    let mut curved: Vec<(usize, usize)> = Vec::new();
    let cos = EDGE.to_radians().cos();
    for h in 0..t.idx.len() {
        if t.twin[h] < h as i32 {
            continue;
        }
        let (f, g) = (h / 3, t.twin[h] as usize / 3);
        let k = dot(t.normal(f), t.normal(g));
        if k > 0.9999999 || k < cos {
            continue;
        }
        let l = t.length(h);
        // The narrower face is the one that follows the curve; the other may be a flat face it runs into.
        let w = if l > 0. { 2. * t.face_area[f].min(t.face_area[g]) as f64 / l } else { 0. };
        // tan(angle / 4), from the cosine alone.
        let sag = ((w / 2. * ((1. - k) / 2.).max(0.).sqrt()) / (1. + ((1. + k) / 2.).sqrt())) as f32;
        let (u, v) = (t.idx[h] as usize, t.idx[nxt(h)] as usize);
        out[u] = out[u].max(sag);
        out[v] = out[v].max(sag);
        curved.push((u, v));
    }
    // Slivers along a cut are narrower than the curve they lie on, so take the largest value nearby.
    for _ in 0..3 {
        let last = out.clone();
        for &(u, v) in &curved {
            out[v] = out[v].max(last[u]);
            out[u] = out[u].max(last[v]);
        }
    }
    out
}

/// Unique positions looked up with a small tolerance.
struct PointGrid<'a> {
    pos: &'a [f32],
    o: V3,
    cell: f64,
    head: Vec<i32>,
    next: Vec<i32>,
}

impl<'a> PointGrid<'a> {
    fn new(t: &'a Topo, cell: f64) -> Self {
        let mut g = PointGrid { pos: &t.pos, o: t.min, cell, head: vec![-1; table_size(t.n_v)], next: vec![-1; t.n_v] };
        for i in 0..t.n_v {
            let k = g.key(g.cell_of(at(g.pos, i)));
            g.next[i] = g.head[k];
            g.head[k] = i as i32;
        }
        g
    }
    fn cell_of(&self, p: V3) -> [i32; 3] {
        [0, 1, 2].map(|k| ((p[k] - self.o[k]) / self.cell).floor() as i64 as i32)
    }
    fn key(&self, c: [i32; 3]) -> usize {
        hash3(c[0], c[1], c[2]) as usize & (self.head.len() - 1)
    }
    fn nearest(&self, p: V3, eps: f64) -> Option<usize> {
        let (lo, hi) = (self.cell_of(p.map(|x| x - eps)), self.cell_of(p.map(|x| x + eps)));
        let mut best = None;
        let mut bd = eps * eps;
        for i in lo[0]..=hi[0] {
            for j in lo[1]..=hi[1] {
                for k in lo[2]..=hi[2] {
                    let mut q = self.head[self.key([i, j, k])];
                    while q >= 0 {
                        let at_q = q as usize;
                        let d = len2(sub(at(self.pos, at_q), p));
                        if d < bd || (d == bd && best.is_none_or(|b| at_q < b)) {
                            bd = d;
                            best = Some(at_q);
                        }
                        q = self.next[at_q];
                    }
                }
            }
        }
        best
    }
}

/// Which vertex of one mesh is which of the other, -1 for those that are only in one.
struct Pairs {
    ab: Vec<i32>,
    ba: Vec<i32>,
    /// Old vertices that did not move at all.
    exact: Vec<bool>,
}

impl Pairs {
    fn new(a: &Topo, b: &Topo) -> Self {
        Pairs { ab: vec![-1; a.n_v], ba: vec![-1; b.n_v], exact: vec![false; a.n_v] }
    }
    fn link(&mut self, a: u32, b: u32) {
        self.ab[a as usize] = b as i32;
        self.ba[b as usize] = a as i32;
    }
    /// Takes the pair of an old vertex apart.
    fn part(&mut self, a: usize) {
        if self.ab[a] >= 0 {
            self.ba[self.ab[a] as usize] = -1;
            self.ab[a] = -1;
        }
        self.exact[a] = false;
    }
}

/// Pairs vertices by the order of their faces, or None where that does not fit.
struct ByOrder<'a> {
    a: &'a Topo,
    b: &'a Topo,
    seen_a: Vec<i32>,
    seen_b: Vec<i32>,
}

impl ByOrder<'_> {
    fn pairs(&mut self, faces: impl Iterator<Item = (usize, usize)>, n: usize) -> Option<Vec<(u32, u32)>> {
        let mut pairs = Vec::new();
        let mut bad = 0;
        let lim = n as f64 * 3. * 0.002;
        'all: for (f, g) in faces {
            for k in 0..3 {
                let (a, b) = (self.a.idx[f * 3 + k], self.b.idx[g * 3 + k]);
                let (x, y) = (self.seen_a[a as usize], self.seen_b[b as usize]);
                if x < 0 && y < 0 {
                    self.seen_a[a as usize] = b as i32;
                    self.seen_b[b as usize] = a as i32;
                    pairs.push((a, b));
                } else if x != b as i32 || y != a as i32 {
                    bad += 1;
                }
            }
            if bad as f64 > lim {
                break 'all;
            }
        }
        for &(a, b) in &pairs {
            self.seen_a[a as usize] = -1;
            self.seen_b[b as usize] = -1;
        }
        (bad as f64 <= lim).then_some(pairs)
    }
}

/// Pair vertices of two meshes.
fn pair_vertices(a: &Topo, b: &Topo, eps: f64) -> Pairs {
    let mut m = Pairs::new(a, b);
    let near = |i: u32, j: u32| len2(sub(a.p(i), b.p(j))) <= eps * eps;

    // Same faces in the same order: the exporter kept the mesh, so trust the order.
    let mut order = ByOrder { a, b, seen_a: vec![-1; a.n_v], seen_b: vec![-1; b.n_v] };
    let whole = if a.n_t == b.n_t && a.n_t > 0 { order.pairs((0..a.n_t).map(|f| (f, f)), a.n_t) } else { None };
    if let Some(whole) = &whole {
        let mut kept = 0;
        for &(i, j) in whole {
            m.link(i, j);
            if near(i, j) {
                m.exact[i as usize] = true;
                kept += 1;
            }
        }
        if kept * 2 >= a.n_v {
            return m;
        }
    }

    let grid = PointGrid::new(b, eps * 4.);
    let there: Vec<Option<usize>> = (0..a.n_v).map(|i| grid.nearest(a.p(i as u32), eps)).collect();
    if whole.is_some() {
        // Hardly a vertex stayed. Either all of it moved, or a regular shape was written from another starting point.
        if there.iter().flatten().count() as f64 <= a.n_v as f64 * 0.9 {
            return m;
        }
        m = Pairs::new(a, b);
    }
    let mut paired = 0;
    for (i, j) in there.iter().enumerate() {
        if let Some(j) = *j
            && m.ba[j] < 0
        {
            m.link(i as u32, j as u32);
            m.exact[i] = true;
            paired += 1;
        }
    }
    if paired == a.n_v || paired == b.n_v {
        return m;
    }

    // Pieces that touch nothing paired: a part that was moved as a whole. Match by size and order.
    let (sa, sb) = (shells(a), shells(b));
    if sa.count > 1 || sb.count > 1 {
        let (pa, pb) = (Pieces::new(a, &sa, &m.ab), Pieces::new(b, &sb, &m.ba));
        let mut pool: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, f) in pb.faces.iter().enumerate() {
            if let Some(f) = f {
                pool.entry(f.len()).or_default().push(i);
            }
        }
        for (i, f) in pa.faces.iter().enumerate() {
            let Some(f) = f else { continue };
            let Some(c) = pool.get_mut(&f.len()).filter(|c| c.len() <= 500) else { continue };
            let found = c.iter().enumerate().find_map(|(j, &piece)| {
                if (pb.area[piece] - pa.area[i]).abs() > 0.02 * pa.area[i] {
                    return None;
                }
                let g = pb.faces[piece].as_ref()?;
                order.pairs(f.iter().zip(g).map(|(&x, &y)| (x as usize, y as usize)), f.len()).map(|p| (j, p))
            });
            let Some((j, pairs)) = found else { continue };
            for (x, y) in pairs {
                m.part(x as usize);
                if m.ba[y as usize] >= 0 {
                    m.part(m.ba[y as usize] as usize);
                }
                m.link(x, y);
                m.exact[x as usize] = near(x, y);
            }
            c.remove(j);
        }
    }

    grow_pairs(a, b, &mut m);
    m
}

/// Connected pieces that were not pinned down by their vertices.
struct Pieces {
    /// None for a piece that is.
    faces: Vec<Option<Vec<u32>>>,
    area: Vec<f64>,
}

impl Pieces {
    fn new(t: &Topo, s: &Shells, map: &[i32]) -> Self {
        let (mut size, mut hit, mut area) = (vec![0usize; s.count], vec![0usize; s.count], vec![0f64; s.count]);
        for f in 0..t.n_t {
            let l = s.label[f] as usize;
            size[l] += 1;
            area[l] += t.face_area[f] as f64;
            hit[l] += (0..3).filter(|k| map[t.idx[f * 3 + k] as usize] >= 0).count();
        }
        // A moved piece can land on a few of its old points by chance; that does not pin it down.
        let mut faces: Vec<Option<Vec<u32>>> = (0..s.count).map(|i| (hit[i] as f64 <= size[i] as f64 * 3. * 0.3).then(|| Vec::with_capacity(size[i]))).collect();
        for f in 0..t.n_t {
            if let Some(x) = &mut faces[s.label[f] as usize] {
                x.push(f as u32);
            }
        }
        Pieces { faces, area }
    }
}

/// Walks outward from paired edges: across the same edge, the opposite vertices correspond.
fn grow_pairs(a: &Topo, b: &Topo, m: &mut Pairs) {
    /// A vertex that went further than this share of the model is another one.
    const MAX_STEP: f64 = 0.35;
    let max_step = a.diag * MAX_STEP;
    let mut grown = Vec::new();
    let mut queue: Vec<usize> = Vec::new();
    // Every edge first, then those that a new pair completes.
    let n = a.idx.len();
    let mut q = 0;
    while q < n + queue.len() {
        let h = if q < n { q } else { queue[q - n] };
        q += 1;
        let w = a.idx[prv(h)];
        if m.ab[w as usize] >= 0 {
            continue;
        }
        let (u2, v2) = (m.ab[a.idx[h] as usize], m.ab[a.idx[nxt(h)] as usize]);
        if u2 < 0 || v2 < 0 {
            continue;
        }
        let Some(g) = b.edges.find(&b.idx, u2 as u32, v2 as u32) else { continue };
        let w2 = b.idx[prv(g)];
        if m.ba[w2 as usize] >= 0 || dist(a.p(w), b.p(w2)) > max_step {
            continue;
        }
        m.link(w, w2);
        grown.push(w as usize);
        // Revisit the two edges this vertex completes, in this face and its neighbours.
        for e in [nxt(h), prv(h)] {
            queue.push(e);
            if a.twin[e] >= 0 {
                queue.push(a.twin[e] as usize);
            }
        }
    }
    if grown.is_empty() {
        return;
    }
    // Keep a guess only if most faces around it exist on both sides.
    let (mut total, mut good) = (vec![0u32; a.n_v], vec![0u32; a.n_v]);
    for c in a.idx.chunks_exact(3) {
        let there = find_face(b, c, &m.ab).is_some() as u32;
        for &v in c {
            total[v as usize] += 1;
            good[v as usize] += there;
        }
    }
    for v in grown {
        if good[v] * 2 <= total[v] {
            m.part(v);
        }
    }
}

/// The face of `t` that has the counterparts of these three vertices.
fn find_face(t: &Topo, corners: &[u32], map: &[i32]) -> Option<usize> {
    let [a, b, c] = [0, 1, 2].map(|k| map[corners[k] as usize]);
    if a < 0 || b < 0 || c < 0 {
        return None;
    }
    t.edges.all(&t.idx, a as u32, b as u32).find(|&h| t.idx[prv(h)] == c as u32).map(|h| h / 3)
}

/// What became of a face.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Face {
    Same,
    /// It has a counterpart, but not in the same place.
    Moved,
    /// It has no counterpart.
    Lone,
}

pub struct Options {
    /// Distances up to this are noise.
    pub tol: f64,
    /// Triangles to spend per side on measuring changed faces.
    pub budget: usize,
    /// Whether to leave out differences that come from new triangles on an unchanged curve.
    pub clean: bool,
}

pub const BUDGET: usize = 60_000;

/// A prepared version to compare.
pub struct Input<'a> {
    pub t: &'a Topo,
    /// Packed corner normals.
    pub nrm: &'a [[i16; 4]],
    pub tree: Option<Arc<Tree>>,
}

/// A high value of the facet error on the curved parts that were meshed again, leaving out a few extreme ones.
fn typical(t: &Topo, state: &[Face], slack: &[f32]) -> f64 {
    let mut near = vec![false; t.n_v];
    for (c, &v) in t.idx.iter().enumerate() {
        near[v as usize] |= state[c / 3] == Face::Lone;
    }
    let mut v: Vec<f32> = slack.iter().zip(&near).filter(|(x, n)| **x > 0. && **n).map(|(x, _)| *x).collect();
    v.sort_by(f32::total_cmp);
    v.get((v.len() as f64 * 0.9) as usize).copied().unwrap_or(0.) as f64
}

pub fn diff(old: Input, new: Input, opt: &Options) -> Diff {
    let (a, b) = (old.t, new.t);
    let diag = a.diag.max(b.diag);
    let eps = (diag * 1e-6).max(1e-12);
    let mut m = pair_vertices(a, b, eps);
    let mut exact_b = vec![false; b.n_v];
    for i in (0..a.n_v).filter(|&i| m.exact[i]) {
        exact_b[m.ab[i] as usize] = true;
    }

    let kind = |c: &[u32], exact: &[bool]| if c.iter().all(|&v| exact[v as usize]) { Face::Same } else { Face::Moved };
    let (mut fa, mut fb) = (vec![Face::Lone; a.n_t], vec![Face::Lone; b.n_t]);
    for (f, c) in a.idx.chunks_exact(3).enumerate() {
        if let Some(g) = find_face(b, c, &m.ab) {
            fa[f] = kind(c, &m.exact);
            fb[g] = fa[f];
        }
    }
    // Of two equal faces the search finds only one, so ask from the other side too.
    for (g, c) in b.idx.chunks_exact(3).enumerate() {
        if fb[g] == Face::Lone && find_face(a, c, &m.ba).is_some() {
            fb[g] = kind(c, &exact_b);
        }
    }
    let of = |s: &[Face], k: Face| s.iter().filter(|&&x| x == k).count();
    let moved = of(&fa, Face::Moved);
    let lone = of(&fa, Face::Lone) + of(&fb, Face::Lone);
    let identical = moved == 0 && lone == 0;
    // Unless nearly every face kept its counterpart, the model was meshed again, at least in part,
    // and curved surfaces differ by their facets.
    let meshed_again = opt.clean && lone > 0 && moved <= lone * 4;
    let (slack_a, slack_b) = if meshed_again { (Some(facet_error(a)), Some(facet_error(b))) } else { (None, None) };
    let probe = |t, tree: Option<Arc<Tree>>, o, state: &[Face]| match tree {
        Some(tree) => Probe::new(t, tree),
        None => Probe::partial(t, part_near(t, o, state)),
    };
    let (mut pa, mut pb) = if identical {
        (None, None)
    } else {
        std::thread::scope(|s| {
            let pa = s.spawn(|| probe(a, old.tree, b, &fb));
            let pb = probe(b, new.tree, a, &fa);
            (Some(pa.join().expect("a tree is built without panics")), Some(pb))
        })
    };
    if let Some(p) = &mut pa {
        p.slack = slack_a.as_deref();
    }
    if let Some(p) = &mut pb {
        p.slack = slack_b.as_deref();
    }
    if let (Some(sa), Some(pb)) = (&slack_a, &mut pb) {
        // A vertex that only slid along the curve is another vertex of the same surface, not one that moved.
        for i in 0..a.n_v {
            if m.ab[i] < 0 || m.exact[i] {
                continue;
            }
            let c = pb.at(a.p(i as u32), f64::INFINITY);
            if c.d.abs() <= FACET * (sa[i] as f64 + c.slack) {
                m.part(i);
            }
        }
        for (t, state, map) in [(a, &mut fa, &m.ab), (b, &mut fb, &m.ba)] {
            for (f, c) in t.idx.chunks_exact(3).enumerate() {
                if state[f] == Face::Moved && c.iter().any(|&v| map[v as usize] < 0) {
                    state[f] = Face::Lone;
                }
            }
        }
    }
    let paired = m.ab.iter().filter(|&&j| j >= 0).count();
    let v_same = m.exact.iter().filter(|&&x| x).count();
    let counts = Counts {
        v_same,
        v_moved: paired - v_same,
        v_removed: a.n_v - paired,
        v_added: m.ba.iter().filter(|&&i| i < 0).count(),
        f_same: of(&fa, Face::Same),
        f_moved: of(&fa, Face::Moved),
        f_removed: of(&fa, Face::Lone),
        f_added: of(&fb, Face::Lone),
    };

    let step = diag / 90.;
    let one = |t, nrm, state, o, map, exact, slack| Measure { t, nrm, state, o, map, exact, slack, step, opt };
    let (one_a, one_b) = (one(a, old.nrm, &fa, b, &m.ab, &m.exact, slack_a.as_deref()), one(b, new.nrm, &fb, a, &m.ba, &exact_b, slack_b.as_deref()));
    let (ra, rb) = std::thread::scope(|s| {
        let ra = s.spawn(|| one_a.side(pb.as_mut()));
        let rb = one_b.side(pa.as_mut());
        (ra.join().expect("a side is measured without panics"), rb)
    });

    let max_dev = ra.side.mesh.dev.iter().chain(&rb.side.mesh.dev).fold(0f32, |m, d| m.max(d.abs())) as f64;
    let max_move = (0..a.n_v).filter(|&i| m.ab[i] >= 0 && !m.exact[i]).map(|i| dist(a.p(i as u32), b.p(m.ab[i] as u32))).fold(0., f64::max);
    let noise = match (&slack_a, &slack_b) {
        (Some(sa), Some(sb)) => typical(a, &fa, sa) + typical(b, &fb, sb),
        _ => 0.,
    };
    Diff {
        shown: Shown { added: rb.fresh, removed: ra.fresh, moved: rb.moved, same: rb.same },
        max_dev,
        max_move,
        diag,
        cell: ra.step.max(rb.step).min(step * 4.) * 1.25,
        rigid: if identical { None } else { find_rigid(a, b, &m.ab, &m.exact, diag) },
        noise,
        identical,
        unrelated: rb.same < 0.2 && ((counts.v_same + counts.v_moved) as f64) < 0.02 * a.n_v.min(b.n_v) as f64,
        counts,
        a: ra.side,
        b: rb.side,
    }
}

/// Does the surface go straight on over this edge?
fn is_flat(t: &Topo, h: usize) -> bool {
    t.twin[h] >= 0 && dot(t.normal(h / 3), t.normal(t.twin[h] as usize / 3)) > FLAT
}

/// Everything needed to measure one version against the other.
struct Measure<'a> {
    t: &'a Topo,
    nrm: &'a [[i16; 4]],
    state: &'a [Face],
    o: &'a Topo,
    map: &'a [i32],
    exact: &'a [bool],
    slack: Option<&'a [f32]>,
    /// Length of the sides to split changed faces to.
    step: f64,
    opt: &'a Options,
}

struct Measured {
    side: Side,
    step: f64,
    fresh: usize,
    moved: usize,
    same: f64,
}

/// A point on a face while it is split: where it is, its shares of the three corners, its distance and the closest point.
#[derive(Clone, Copy)]
struct Pt {
    p: V3,
    share: V3,
    d: f64,
    to: V3,
}

/// Points in the memory of recent distances.
const MEMO: usize = 1 << 16;

/// Distances of one version, with what was measured already.
struct Distances<'a, 'p> {
    m: &'a Measure<'a>,
    probe: Option<&'a mut Probe<'p>>,
    /// Distances at mesh vertices are shared by all faces around them. Not a number until one is asked for.
    d: Vec<f32>,
    to: Vec<[f32; 3]>,
    /// The two faces beside an edge ask for the same points on it.
    memo: Vec<Option<(V3, Near)>>,
}

impl Distances<'_, '_> {
    /// Within the facet error of both meshes together, two surfaces count as the same.
    /// Just above it the distance rises quickly to its true value, so the border of a change has no steps.
    fn quiet(&self, c: Near, own: f64) -> f64 {
        if self.m.slack.is_none() {
            return c.d;
        }
        let lim = FACET * (own + c.slack);
        let x = c.d.abs();
        if x <= lim {
            0.
        } else if x < 2. * lim {
            c.d.signum() * 2. * (x - lim)
        } else {
            c.d
        }
    }
    fn vertex(&mut self, v: usize) -> f64 {
        if !self.d[v].is_nan() {
            return self.d[v] as f64;
        }
        let m = self.m;
        let p = m.t.p(v as u32);
        let (d, to) = match &mut self.probe {
            Some(probe) if !m.exact[v] => {
                let lim = if m.map[v] >= 0 { dist(m.o.p(m.map[v] as u32), p) * 1.0001 + 1e-9 } else { f64::INFINITY };
                let c = probe.at(p, lim);
                (self.quiet(c, m.slack.map_or(0., |s| s[v] as f64)), c.p)
            }
            _ => (0., p),
        };
        self.d[v] = d as f32;
        self.to[v] = f32s(to);
        self.d[v] as f64
    }
    /// Anywhere on the surface; `own` is the facet error there.
    fn anywhere(&mut self, p: V3, own: f64) -> f64 {
        let Some(probe) = &mut self.probe else { return 0. };
        let c = probe.at(p, f64::INFINITY);
        self.quiet(c, own)
    }
    /// The point between two others of the face with corners `ids`.
    fn mid(&mut self, a: &Pt, b: &Pt, ids: &[u32; 3]) -> Pt {
        let p = scale(add(a.p, b.p), 0.5);
        let share = scale(add(a.share, b.share), 0.5);
        let bits = f32s(p).map(|x| x.to_bits() as i32);
        let k = hash3(bits[0], bits[1], bits[2]) as usize & (MEMO - 1);
        let c = match self.memo[k] {
            Some((q, c)) if q == p => c,
            _ => {
                // The surface near either end bounds the search, which makes it many times faster.
                let near = len2(sub(p, a.to)).min(len2(sub(p, b.to))).sqrt();
                let c = self.probe.as_mut().expect("faces are split only when there is something to measure").at(p, near * 1.0001 + 1e-9);
                self.memo[k] = Some((p, c));
                c
            }
        };
        let own = self.m.slack.map_or(0., |s| (0..3).map(|k| s[ids[k] as usize] as f64 * share[k]).sum());
        Pt { p, share, d: self.quiet(c, own), to: c.p }
    }
}

fn longer(a: &Pt, b: &Pt, lim: f64) -> bool {
    len2(sub(a.p, b.p)) > lim * lim
}

impl Measure<'_> {
    /// Coarsens the sampling until it fits the budget.
    fn sampling(&self) -> f64 {
        let (t, l0) = (self.t, self.step);
        let (mut changed, mut area, mut perimeter) = (0usize, 0., 0.);
        for f in (0..t.n_t).filter(|&f| self.state[f] != Face::Same) {
            changed += 1;
            let sides = [0, 1, 2].map(|k| t.length(f * 3 + k));
            // Faces this small are never split, so they cost nothing extra.
            if sides.iter().all(|&l| l <= l0) {
                continue;
            }
            area += t.face_area[f] as f64;
            perimeter += sides.iter().sum::<f64>();
        }
        let budget = self.opt.budget as f64;
        let room = (budget - changed as f64).max(budget / 4.);
        let mut l = l0;
        while 4. * area / (l * l) + perimeter / l > room && l < l0 * 200. {
            l *= 1.25;
        }
        l
    }

    /// Splits the changed faces and measures them. Also gives the largest distance on each face.
    fn faces(&self, dist: &mut Distances, step: f64) -> (Vec<u32>, Corners, Vec<f64>) {
        let (t, tol) = (self.t, self.opt.tol);
        let fine = self.step / 9.;
        let thin = sliver_size(t);
        let mut same = Vec::new();
        let mut mesh = Corners::default();
        let mut face_max = vec![0f64; t.n_t];
        let mut out = 0;
        let mut stack: Vec<[Pt; 3]> = Vec::new();
        for f in 0..t.n_t {
            if self.state[f] == Face::Same {
                same.push(f as u32);
                continue;
            }
            let ids = [t.idx[f * 3], t.idx[f * 3 + 1], t.idx[f * 3 + 2]];
            let [a, b, c] = [0, 1, 2].map(|k| {
                let v = ids[k] as usize;
                let mut share = [0.; 3];
                share[k] = 1.;
                Pt { p: t.p(ids[k]), share, d: dist.vertex(v), to: dist.to[v].map(|x| x as f64) }
            });
            let facet = Facet {
                ids,
                nrm: [0, 1, 2].map(|k| {
                    let n = self.nrm[f * 3 + k];
                    [n[0] as f64, n[1] as f64, n[2] as f64]
                }),
                face: t.normal(proper_face(t, f, thin)).map(|x| ((x * PACKED_ONE).trunc() / PACKED_ONE) as f32),
                paired: self.state[f] == Face::Moved,
            };
            let differs = |p: &Pt| p.d.abs() > tol;
            let (mark, before) = (mesh.pos.len(), out);
            // Small faces that lie wholly inside or outside a change need no splitting, and are most of a model that was meshed again.
            let plain = differs(&a) == differs(&b) && differs(&a) == differs(&c) && !longer(&a, &b, step) && !longer(&b, &c, step) && !longer(&c, &a, step);
            if plain {
                self.emit(&facet, &[a, b, c], &mut mesh);
                out += 1;
            } else {
                stack.push([a, b, c]);
            }
            while let Some([a, b, c]) = stack.pop() {
                // Triangles on the border between changed and unchanged get split further, so the border is sharp.
                let border = differs(&a) != differs(&b) || differs(&b) != differs(&c);
                let lim = if border && out < self.opt.budget * 4 { fine } else { step };
                let mut cut = |p: &Pt, q: &Pt| longer(p, q, lim).then(|| dist.mid(p, q, &ids));
                match (cut(&a, &b), cut(&b, &c), cut(&c, &a)) {
                    (None, None, None) => {
                        self.emit(&facet, &[a, b, c], &mut mesh);
                        out += 1;
                    }
                    (Some(m), Some(n), Some(o)) => stack.extend([[a, m, o], [m, b, n], [o, n, c], [m, n, o]]),
                    (Some(m), Some(n), None) => stack.extend([[m, b, n], [a, m, n], [a, n, c]]),
                    (None, Some(n), Some(o)) => stack.extend([[o, n, c], [a, b, n], [a, n, o]]),
                    (Some(m), None, Some(o)) => stack.extend([[a, m, o], [m, b, c], [m, c, o]]),
                    (Some(m), None, None) => stack.extend([[a, m, c], [m, b, c]]),
                    (None, Some(n), None) => stack.extend([[a, b, n], [a, n, c]]),
                    (None, None, Some(o)) => stack.extend([[a, b, o], [o, b, c]]),
                }
            }
            face_max[f] = mesh.dev[mark..].iter().fold(0f32, |m, d| m.max(d.abs())) as f64;
            // Nothing found on this face: one triangle is enough to draw it.
            if !plain && face_max[f] <= tol {
                mesh.truncate(mark);
                out = before + 1;
                self.emit(&facet, &[a, b, c], &mut mesh);
            }
        }
        (same, mesh, face_max)
    }

    fn emit(&self, f: &Facet, corners: &[Pt; 3], mesh: &mut Corners) {
        for p in corners {
            let blend = |of: [V3; 3]| add(add(scale(of[0], p.share[0]), scale(of[1], p.share[1])), scale(of[2], p.share[2]));
            mesh.pos.push(f32s(p.p));
            mesh.nrm.push(f32s(unit(blend(f.nrm))));
            mesh.face.push(f.face);
            mesh.dev.push(p.d as f32);
            mesh.to.push(f32s(if f.paired { blend(f.ids.map(|v| self.o.p(self.map[v as usize] as u32))) } else { p.to }));
            mesh.paired.push(f.paired);
        }
    }

    /// How far a vertex went, 0 for one that has no counterpart.
    fn move_of(&self, v: usize) -> f64 {
        if self.exact[v] || self.map[v] < 0 { 0. } else { dist(self.t.p(v as u32), self.o.p(self.map[v] as u32)) }
    }

    fn side(&self, probe: Option<&mut Probe>) -> Measured {
        let (t, tol) = (self.t, self.opt.tol);
        let step = self.sampling();
        let any = self.state.iter().any(|&s| s != Face::Same);
        let mut dist = Distances { m: self, probe, d: vec![f32::NAN; t.n_v], to: vec![[0.; 3]; t.n_v], memo: vec![None; if any { MEMO } else { 0 }] };
        let (same, mesh, face_max) = self.faces(&mut dist, step);
        let mut side = Side { same, mesh, ..Side::default() };
        let mut near = vec![0f32; t.n_v];
        if any {
            self.edges(&mut dist, step, &face_max, &mut near, &mut side);
            self.points(&mut dist, &near, &mut side);
        }

        let (mut unchanged, mut all) = (0f64, 0f64);
        for f in 0..t.n_t {
            all += t.face_area[f] as f64;
            if self.state[f] == Face::Same {
                unchanged += t.face_area[f] as f64;
            }
        }
        for (d, p) in side.mesh.dev.chunks_exact(3).zip(side.mesh.pos.chunks_exact(3)) {
            if d.iter().all(|d| d.abs() as f64 <= tol) {
                unchanged += area(p);
            }
        }
        let differ = |k: Face| (0..t.n_t).filter(|&f| self.state[f] == k && face_max[f] > tol).count();
        Measured { step, fresh: differ(Face::Lone), moved: differ(Face::Moved), same: if unchanged >= all * (1. - 1e-6) { 1. } else { unchanged / all }, side }
    }

    /// The border of a hole lies on the old surface, so an edge takes the size of the change beside it;
    /// a flat diagonal is triangulation, and counts only if both its ends left the old surface.
    fn edges(&self, distances: &mut Distances, step: f64, face_max: &[f64], near: &mut [f32], side: &mut Side) {
        let (t, o, tol) = (self.t, self.o, self.opt.tol);
        let features = Features::new(t);
        // Short edges that show no change by themselves: their place in the list, and their ends.
        let mut doubtful: Vec<(usize, u32, u32)> = Vec::new();
        for h in 0..t.idx.len() {
            let twin = t.twin[h];
            if twin >= 0 && (twin as usize) < h {
                continue;
            }
            if self.state[h / 3] == Face::Same && (twin < 0 || self.state[twin as usize / 3] == Face::Same) {
                continue;
            }
            let (u, v) = (t.idx[h], t.idx[nxt(h)]);
            let (iu, iv) = (u as usize, v as usize);
            let feature = features.has(h);
            if self.exact[iu] && self.exact[iv] {
                let (mu, mv) = (self.map[iu] as u32, self.map[iv] as u32);
                let was = o.edges.find(&o.idx, mu, mv).max(o.edges.find(&o.idx, mv, mu));
                // An edge between flat triangles that became the rim of a hole is new to the eye.
                if was.is_some_and(|was| !(feature && is_flat(o, was))) {
                    continue;
                }
            }
            let val = if feature {
                let mut val = self.beside(distances, step, face_max, h);
                if twin >= 0 {
                    val = val.max(self.beside(distances, step, face_max, twin as usize));
                }
                // The corner a vertex is paired with may be far along the same edge, so its way there is only second best.
                if val <= tol { val.max(self.move_of(iu)).max(self.move_of(iv)) } else { val }
            } else {
                distances.vertex(iu).abs().min(distances.vertex(iv).abs())
            };
            for v in [u, v] {
                side.edges.extend(f32s(t.p(v)));
                side.edge_to.extend(self.target(distances, v as usize));
            }
            // Flat edges are stored below zero, so they can be drawn thinner.
            side.edge_val.push(if feature { val } else { -val - 1e-20 } as f32);
            if feature {
                near[iu] = near[iu].max(val as f32);
                near[iv] = near[iv].max(val as f32);
                if val <= tol && t.length(h) < step {
                    doubtful.push((side.edge_val.len() - 1, u, v));
                }
            }
        }
        // Beside a very short edge there is no room to see a change. A few of them that join two changed edges are part of their line.
        if doubtful.is_empty() {
            return;
        }
        let mut chain = UnionFind::new(t.n_v);
        for &(_, u, v) in &doubtful {
            chain.join(u, v);
        }
        let mut met: HashMap<u32, HashMap<u32, f32>> = HashMap::new();
        for v in doubtful.iter().flat_map(|e| [e.1, e.2]) {
            if near[v as usize] as f64 > tol {
                met.entry(chain.find(v)).or_default().insert(v, near[v as usize]);
            }
        }
        for (i, u, _) in doubtful {
            if let Some(ends) = met.get(&chain.find(u)).filter(|e| e.len() > 1) {
                side.edge_val[i] = ends.values().fold(f32::INFINITY, |m, &x| m.min(x));
            }
        }
    }

    /// Where a vertex is on the other version.
    fn target(&self, distances: &mut Distances, v: usize) -> [f32; 3] {
        if self.map[v] >= 0 {
            return f32s(self.o.p(self.map[v] as u32));
        }
        distances.vertex(v);
        distances.to[v]
    }

    /// The size of the change next to a half-edge. A big face can hold a change far away from it, so this looks at the surface right beside it.
    /// How large the change is shows only a little further in: at the rim of a hole, the old surface is still close.
    fn beside(&self, distances: &mut Distances, step: f64, face_max: &[f64], h: usize) -> f64 {
        let (t, tol, max) = (self.t, self.opt.tol, face_max[h / 3]);
        if max <= tol || distances.probe.is_none() {
            return max;
        }
        let ends = [h, nxt(h), prv(h)];
        let [a, b, c] = ends.map(|h| t.corner(h));
        let l = dist(a, b);
        let height = if l > 0. { 2. * t.face_area[h / 3] as f64 / l } else { 0. };
        let own = self.slack.map_or([0.; 3], |s| ends.map(|h| s[t.idx[h] as usize] as f64));
        let mut change = |depth: f64, most: f64| {
            let k = if height > 0. { most.min(depth / height) } else { most };
            distances.anywhere(mix(scale(add(a, b), 0.5), c, k), (own[0] + own[1]) / 2. * (1. - k) + own[2] * k).abs()
        };
        let near = change(step / 3., 1. / 3.);
        if near <= tol {
            return 0.;
        }
        [1., 2., 4.].iter().fold(near, |m, k| m.max(change(k * step, 2. / 3.))).min(max)
    }

    fn points(&self, distances: &mut Distances, near: &[f32], side: &mut Side) {
        let t = self.t;
        let mut touched = vec![false; t.n_v];
        for (c, &v) in t.idx.iter().enumerate() {
            touched[v as usize] |= self.state[c / 3] != Face::Same;
        }
        for v in (0..t.n_v).filter(|&v| touched[v] && !self.exact[v]) {
            let moved = self.map[v] >= 0;
            side.points.extend(f32s(t.p(v as u32)));
            side.point_to.extend(self.target(distances, v));
            side.point_val.push(distances.vertex(v).abs().max(if moved { self.move_of(v) } else { near[v] as f64 }) as f32);
            side.point_moved.push(moved);
        }
    }
}

/// What is the same everywhere on a face.
struct Facet {
    ids: [u32; 3],
    nrm: [V3; 3],
    face: [f32; 3],
    paired: bool,
}

fn area(p: &[[f32; 3]]) -> f64 {
    let [a, b, c] = [0, 1, 2].map(|k| p[k].map(|x| x as f64));
    len(cross(sub(b, a), sub(c, a))) / 2.
}

// ---- Places ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    Added,
    Removed,
    Reshaped,
}

/// One place on the model that changed.
#[derive(Clone, Debug)]
pub struct Region {
    pub center: V3,
    /// Where the change is largest.
    pub peak: V3,
    pub min: V3,
    pub max: V3,
    pub radius: f64,
    pub max_dev: f64,
    /// New surface outside the old shape.
    pub area_out: f64,
    /// New surface cut into the old shape.
    pub area_in: f64,
    pub kind: Change,
}

/// Cells of a grid that hold a change, joined to those beside them.
struct Voxels {
    cells: HashMap<[i32; 3], u32>,
    at: Vec<[i32; 3]>,
}

/// The most places to tell apart.
pub const MOST_REGIONS: usize = 200;

/// Group everything that differs by more than `tol` into separate places on the model, largest first.
pub fn regions(r: &Diff, tol: f64) -> Vec<Region> {
    let mut v = Voxels { cells: HashMap::new(), at: Vec::new() };
    // Each changed triangle, with its side and its cell.
    let mut triangles: Vec<(bool, usize, u32)> = Vec::new();
    for (new, s) in [(false, &r.a), (true, &r.b)] {
        for (i, (d, p)) in s.mesh.dev.chunks_exact(3).zip(s.mesh.pos.chunks_exact(3)).enumerate() {
            if d.iter().all(|d| d.abs() as f64 <= tol) {
                continue;
            }
            let cell = [0, 1, 2].map(|k| (p.iter().map(|q| q[k] as f64).sum::<f64>() / 3. / r.cell).floor() as i32);
            let next = v.at.len() as u32;
            let c = *v.cells.entry(cell).or_insert(next);
            if c == next {
                v.at.push(cell);
            }
            triangles.push((new, i, c));
        }
    }
    let mut join = UnionFind::new(v.at.len());
    for (i, c) in v.at.iter().enumerate() {
        for off in around() {
            if let Some(&j) = v.cells.get(&[c[0].wrapping_add(off[0]), c[1].wrapping_add(off[1]), c[2].wrapping_add(off[2])]) {
                join.join(i as u32, j);
            }
        }
    }
    let mut places: HashMap<u32, usize> = HashMap::new();
    let mut out: Vec<Region> = Vec::new();
    for (new, i, c) in triangles {
        let at = *places.entry(join.find(c)).or_insert(out.len());
        if at == out.len() {
            out.push(Region {
                center: [0.; 3],
                peak: [0.; 3],
                min: [f64::INFINITY; 3],
                max: [f64::NEG_INFINITY; 3],
                radius: 0.,
                max_dev: 0.,
                area_out: 0.,
                area_in: 0.,
                kind: Change::Reshaped,
            });
        }
        let g = &mut out[at];
        let mesh = if new { &r.b.mesh } else { &r.a.mesh };
        let mut sum = 0.;
        for c in i * 3..i * 3 + 3 {
            let (d, p) = (mesh.dev[c] as f64, mesh.pos[c].map(|x| x as f64));
            sum += d;
            for k in 0..3 {
                g.min[k] = g.min[k].min(p[k]);
                g.max[k] = g.max[k].max(p[k]);
            }
            if d.abs() > g.max_dev {
                g.max_dev = d.abs();
                g.peak = p;
            }
        }
        // Old surface left outside the new shape means material was taken away, and the reverse.
        let outward = if new { sum > 0. } else { sum < 0. };
        *(if outward { &mut g.area_out } else { &mut g.area_in }) += area(&mesh.pos[i * 3..i * 3 + 3]);
    }
    for g in &mut out {
        /// A place this much on one side is only that.
        const MOSTLY: f64 = 0.85;
        let all = g.area_out + g.area_in;
        let share = if all > 0. { g.area_out / all } else { 0. };
        g.kind = match share {
            s if s > MOSTLY => Change::Added,
            s if s < 1. - MOSTLY => Change::Removed,
            _ => Change::Reshaped,
        };
        g.center = scale(add(g.min, g.max), 0.5);
        g.radius = dist(g.min, g.max) / 2.;
    }
    out.sort_by(|a, b| b.max_dev.total_cmp(&a.max_dev).then((b.area_in + b.area_out).total_cmp(&(a.area_in + a.area_out))));
    out.truncate(MOST_REGIONS);
    out
}

/// Compares two versions of a model. `noise` also counts what may come from the triangles of a new export alone.
pub fn compare(old: &Model, new: &Model, noise: bool, budget: usize) -> Diff {
    /// Distances below this share of the model are rounding.
    const ROUNDING: f64 = 1e-5;
    fn input(m: &Model) -> Input<'_> {
        Input { t: &m.topo, nrm: &m.normals, tree: Some(m.tree()) }
    }
    diff(input(old), input(new), &Options { tol: new.topo.diag * ROUNDING, budget, clean: !noise })
}
