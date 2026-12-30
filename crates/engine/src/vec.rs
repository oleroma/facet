//! Small vector arithmetic in f64, because positions in files are f32 and sums of them lose digits.

pub type V3 = [f64; 3];
/// Column-major, as graphics cards take it.
pub type M4 = [f64; 16];

pub const IDENTITY: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// Point `i` of a list of xyz.
#[inline(always)]
pub fn at(p: &[f32], i: usize) -> V3 {
    let q = &p[i * 3..i * 3 + 3];
    [q[0] as f64, q[1] as f64, q[2] as f64]
}
#[inline(always)]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline(always)]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline(always)]
pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
#[inline(always)]
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline(always)]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline(always)]
pub fn len2(a: V3) -> f64 {
    dot(a, a)
}
#[inline(always)]
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
#[inline(always)]
pub fn dist(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}
#[inline(always)]
pub fn mix(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}
/// The same direction with length 1; zero stays zero.
#[inline(always)]
pub fn unit(a: V3) -> V3 {
    let l = len(a);
    if l > 0. { scale(a, 1. / l) } else { a }
}
#[inline(always)]
pub fn f32s(a: V3) -> [f32; 3] {
    [a[0] as f32, a[1] as f32, a[2] as f32]
}

pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}
/// Moves a point.
#[inline(always)]
pub fn apply(m: &M4, p: V3) -> V3 {
    [m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12], m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13], m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14]]
}
/// Turns a direction, leaving out the shift.
#[inline(always)]
pub fn turn(m: &M4, p: V3) -> V3 {
    [m[0] * p[0] + m[4] * p[1] + m[8] * p[2], m[1] * p[0] + m[5] * p[1] + m[9] * p[2], m[2] * p[0] + m[6] * p[1] + m[10] * p[2]]
}
/// How much a matrix grows volumes; below zero it mirrors.
pub fn determinant3(m: &M4) -> f64 {
    dot([m[0], m[1], m[2]], cross([m[4], m[5], m[6]], [m[8], m[9], m[10]]))
}
/// The matrix that turns normals: the cofactors of the upper 3x3, with the sign that keeps them outside.
pub fn normal_matrix(m: &M4) -> M4 {
    let (x, y, z) = ([m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]);
    let s = if determinant3(m) < 0. { -1. } else { 1. };
    let (a, b, c) = (scale(cross(y, z), s), scale(cross(z, x), s), scale(cross(x, y), s));
    [a[0], a[1], a[2], 0., b[0], b[1], b[2], 0., c[0], c[1], c[2], 0., 0., 0., 0., 1.]
}
pub fn translation(t: V3) -> M4 {
    let mut m = IDENTITY;
    m[12..15].copy_from_slice(&t);
    m
}
pub fn scaling(s: V3) -> M4 {
    let mut m = IDENTITY;
    (m[0], m[5], m[10]) = (s[0], s[1], s[2]);
    m
}
/// From a quaternion x, y, z, w.
pub fn rotation(q: [f64; 4]) -> M4 {
    let l = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    if l == 0. {
        return IDENTITY;
    }
    let [x, y, z, w] = q.map(|v| v / l);
    [
        1. - 2. * (y * y + z * z),
        2. * (x * y + w * z),
        2. * (x * z - w * y),
        0.,
        2. * (x * y - w * z),
        1. - 2. * (x * x + z * z),
        2. * (y * z + w * x),
        0.,
        2. * (x * z + w * y),
        2. * (y * z - w * x),
        1. - 2. * (x * x + y * y),
        0.,
        0.,
        0.,
        0.,
        1.,
    ]
}
/// A turn around an axis, in radians.
pub fn axis_angle(axis: V3, angle: f64) -> M4 {
    let a = unit(axis);
    let (s, c) = (angle / 2.).sin_cos();
    rotation([a[0] * s, a[1] * s, a[2] * s, c])
}
/// The inverse of any matrix that has one.
pub fn invert(m: &M4) -> Option<M4> {
    let mut a = [[0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[c * 4 + r];
        }
        a[r][4 + r] = 1.;
    }
    for c in 0..4 {
        let best = (c..4).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[best][c] == 0. {
            return None;
        }
        a.swap(c, best);
        let k = a[c][c];
        a[c].iter_mut().for_each(|x| *x /= k);
        for r in (0..4).filter(|&r| r != c) {
            let k = a[r][c];
            for j in 0..8 {
                a[r][j] -= k * a[c][j];
            }
        }
    }
    let mut o = [0.; 16];
    for r in 0..4 {
        for c in 0..4 {
            o[c * 4 + r] = a[r][4 + c];
        }
    }
    Some(o)
}
