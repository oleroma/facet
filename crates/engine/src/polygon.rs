//! Cutting polygons into triangles.

use crate::vec::*;

/// Triangles of a polygon, as places in `v`. A fan where that is right, else around its inward corners.
pub fn triangles(pos: &[f32], v: &[u32]) -> Vec<[usize; 3]> {
    let n = v.len();
    let fan = || (2..n).map(|k| [0, k - 1, k]).collect();
    if n < 4 {
        return fan();
    }
    let p = |k: usize| at(pos, v[k] as usize);
    let normals: Vec<V3> = (2..n).map(|k| cross(sub(p(k - 1), p(0)), sub(p(k), p(0)))).collect();
    let up = normals.iter().fold([0.; 3], |s, &m| add(s, m));
    if normals.iter().all(|&m| dot(m, up) >= 0.) {
        return fan();
    }
    // Seen along its largest direction, keeping the way it is wound.
    let [x, y, z] = up.map(f64::abs);
    let i = if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    };
    let (a, b) = if up[i] > 0. { ((i + 1) % 3, (i + 2) % 3) } else { ((i + 2) % 3, (i + 1) % 3) };
    let flat: Vec<[f64; 2]> = (0..n).map(|k| [p(k)[a], p(k)[b]]).collect();
    ears(&flat)
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Cuts off one corner after another. The outline runs counterclockwise and may touch itself.
pub fn ears(p: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(p.len().saturating_sub(2));
    let mut at = 0;
    let mut tries = 0;
    while left.len() > 3 {
        let n = left.len();
        let [i, j, k] = [(at + n - 1) % n, at % n, (at + 1) % n].map(|x| left[x]);
        let (a, b, c) = (p[i], p[j], p[k]);
        let corner = turn(a, b, c);
        let clear = || {
            left.iter().all(|&q| {
                let q = p[q];
                q == a || q == b || q == c || turn(a, b, q) < 0. || turn(b, c, q) < 0. || turn(c, a, q) < 0.
            })
        };
        // After a full round without an ear the outline crosses itself; cut anyway rather than leave a gap.
        if (corner > 0. && clear()) || corner == 0. || tries > n {
            out.push([i, j, k]);
            left.remove(at % n);
            tries = 0;
            // Stay near the cut's other side, so that a round shape is not cut into one long fan.
            at = if at % n >= left.len() { 0 } else { at % n };
        } else {
            tries += 1;
            at = (at + 1) % n;
        }
    }
    if let [i, j, k] = left[..] {
        out.push([i, j, k]);
    }
    out
}
