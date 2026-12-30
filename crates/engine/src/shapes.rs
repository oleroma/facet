//! Small solids for tests and the sample repository.

use crate::mesh::Flat;
use crate::parse::iota;
use crate::polygon::ears;
use std::f64::consts::{PI, TAU};

pub fn soup_of(points: impl IntoIterator<Item = [f64; 3]>) -> Flat {
    let pos: Vec<f32> = points.into_iter().flatten().map(|x| x as f32).collect();
    Flat { index: iota(pos.len() / 3), pos, nrm: None }
}

/// A grid of quads over (u, v), each made of two triangles.
fn sheet(nu: usize, nv: usize, at: impl Fn(usize, usize) -> [f64; 3]) -> Flat {
    let pos = (0..=nv).flat_map(|v| (0..=nu).map(move |u| (u, v))).flat_map(|(u, v)| at(u, v)).map(|x| x as f32).collect();
    let id = |u: usize, v: usize| (v * (nu + 1) + u) as u32;
    let index =
        (0..nv).flat_map(|v| (0..nu).map(move |u| (u, v))).flat_map(|(u, v)| [id(u + 1, v), id(u, v), id(u + 1, v + 1), id(u, v), id(u, v + 1), id(u + 1, v + 1)]).collect();
    Flat { pos, index, nrm: None }
}

pub fn block(w: f64, h: f64, d: f64) -> Flat {
    plate(w, h, d, &[], 1).shifted([0., 0., -d / 2.])
}

pub fn ball(r: f64, around: usize, down: usize) -> Flat {
    let mut f = sheet(around, down, |u, v| {
        let (a, b) = (u as f64 / around as f64 * TAU, v as f64 / down as f64 * PI);
        let ring = if v == 0 || v == down { 0. } else { r * b.sin() };
        // The last column is the first one again, to the last digit.
        let a = if u == around { 0. } else { a };
        [-ring * a.cos(), r * b.cos(), ring * a.sin()]
    });
    // At the poles one of each two triangles has no area.
    let tri: Vec<[u32; 3]> = f
        .index
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .filter(|t| {
            let p = |i: u32| &f.pos[i as usize * 3..i as usize * 3 + 3];
            p(t[0]) != p(t[1]) && p(t[1]) != p(t[2]) && p(t[2]) != p(t[0])
        })
        .collect();
    f.index = tri.into_flattened();
    f
}

/// A tube tied into a knot.
pub fn knot(r: f64, tube: f64, along: usize, around: usize) -> Flat {
    use crate::vec::*;
    let curve = |u: f64| {
        let q = 1.5 * u;
        [r * (2. + q.cos()) * 0.5 * u.cos(), r * (2. + q.cos()) * 0.5 * u.sin(), r * q.sin() * 0.5]
    };
    sheet(along, around, |i, j| {
        let (i, j) = (i % along, j % around);
        let u = i as f64 / along as f64 * 2. * TAU;
        let (p, q) = (curve(u), curve(u + 0.01));
        let t = sub(q, p);
        let b = unit(cross(t, add(p, q)));
        let n = unit(cross(b, t));
        let (s, c) = (j as f64 / around as f64 * TAU).sin_cos();
        add(p, add(scale(n, -tube * c), scale(b, tube * s)))
    })
}

#[derive(Clone, Copy)]
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// Straight pieces around it.
    pub n: usize,
}

/// A plate with round holes, from z = 0 up to `d`, its walls cut into `steps`.
pub fn plate(w: f64, h: f64, d: f64, holes: &[Hole], steps: usize) -> Flat {
    let outer = vec![[-w / 2., -h / 2.], [w / 2., -h / 2.], [w / 2., h / 2.], [-w / 2., h / 2.]];
    let rims: Vec<Vec<[f64; 2]>> = holes
        .iter()
        .map(|o| {
            (0..o.n)
                .map(|i| {
                    let a = -(i as f64) / o.n as f64 * TAU;
                    [o.x + o.r * a.cos(), o.y + o.r * a.sin()]
                })
                .collect()
        })
        .collect();
    let outline = bridged(&outer, &rims);
    let mut points = Vec::new();
    for t in ears(&outline) {
        let p = t.map(|k| outline[k]);
        points.extend(p.iter().rev().map(|q| [q[0], q[1], 0.]));
        points.extend(p.iter().map(|q| [q[0], q[1], d]));
    }
    for ring in std::iter::once(&outer).chain(&rims) {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            for s in 0..steps {
                let (lo, hi) = (d * s as f64 / steps as f64, d * (s + 1) as f64 / steps as f64);
                points.extend([[a[0], a[1], lo], [b[0], b[1], lo], [b[0], b[1], hi], [a[0], a[1], lo], [b[0], b[1], hi], [a[0], a[1], hi]]);
            }
        }
    }
    soup_of(points)
}

/// One outline that goes in to each hole and back out, so that it can be cut into triangles.
fn bridged(outer: &[[f64; 2]], holes: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let mut out = outer.to_vec();
    let mut holes: Vec<&Vec<[f64; 2]>> = holes.iter().collect();
    let right = |h: &[[f64; 2]]| (0..h.len()).max_by(|&i, &j| h[i][0].total_cmp(&h[j][0])).expect("a hole has corners");
    holes.sort_by(|a, b| b[right(b)][0].total_cmp(&a[right(a)][0]));
    for h in holes {
        let k = right(h);
        let p = h[k];
        // The nearest corner that sees the hole; crossing no side is enough here.
        let sees = |q: [f64; 2]| {
            (0..out.len()).all(|i| {
                let (a, b) = (out[i], out[(i + 1) % out.len()]);
                let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                a == q || b == q || side(p, q, a) * side(p, q, b) > 0. || side(a, b, p) * side(a, b, q) > 0.
            })
        };
        let far = |q: [f64; 2]| (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        let j = (0..out.len()).filter(|&j| out[j][0] >= p[0] && sees(out[j])).min_by(|&i, &j| far(out[i]).total_cmp(&far(out[j]))).expect("a hole is inside the plate");
        let way: Vec<[f64; 2]> = (0..=h.len()).map(|i| h[(k + i) % h.len()]).chain([out[j]]).collect();
        out.splice(j + 1..j + 1, way);
    }
    out
}

pub fn join(parts: &[Flat]) -> Flat {
    let mut out = Flat::default();
    for f in parts {
        let n = out.pos.len() as u32 / 3;
        out.pos.extend(&f.pos);
        out.index.extend(f.index.iter().map(|i| i + n));
    }
    out
}

impl Flat {
    pub fn shifted(mut self, by: [f64; 3]) -> Flat {
        for p in self.pos.chunks_exact_mut(3) {
            for k in 0..3 {
                p[k] = (p[k] as f64 + by[k]) as f32;
            }
        }
        self
    }
    /// The same triangles in a file that shares no vertices.
    pub fn loose(&self) -> Flat {
        Flat { pos: crate::mesh::soup(self), index: iota(self.index.len()), nrm: None }
    }
}
