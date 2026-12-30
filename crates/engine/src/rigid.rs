//! Finding the one move and turn that takes one set of points to another.

use crate::diff::Probe;
use crate::mesh::Topo;
use crate::vec::*;

pub struct Fit {
    pub m: M4,
    pub rms: f64,
    /// In radians.
    pub angle: f64,
}

/// Best rotation and translation from each `p` to its `q` (Horn's quaternion method).
pub fn fit_rigid(pairs: &[(V3, V3)]) -> Fit {
    let n = pairs.len() as f64;
    let (cp, cq) = pairs.iter().fold(([0.; 3], [0.; 3]), |(a, b), (p, q)| (add(a, scale(*p, 1. / n)), add(b, scale(*q, 1. / n))));
    let mut s = [[0f64; 3]; 3];
    for (p, q) in pairs {
        let (a, b) = (sub(*p, cp), sub(*q, cq));
        for r in 0..3 {
            for c in 0..3 {
                s[r][c] += a[r] * b[c];
            }
        }
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = s;
    let (vectors, values) = jacobi([
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ]);
    let best = (1..4).fold(0, |b, i| if values[i] > values[b] { i } else { b });
    let [w, x, y, z] = [0, 1, 2, 3].map(|r| vectors[r][best]);
    let mut m = rotation([x, y, z, w]);
    let t = sub(cq, turn(&m, cp));
    m[12..15].copy_from_slice(&t);
    let e: f64 = pairs.iter().map(|(p, q)| len2(sub(apply(&m, *p), *q))).sum();
    Fit { m, rms: (e / n).sqrt(), angle: 2. * len([x, y, z]).atan2(w.abs()) }
}

/// Eigenvectors, in columns, and eigenvalues of a symmetric matrix.
fn jacobi(mut a: [[f64; 4]; 4]) -> ([[f64; 4]; 4], [f64; 4]) {
    let mut v = [[0f64; 4]; 4];
    for i in 0..4 {
        v[i][i] = 1.;
    }
    for _ in 0..60 {
        let dg: f64 = (0..4).map(|i| a[i][i] * a[i][i]).sum();
        let off: f64 = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        if off <= 1e-30 * dg {
            break;
        }
        for p in 0..4 {
            for q in p + 1..4 {
                if a[p][q] == 0. {
                    continue;
                }
                let th = (a[q][q] - a[p][p]) / (2. * a[p][q]);
                let t = (if th >= 0. { 1. } else { -1. }) / (th.abs() + (th * th + 1.).sqrt());
                let c = 1. / (t * t + 1.).sqrt();
                let s = t * c;
                for r in a.iter_mut() {
                    (r[p], r[q]) = (c * r[p] - s * r[q], s * r[p] + c * r[q]);
                }
                for k in 0..4 {
                    (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                }
                for r in v.iter_mut() {
                    (r[p], r[q]) = (c * r[p] - s * r[q], s * r[p] + c * r[q]);
                }
            }
        }
    }
    (v, [a[0][0], a[1][1], a[2][2], a[3][3]])
}

/// The whole model was only moved or turned.
#[derive(Clone, Debug)]
pub struct Rigid {
    pub shift: V3,
    /// In radians.
    pub angle: f64,
    pub m: M4,
}

/// The move from A to B if that is all that happened. `ab` has the new vertex of each old one, or -1.
pub fn find_rigid(a: &Topo, b: &Topo, ab: &[i32], exact: &[bool], diag: f64) -> Option<Rigid> {
    let paired: Vec<usize> = (0..a.n_v).filter(|&i| ab[i] >= 0).collect();
    let n = paired.len() as f64;
    let still = paired.iter().filter(|&&i| exact[i]).count() as f64;
    if n < 4. || n < a.n_v as f64 * 0.95 || n < b.n_v as f64 * 0.95 || still > n * 0.02 {
        return None;
    }
    let pairs: Vec<(V3, V3)> = paired.iter().map(|&i| (a.p(i as u32), b.p(ab[i] as u32))).collect();
    let r = fit_rigid(&pairs);
    // A mostly rigid move still counts when a few vertices were also edited.
    if r.rms > diag * 2e-3 {
        return None;
    }
    let c = scale(add(a.min, a.max), 0.5);
    Some(Rigid { shift: sub(apply(&r.m, c), c), angle: r.angle, m: r.m })
}

/// Line old up with new when nothing pairs up: match centres, then refine on the surface.
pub fn align(a: &Topo, probe: &mut Probe) -> M4 {
    /// About how many vertices to line up.
    const POINTS: usize = 1500;
    /// The worst part is probably what was edited, so leave it out of the fit.
    const KEEP: f64 = 0.7;
    let src: Vec<V3> = (0..a.n_v as u32).step_by((a.n_v / POINTS).max(1)).map(|i| a.p(i)).collect();
    let still = probe.t.diag * 1e-7;
    let centre = scale(sub(add(probe.t.min, probe.t.max), add(a.min, a.max)), 0.5);
    let mut run = |mut m: M4| {
        let mut rms = f64::INFINITY;
        for _ in 0..150 {
            let mut near: Vec<(f64, V3, V3)> = src
                .iter()
                .map(|&p| {
                    let c = probe.at(apply(&m, p), f64::INFINITY);
                    (c.d.abs(), p, c.p)
                })
                .collect();
            near.sort_by(|x, y| x.0.total_cmp(&y.0));
            near.truncate(((near.len() as f64 * KEEP) as usize).max(4));
            let r = fit_rigid(&near.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>());
            m = r.m;
            let done = (rms - r.rms).abs() < still;
            rms = r.rms;
            if done {
                break;
            }
        }
        (m, rms)
    };
    let (here, centred) = (run(IDENTITY), run(translation(centre)));
    if centred.1 < here.1 { centred.0 } else { here.0 }
}
