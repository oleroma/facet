//! The mesh, the comparison and the parsers of plain triangles.

use facet_engine::diff::*;
use facet_engine::mesh::*;
use facet_engine::parse::*;
use facet_engine::rigid::align;
use facet_engine::shapes::*;
use facet_engine::vec::*;
use std::f64::consts::TAU;
use std::sync::Arc;

type P = [f64; 3];

fn compare(a: &Flat, b: &Flat, tol: Option<f64>, clean: bool) -> Diff {
    let (ta, tb) = (topo(a), topo(b));
    let (na, nb) = (corner_normals(a, &ta), corner_normals(b, &tb));
    let tol = tol.unwrap_or(tb.diag * 1e-5);
    diff(Input { t: &ta, nrm: &na, tree: None }, Input { t: &tb, nrm: &nb, tree: None }, &Options { tol, budget: BUDGET, clean })
}
fn run(a: &Flat, b: &Flat) -> Diff {
    compare(a, b, None, true)
}
fn places(d: &Diff) -> Vec<Region> {
    regions(d, d.noise_floor())
}
/// The same triangles in another order.
fn shuffled(f: &Flat) -> Flat {
    let mut t: Vec<(usize, &[u32])> = f.index.chunks_exact(3).enumerate().map(|(i, t)| (i * 7919 % 10007, t)).collect();
    t.sort_by_key(|x| x.0);
    Flat { index: t.into_iter().flat_map(|x| x.1.to_vec()).collect(), ..f.clone() }
}
fn cube() -> Flat {
    block(10., 10., 10.)
}
fn rope() -> Flat {
    knot(10., 3., 200, 24)
}
fn hole(x: f64, r: f64, n: usize) -> Hole {
    Hole { x, y: 0., r, n }
}
fn drilled(holes: &[Hole]) -> Flat {
    plate(40., 40., 4., holes, 1)
}
#[track_caller]
fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

#[test]
fn measures_a_cube() {
    let t = topo(&cube());
    let s = stats(&t);
    assert_eq!((s.vertices, s.triangles, s.watertight, s.shells), (8, 12, true, 1));
    close(s.volume, 1000., 1e-3);
    close(s.area, 600., 1e-3);
    assert_eq!(feature_edges(&t).len() / 6, 12);
}

// ---- Comparing ----

#[test]
fn finds_nothing_between_equal_meshes_even_in_another_face_order() {
    assert!(run(&rope(), &rope()).identical);
    assert!(run(&rope(), &shuffled(&rope())).identical);
    let double = join(&[cube(), cube()]);
    assert!(run(&double, &double).identical, "also with doubled faces");
}

#[test]
fn tracks_one_tiny_moved_vertex_as_moved() {
    for mut b in [rope(), shuffled(&rope())] {
        let p = f32s(topo(&b).p(1234));
        for q in b.pos.chunks_exact_mut(3).filter(|q| **q == p) {
            q[0] += 0.01;
        }
        let d = compare(&rope(), &b, Some(1e-4), true);
        let c = &d.counts;
        assert_eq!((c.v_moved, c.v_added, c.v_removed, c.f_moved, c.f_added, c.f_removed), (1, 0, 0, 6, 0, 0));
        close(d.max_move, 0.01, 5e-5);
        assert_eq!(regions(&d, 1e-4).len(), 1);
    }
}

#[test]
fn calls_a_retriangulated_face_the_same_shape() {
    let d = run(&plate(20., 20., 2., &[], 1), &plate(20., 20., 2., &[], 4));
    assert!(!d.identical);
    assert!(d.max_dev < 1e-5);
    assert!(places(&d).is_empty());
}

#[test]
fn shows_a_hole_drilled_in_the_middle_of_two_big_triangles() {
    let d = compare(&drilled(&[]), &drilled(&[hole(8., 3., 32)]), Some(1e-4), true);
    let r = regions(&d, 1e-4);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].kind, Change::Removed);
    close(r[0].center[0], 8., 0.5);
    assert!(r[0].radius < 6.);
    // Old surface over the hole: two discs. New surface: the hole's wall. Nothing else differs.
    let m = &d.a.mesh;
    let mut area = 0.;
    for (dev, p) in m.dev.chunks_exact(3).zip(m.pos.chunks_exact(3)).filter(|(d, _)| d.iter().all(|d| d.abs() > 1e-4)) {
        let [a, b, c] = [0, 1, 2].map(|k| p[k].map(|x| x as f64));
        area += len(cross(sub(b, a), sub(c, a))) / 2.;
        assert!(dev[0] > 0.);
    }
    assert!(m.dev.len() / 3 < 60_000);
    assert!(area > 2. * 28.1 * 0.9 && area < 2. * 28.3, "{area}");
}

#[test]
fn separates_two_holes_and_a_boss_from_a_hole() {
    let d = compare(&drilled(&[]), &drilled(&[hole(8., 3., 32), hole(-8., 2., 32)]), Some(1e-4), true);
    assert_eq!(regions(&d, 1e-4).len(), 2);
    let d = compare(&drilled(&[]), &join(&[drilled(&[]), block(5., 5., 5.).shifted([10., 10., 6.5])]), Some(1e-4), true);
    let r = regions(&d, 1e-4);
    assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>(), [Change::Added]);
}

#[test]
fn signs_growth_and_shrinkage() {
    let d = compare(&ball(10., 40, 30), &ball(10.5, 40, 30), Some(1e-4), true);
    assert!(d.b.mesh.dev.iter().all(|&d| d > 0.));
    assert!(d.a.mesh.dev.iter().all(|&d| d < 0.));
    assert!(d.max_dev > 0.48 && d.max_dev < 0.51, "{}", d.max_dev);
}

#[test]
fn recognises_a_whole_model_move() {
    let shift = run(&rope(), &rope().shifted([3., 0., -1.])).rigid.expect("it only moved").shift;
    close(dist(shift, [3., 0., -1.]), 0., 0.01);
}

#[test]
fn pairs_one_moved_part_of_an_assembly() {
    let (screw, far) = (ball(2., 16, 12), ball(1., 8, 6));
    let a = join(&[rope(), screw.clone().shifted([30., 0., 0.])]);
    let b = join(&[far.shifted([0., 40., 0.]), rope(), screw.shifted([32., 0., 0.])]);
    let d = run(&a, &b);
    assert_eq!(d.counts.v_removed, 0);
    close(d.max_move, 2., 1e-4);
}

#[test]
fn aligns_a_turned_copy_with_another_face_order() {
    let m = mul(&translation([1., 0., 0.]), &axis_angle([0., 0., 1.], 0.15));
    let mut b = rope();
    for p in b.pos.chunks_exact_mut(3) {
        let q = f32s(apply(&m, [p[0] as f64, p[1] as f64, p[2] as f64]));
        p.copy_from_slice(&q);
    }
    let (ta, tb) = (topo(&shuffled(&rope())), topo(&b));
    let found = align(&ta, &mut Probe::new(&tb, Arc::new(Tree::new(&tb))));
    close(dist(apply(&found, [10., 0., 0.]), apply(&m, [10., 0., 0.])), 0., 0.05);
}

#[test]
fn does_not_take_a_regular_shape_written_from_another_segment_for_a_turned_one() {
    const N: usize = 48;
    let p = |i: usize, z: f64| {
        let a = (i % N) as f64 / N as f64 * TAU;
        [5. * a.cos(), 5. * a.sin(), z]
    };
    let tube = |from: usize| soup_of((from..from + N).flat_map(|i| [p(i, 0.), p(i + 1, 0.), p(i + 1, 9.), p(i, 0.), p(i + 1, 9.), p(i, 9.)]));
    assert!(run(&tube(0), &tube(7)).identical);
    close(run(&tube(0), &tube(0).shifted([3., 0., 0.])).rigid.expect("it only moved").shift[0], 3., 1e-3);
}

#[test]
fn keeps_two_far_changes_apart_on_a_big_model_that_was_meshed_again() {
    let big = |n: usize, blocks: &[f64]| {
        let balls = (0..5).map(|i| ball(10., n, n).shifted([i as f64 * 30., 0., 0.]));
        join(&balls.chain(blocks.iter().map(|&x| block(4., 4., 4.).shifted([x, 0., 20.]))).collect::<Vec<_>>()).loose()
    };
    assert_eq!(places(&run(&big(80, &[]), &big(90, &[0., 120.]))).len(), 2);
}

#[test]
fn shows_a_small_change_beside_a_coarse_curve_that_stayed_the_same() {
    let coarse = ball(20., 16, 12).shifted([60., 0., 0.]);
    let a = join(&[coarse.clone(), drilled(&[])]);
    let b = join(&[coarse, plate(40., 40., 3.7, &[], 1), block(1., 1., 1.).shifted([-40., 0., 0.])]);
    let mut kinds: Vec<String> = places(&run(&a, &b)).iter().map(|r| format!("{:?}", r.kind)).collect();
    kinds.sort();
    assert_eq!(kinds, ["Added", "Removed"]);
}

#[test]
fn draws_the_rim_of_a_hole_as_strong_as_the_hole_changed_there() {
    // The new hole is 1 wider and 0.5 to the side. Its corners are elsewhere, so many are paired with corners far along the old rim.
    const N: usize = 24;
    let ring = |r: f64, turn: f64, aside: f64| {
        let at = move |i: usize, radius: f64, z: f64, inner: bool| {
            let a = if inner { turn } else { 0. } + i as f64 * TAU / N as f64;
            [radius * a.cos() + if inner { aside } else { 0. }, radius * a.sin(), z]
        };
        soup_of((0..N).flat_map(move |i| {
            [[10., 5., r, 5.], [r, 5., r, -5.], [r, -5., 10., -5.], [10., -5., 10., 5.]].into_iter().flat_map(move |[p, y, q, z]| {
                let (a, b, c, d) = (at(i, p, y, p == r), at(i + 1, p, y, p == r), at(i + 1, q, z, q == r), at(i, q, z, q == r));
                [a, c, b, a, d, c]
            })
        }))
    };
    let d = run(&ring(5., 0., 0.), &ring(6., 0.6, 0.5));
    let mut rim: Vec<(f32, f32)> =
        d.b.edges
            .chunks_exact(6)
            .zip(&d.b.edge_val)
            .filter(|(e, v)| **v >= 0. && e[2] == 5. && e[5] == 5. && e[0].hypot(e[1]) < 8.)
            .map(|(e, v)| ((e[0] + e[3]) / 2., *v))
            .collect();
    rim.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(rim.len(), N);
    // 0.5 on one side, 1.5 on the other.
    let (low, high) = (rim[0].1, rim[N - 1].1);
    assert!((0.3..0.7).contains(&low) && (1.2..1.7).contains(&high), "{low} {high}");
}

/// A round hole whose rim has a few edges much shorter than the others, as cutting a mesh leaves them.
mod outline_of_a_hole {
    use super::*;

    type Q = [f64; 2];
    fn rim() -> Vec<Q> {
        (0..24).flat_map(|i| if i == 0 { vec![0., 0.002, 0.004] } else { vec![i as f64 * TAU / 24.] }).map(|a: f64| [3. * a.cos(), 3. * a.sin()]).collect()
    }
    fn outer() -> Vec<Q> {
        rim()
            .iter()
            .map(|p| {
                let k = 10. / p[0].abs().max(p[1].abs());
                [p[0] * k, p[1] * k]
            })
            .collect()
    }
    fn on(p: Q, z: f64) -> P {
        [p[0], p[1], z]
    }
    fn quads(f: impl Fn(usize, usize) -> [P; 4]) -> Vec<P> {
        let n = rim().len();
        (0..n)
            .flat_map(|i| {
                let [a, b, c, d] = f(i, (i + 1) % n);
                [a, b, c, a, c, d]
            })
            .collect()
    }
    fn walls() -> Vec<P> {
        let o = outer();
        quads(|i, j| [on(o[i], 0.), on(o[j], 0.), on(o[j], 2.), on(o[i], 2.)])
    }
    fn base() -> Vec<P> {
        let (r, o) = (rim(), outer());
        [quads(|i, j| [on(r[i], 2.), on(o[i], 2.), on(o[j], 2.), on(r[j], 2.)]), quads(|i, j| [on(r[j], 0.), on(o[j], 0.), on(o[i], 0.), on(r[i], 0.)]), walls()].concat()
    }
    fn holed() -> Flat {
        // Under its short edges the wall is cut so close to the top that no change can be seen there.
        let cut = |i: usize| if i < 2 { 1.9999 } else { 1. };
        let r = rim();
        let wall = |from: &dyn Fn(usize) -> f64, to: &dyn Fn(usize) -> f64| quads(|i, j| [on(r[j], from(i)), on(r[i], from(i)), on(r[i], to(i)), on(r[j], to(i))]);
        soup_of([base(), wall(&|_| 0., &cut), wall(&cut, &|_| 2.)].concat())
    }
    fn lid(l: &[Q], z: f64) -> Vec<P> {
        (2..l.len()).flat_map(|i| [l[0], l[i - 1], l[i]].map(|q| on(q, z))).collect()
    }
    fn lids(l: Vec<Q>) -> Vec<P> {
        let back: Vec<Q> = l.iter().rev().copied().collect();
        [lid(&l, 2.), lid(&back, 0.)].concat()
    }
    /// The changed edges round the top of the hole that are drawn.
    fn shown(plain: Flat) -> usize {
        let d = run(&plain, &holed());
        let on_rim = |e: &[f32]| e[2] == 2. && e[0].hypot(e[1]) < 3.1;
        d.b.edges.chunks_exact(6).zip(&d.b.edge_val).filter(|(e, v)| **v as f64 > d.noise_floor() && on_rim(&e[..3]) && on_rim(&e[3..])).count()
    }

    #[test]
    fn is_there_when_the_triangles_of_the_plain_face_already_met_along_it() {
        assert_eq!(shown(soup_of([base(), lids(rim())].concat())), rim().len());
    }
    #[test]
    fn has_no_gaps_where_its_edges_are_very_short() {
        assert_eq!(shown(soup_of([walls(), lids(outer())].concat())), rim().len());
    }
}

/// A plate with a round hole, meshed with other triangles, and in the second pair with a wider hole as well.
fn exported(n: usize, r: f64) -> Flat {
    plate(60., 40., 5., &[hole(-12., 8., n), hole(14., r, n)], 1)
}

#[test]
fn shows_nothing_where_only_the_triangles_changed() {
    let d = compare(&exported(64, 6.), &exported(75, 6.), Some(1e-4), true);
    assert_eq!(d.shown, Shown { added: 0, removed: 0, moved: 0, same: 1. });
    assert!(d.noise > 0.);
    assert!(places(&d).is_empty());
}
#[test]
fn still_shows_a_hole_that_grew_by_a_little() {
    let d = compare(&exported(64, 6.), &exported(75, 6.1), Some(1e-4), true);
    let r = places(&d);
    assert_eq!(r.len(), 1);
    close(r[0].center[0], 14., 0.5);
    close(r[0].max_dev, 0.1, 0.05);
    assert!(d.shown.same > 0.9);
}
#[test]
fn keeps_every_difference_when_asked_to() {
    assert!(compare(&exported(64, 6.), &exported(75, 6.), Some(1e-4), false).max_dev > 0.001);
}

// ---- Odd meshes ----

#[test]
fn a_collapsed_triangle_does_not_open_a_closed_model() {
    let mut b = cube().loose();
    let more: Vec<f32> = [&b.pos[..6], &b.pos[..3]].concat();
    b.pos.extend(more);
    b.index = iota(39);
    let t = topo(&b);
    let s = stats(&t);
    assert!(s.watertight && s.open_edges == 0);
    assert_eq!(feature_edges(&t).len() / 6, 12);
}
#[test]
fn draws_the_edge_where_a_fin_leaves_a_flat_sheet() {
    let f = soup_of([[0., 0., 0.], [0., 0., 1.], [1., 0., 0.], [0., 0., 1.], [0., 0., 0.], [-1., 0., 0.], [0., 0., 0.], [0., 0., 1.], [0., 1., 0.]]);
    assert!(feature_edges(&topo(&f)).chunks_exact(6).any(|e| [0, 1, 3, 4].iter().all(|&k| e[k] == 0.)));
}
#[test]
fn knows_the_inside_next_to_a_face_without_area() {
    let (o, a, b, c, d) = ([0., 0., 0.], [10., 0., 0.], [5., 0., 0.], [0., 10., 0.], [0., -10., 0.]);
    let t = topo(&soup_of([o, a, b, o, b, c, b, a, c, a, o, d]));
    let mut p = Probe::new(&t, Arc::new(Tree::new(&t)));
    for x in 2..9 {
        close(p.at([x as f64, 0., -1.], f64::INFINITY).d, -1., 1e-6);
    }
}

/// The side wall of a tapered tube, one quad per segment, with room to break it in different ways.
mod outline_of_imperfect_meshes {
    use super::*;

    const N: usize = 100;
    fn at(i: usize, z: f64) -> P {
        on(i, z, 20. + z / 4.)
    }
    fn on(i: usize, z: f64, r: f64) -> P {
        let a = (i % N) as f64 / N as f64 * TAU;
        [r * a.cos(), r * a.sin(), z]
    }
    fn wall(quad: impl Fn(usize, [P; 4]) -> Vec<P>) -> Flat {
        soup_of((0..N).flat_map(|i| quad(i, [at(i, 0.), at(i + 1, 0.), at(i + 1, 10.), at(i, 10.)])))
    }
    /// Lines running up the wall, and those of the two rims, which are real borders.
    fn lines(f: &Flat) -> (usize, usize) {
        let e = feature_edges(&topo(f));
        let up = e.chunks_exact(6).filter(|e| (e[2] - e[5]).abs() > 1e-3).count();
        (up, e.len() / 6 - up)
    }

    #[test]
    fn leaves_a_clean_wall_alone() {
        assert_eq!(lines(&wall(|_, [a, b, c, d]| vec![a, b, c, a, c, d])), (0, 200));
    }
    #[test]
    fn ignores_slivers_left_by_a_boolean_cut() {
        // A needle along each seam, tilted out of the surface by about its own width.
        let f = wall(|i, [a, b, c, d]| {
            let mut n = on(i, 0., 20.0004);
            n[0] += 0.0003 * (i as f64).sin();
            n[1] -= 0.0003 * (i as f64).cos();
            vec![n, b, c, n, c, d, a, n, d]
        });
        assert_eq!(lines(&f).0, 0);
    }
    #[test]
    fn ignores_seams_that_differ_in_the_last_digits() {
        let f = wall(|i, [a, b, c, d]| [a, b, c, a, c, d].map(|p| scale(p, if i % 2 == 1 { 1.00001 } else { 1. })).to_vec());
        assert_eq!(lines(&f).0, 0);
    }
    #[test]
    fn ignores_seams_split_at_different_heights_on_each_side() {
        let f = wall(|i, [a, b, c, d]| {
            let m = mix(b, c, 0.4);
            if i % 2 == 1 { vec![a, b, c, a, c, d] } else { vec![a, b, m, a, m, c, a, c, d] }
        });
        assert_eq!(lines(&f).0, 0);
    }
    #[test]
    fn ignores_flipped_and_doubled_faces() {
        assert_eq!(lines(&wall(|i, [a, b, c, d]| if i % 2 == 1 { vec![a, b, c, a, c, d] } else { vec![b, a, c, c, a, d] })).0, 0);
        assert_eq!(lines(&wall(|_, [a, b, c, d]| vec![a, b, c, a, c, d, a, b, c, a, c, d])).0, 0);
    }
    #[test]
    fn keeps_real_openings_and_creases() {
        assert_eq!(lines(&wall(|i, [a, b, c, d]| if i == 7 { vec![] } else { vec![a, b, c, a, c, d] })), (2, 198));
        // A box whose faces are cut apart by a hair still shows its twelve edges.
        let mut b = cube().loose();
        for (i, p) in b.pos.chunks_exact_mut(18).enumerate() {
            p.iter_mut().for_each(|x| *x *= 1. + i as f32 * 1e-6);
        }
        let e = feature_edges(&topo(&b));
        let seen: std::collections::HashSet<[i32; 3]> = e.chunks_exact(6).map(|e| [0, 1, 2].map(|k| ((e[k] + e[k + 3]) * 50.).round() as i32)).collect();
        assert_eq!(seen.len(), 12);
    }
}

// ---- Parsers ----

const FACET: &str = "facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n";

#[test]
fn reads_text_stl_whatever_its_name_case_or_byte_order_mark() {
    for s in [format!("solid vertex_block\n{FACET}"), format!("solid x\n{FACET}").to_uppercase(), format!("\u{feff}solid x\n{FACET}")] {
        assert_eq!(stl(s.as_bytes()).unwrap().pos, [0., 0., 0., 1., 0., 0., 0., 1., 0.]);
    }
    let odd = format!("solid x\n{}", FACET.replace("1 0 0", "-nan(ind) 7 8"));
    assert_eq!(stl(odd.as_bytes()).unwrap().pos[3..], [0., 7., 8., 0., 1., 0.]);
    let small = format!("solid x\n{}", FACET.replace("0 1 0", "0 -1.5e-1 0"));
    close(stl(small.as_bytes()).unwrap().pos[7] as f64, -0.15, 1e-7);
}
#[test]
fn reads_binary_stl_even_when_it_begins_with_solid_or_its_count_was_left_at_0() {
    let mut b = vec![0u8; 134];
    assert_eq!(stl(&b).unwrap().pos.len(), 9);
    b[..12].copy_from_slice(b"solid binary");
    b[80] = 1;
    b[96..100].copy_from_slice(&5f32.to_le_bytes());
    assert_eq!(stl(&b).unwrap().pos[0], 5.);
}
#[test]
fn reads_obj_quads_negative_indices_materials_and_exponents() {
    let r = obj(b"# x\nmtllib a b.mtl\nv 0 0 0\nv 1e0 0 0\nv 1.0 1.50 0\nv 0 1 -2.5E-1\nvt 0 1\nusemtl red\nf 1/1 2/1 3/1 4/1\nusemtl blue\nf -4 -3 -2\n").unwrap();
    assert_eq!(r.mtllib.as_deref(), Some("a b.mtl"));
    assert_eq!(r.flat.index.len(), 9);
    assert_eq!(r.groups, [ObjGroup { material: "red".into(), start: 0, count: 6 }, ObjGroup { material: "blue".into(), start: 6, count: 3 }]);
    assert_eq!(r.flat.pos[15..18], [0., 1., -0.25]);
}
#[test]
fn fills_polygons_with_inward_corners() {
    let p = ["1 2 0", "0 2 0", "0 0 0", "2 0 0", "2 1 0", "1 1 0"];
    let as_obj = p.iter().map(|v| format!("v {v}\n")).collect::<String>() + "f 1 2 3 4 5 6\n";
    let as_off = format!("OFF\n6 1 0\n{}\n6 0 1 2 3 4 5\n", p.join("\n"));
    for f in [obj(as_obj.as_bytes()).unwrap().flat, off(as_off.as_bytes()).unwrap()] {
        let t = topo(&f);
        close(stats(&t).area, 3., 1e-6);
        assert!((0..t.n_t).all(|f| t.normal(f)[2] == 1.));
    }
}
#[test]
fn refuses_files_with_missing_vertices() {
    assert!(off(b"OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 9\n").is_err());
    assert!(obj(b"v 0 0 0\nv 1 0 0\nf 1 2 3\n").is_err());
}
