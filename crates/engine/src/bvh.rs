//! A tree of boxes around triangles, to find the closest one to a point or the first one along a ray.

use crate::mesh::Topo;
use crate::vec::*;

/// A leaf holds up to this many triangles.
const LEAF: usize = 8;
/// Halves with more triangles than this are built side by side.
const SPLIT_WORK: usize = 60_000;

#[derive(Clone, Copy)]
struct Node {
    min: [f32; 3],
    max: [f32; 3],
    /// First place in the list of faces for a leaf, else the second child. The first child follows its parent.
    a: u32,
    /// Triangles in a leaf, 0 for a branch.
    count: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    faces: Vec<u32>,
}

/// The closest point of a mesh.
#[derive(Clone, Copy)]
pub struct Closest {
    pub face: usize,
    pub d2: f64,
    pub p: V3,
}

struct Builder<'a> {
    t: &'a Topo,
    centers: &'a [[f32; 3]],
}

impl Builder<'_> {
    /// Builds the tree of `faces`, which start at `from` in the whole list.
    fn build(&self, faces: &mut [u32], from: usize) -> Vec<Node> {
        if faces.len() <= LEAF {
            let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            for &f in faces.iter() {
                for &v in &self.t.idx[f as usize * 3..f as usize * 3 + 3] {
                    let p = &self.t.pos[v as usize * 3..v as usize * 3 + 3];
                    grow(&mut min, &mut max, p, p);
                }
            }
            return vec![Node { min, max, a: from as u32, count: faces.len() as u32 }];
        }
        let mid = self.divide(faces);
        let big = faces.len() > SPLIT_WORK;
        let (l, r) = faces.split_at_mut(mid);
        let (left, right) = if big {
            std::thread::scope(|s| {
                let right = s.spawn(|| self.build(r, from + mid));
                (self.build(l, from), right.join().expect("a tree is built without panics"))
            })
        } else {
            (self.build(l, from), self.build(r, from + mid))
        };
        let (mut min, mut max) = (left[0].min, left[0].max);
        grow(&mut min, &mut max, &right[0].min, &right[0].max);
        let mut nodes = Vec::with_capacity(1 + left.len() + right.len());
        nodes.push(Node { min, max, a: 1 + left.len() as u32, count: 0 });
        for (part, shift) in [(left, 1), (right, nodes[0].a)] {
            nodes.extend(part.into_iter().map(|n| if n.count == 0 { Node { a: n.a + shift, ..n } } else { n }));
        }
        nodes
    }

    /// Sorts the faces into two halves of the longest side of the space their centres take.
    fn divide(&self, faces: &mut [u32]) -> usize {
        let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &f in faces.iter() {
            let c = &self.centers[f as usize];
            grow(&mut min, &mut max, c, c);
        }
        let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let k = if size[0] >= size[1] && size[0] >= size[2] {
            0
        } else if size[1] >= size[2] {
            1
        } else {
            2
        };
        let half = min[k] + size[k] / 2.;
        let mut n = 0;
        for i in 0..faces.len() {
            if self.centers[faces[i] as usize][k] < half {
                faces.swap(i, n);
                n += 1;
            }
        }
        // All in one place, or far from even: cut the list in the middle, so the tree stays shallow.
        if n * 64 < faces.len() || (faces.len() - n) * 64 < faces.len() {
            n = faces.len() / 2;
            faces.select_nth_unstable_by(n, |&a, &b| self.centers[a as usize][k].total_cmp(&self.centers[b as usize][k]));
        }
        n
    }
}

#[inline(always)]
fn grow(min: &mut [f32; 3], max: &mut [f32; 3], lo: &[f32], hi: &[f32]) {
    for k in 0..3 {
        min[k] = min[k].min(lo[k]);
        max[k] = max[k].max(hi[k]);
    }
}

/// The closest point of face f. (Ericson, Real-Time Collision Detection 5.1.5.)
#[inline(always)]
pub fn on_face(t: &Topo, f: usize, p: V3) -> Closest {
    let (a, b, c) = (t.corner(f * 3), t.corner(f * 3 + 1), t.corner(f * 3 + 2));
    let (u, v) = (sub(b, a), sub(c, a));
    let (pa, pb, pc) = (sub(p, a), sub(p, b), sub(p, c));
    let (d1, d2, d3, d4, d5, d6) = (dot(u, pa), dot(v, pa), dot(u, pb), dot(v, pb), dot(u, pc), dot(v, pc));
    let (vc, vb, va) = (d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4);
    let q = if d1 <= 0. && d2 <= 0. {
        a
    } else if d3 >= 0. && d4 <= d3 {
        b
    } else if vc <= 0. && d1 >= 0. && d3 <= 0. && d1 - d3 > 0. {
        add(a, scale(u, d1 / (d1 - d3)))
    } else if d6 >= 0. && d5 <= d6 {
        c
    } else if vb <= 0. && d2 >= 0. && d6 <= 0. {
        add(a, scale(v, d2 / (d2 - d6)))
    } else if va <= 0. && d4 - d3 >= 0. && d5 - d6 >= 0. {
        mix(b, c, (d4 - d3) / (d4 - d3 + (d5 - d6)))
    } else {
        let n = 1. / (va + vb + vc);
        add(a, add(scale(u, vb * n), scale(v, vc * n)))
    };
    Closest { face: f, d2: len2(sub(p, q)), p: q }
}

impl Bvh {
    pub fn new(t: &Topo) -> Self {
        Self::of(t, (0..t.n_t as u32).collect())
    }
    /// A tree of only some faces.
    pub fn of(t: &Topo, mut faces: Vec<u32>) -> Self {
        let mut centers = vec![[0f32; 3]; t.n_t];
        for &f in &faces {
            let f = f as usize;
            let s = add(add(t.corner(f * 3), t.corner(f * 3 + 1)), t.corner(f * 3 + 2));
            centers[f] = f32s(scale(s, 1. / 3.));
        }
        let nodes = Builder { t, centers: &centers }.build(&mut faces, 0);
        Bvh { nodes, faces }
    }

    /// The first face in the tree, to begin a search with.
    pub fn first(&self) -> usize {
        self.faces.first().map_or(0, |&f| f as usize)
    }

    /// Closest face nearer than `max` (squared).
    pub fn closest(&self, t: &Topo, p: V3, max: f64) -> Option<Closest> {
        let to_box = |n: &Node| {
            (0..3).fold(0., |s, k| {
                let (lo, hi) = (n.min[k] as f64, n.max[k] as f64);
                let d = if p[k] < lo {
                    lo - p[k]
                } else if p[k] > hi {
                    p[k] - hi
                } else {
                    0.
                };
                s + d * d
            })
        };
        let mut best: Option<Closest> = None;
        let mut lim = max;
        let mut stack = [(0u32, 0f64); 96];
        let mut top = 1;
        stack[0] = (0, -1.);
        while top > 0 {
            top -= 1;
            let (mut n, score) = stack[top];
            if score >= lim {
                continue;
            }
            loop {
                let node = &self.nodes[n as usize];
                if node.count > 0 || self.faces.is_empty() {
                    for &f in &self.faces[node.a as usize..(node.a + node.count) as usize] {
                        let c = on_face(t, f as usize, p);
                        if c.d2 < best.map_or(f64::INFINITY, |b| b.d2) {
                            best = Some(c);
                            lim = lim.min(c.d2);
                        }
                    }
                    break;
                }
                let (l, r) = (n + 1, node.a);
                let (dl, dr) = (to_box(&self.nodes[l as usize]), to_box(&self.nodes[r as usize]));
                let ((near, dn), (far, df)) = if dr < dl { ((r, dr), (l, dl)) } else { ((l, dl), (r, dr)) };
                if df < lim {
                    stack[top] = (far, df);
                    top += 1;
                }
                if dn >= lim {
                    break;
                }
                n = near;
            }
        }
        best
    }

    /// The first face along a ray, from either side, nearer than `max`: its distance in lengths of `dir`, and the face.
    pub fn ray(&self, t: &Topo, from: V3, dir: V3, max: f64) -> Option<(f64, usize)> {
        let inv = dir.map(|x| 1. / x);
        let enter = |n: &Node, lim: f64| {
            let (mut lo, mut hi) = (0f64, lim);
            for k in 0..3 {
                let (a, b) = ((n.min[k] as f64 - from[k]) * inv[k], (n.max[k] as f64 - from[k]) * inv[k]);
                // A ray inside the plane of a side gives no number; min and max then keep the other one.
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
            (lo <= hi * (1. + 1e-12)).then_some(lo)
        };
        let mut best = None;
        let mut lim = max;
        let mut stack = vec![(0u32, 0f64)];
        while let Some((n, score)) = stack.pop() {
            if score > lim {
                continue;
            }
            let node = &self.nodes[n as usize];
            if node.count == 0 && !self.faces.is_empty() {
                let mut kids = [n + 1, node.a].map(|c| enter(&self.nodes[c as usize], lim).map(|d| (c, d)));
                if let [Some(l), Some(r)] = kids
                    && l.1 < r.1
                {
                    kids.swap(0, 1);
                }
                stack.extend(kids.into_iter().flatten());
                continue;
            }
            for &f in &self.faces[node.a as usize..(node.a + node.count) as usize] {
                if let Some(d) = hit(t, f as usize, from, dir)
                    && d < lim
                {
                    lim = d;
                    best = Some((d, f as usize));
                }
            }
        }
        best
    }
}

/// Where a ray meets a face, in lengths of `dir`. (Möller and Trumbore.)
fn hit(t: &Topo, f: usize, from: V3, dir: V3) -> Option<f64> {
    let a = t.corner(f * 3);
    let (u, v) = (sub(t.corner(f * 3 + 1), a), sub(t.corner(f * 3 + 2), a));
    let p = cross(dir, v);
    let det = dot(u, p);
    if det == 0. {
        return None;
    }
    let s = sub(from, a);
    let x = dot(s, p) / det;
    let q = cross(s, u);
    let y = dot(dir, q) / det;
    // A little over the border, so no ray slips through between two faces.
    const OVER: f64 = 1e-9;
    let d = dot(v, q) / det;
    (x >= -OVER && y >= -OVER && x + y <= 1. + OVER && d >= 0.).then_some(d)
}
