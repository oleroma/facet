//! Fingers, mouse and touchpad.

use facet_engine::vec::dist;
use facet_view::camera::{Camera, Grab, Place, TurnKey};
use facet_view::pad::Finger;

const VIEW: Place = Place { x: 0., y: 0., w: 800., h: 800. };

fn camera(change: impl FnOnce(&mut Camera)) -> Camera {
    let mut c = Camera::default();
    change(&mut c);
    c
}
fn screen(w: f64) -> (Camera, Place) {
    (camera(|c| c.size = [w, 800.]), Place { w, ..VIEW })
}

#[test]
fn turns_the_view_with_one_finger_and_moves_and_zooms_it_with_two() {
    let (mut c, v) = screen(400.);
    let start = c.pose;
    c.touch_down(1, 200., 400., 0.);
    c.touch_move(1, 240., 400., v, 0.);
    assert_ne!(c.pose.az, start.az);
    let turned = c.pose.az;
    c.touch_down(2, 340., 400., 0.);
    c.touch_move(1, 190., 400., v, 0.);
    c.touch_move(2, 390., 400., v, 0.);
    assert_eq!(c.pose.az, turned);
    assert!((c.pose.dist - start.dist / 2.).abs() < 1e-9);
    // Both fingers move the same way: the view follows and the zoom stays.
    let was = c.pose.target;
    c.touch_move(1, 190., 500., v, 0.);
    c.touch_move(2, 390., 500., v, 0.);
    assert!((c.pose.dist - start.dist / 2.).abs() < 1e-9);
    assert!(dist(c.pose.target, was) > 0.);
    // The finger that stays goes on turning, without a jump.
    assert!(!c.touch_up(2, 0.));
    assert_eq!(c.pose.az, turned);
    c.touch_move(1, 200., 500., v, 0.);
    assert!((c.pose.az - (turned - 10. * 5.2 / 800.)).abs() < 1e-9);
    assert!(!c.touch_up(1, 0.));
    assert!(!c.dragging());
}

#[test]
fn takes_an_unsteady_press_for_a_tap_and_two_fingers_for_none() {
    let (mut c, v) = screen(400.);
    c.touch_down(1, 200., 400., 0.);
    c.touch_move(1, 206., 403., v, 0.);
    assert!(c.touch_up(1, 0.));
    c.touch_down(1, 200., 400., 0.);
    c.touch_down(2, 300., 400., 0.);
    assert!(!c.touch_up(1, 0.) && !c.touch_up(2, 0.));
}

/// A pad whose reports come 8 ms apart, with the mouse over the middle of the view.
struct Pad {
    c: Camera,
    now: f64,
}

impl Pad {
    fn new() -> Self {
        Pad { c: camera(|c| (c.mouse, c.size) = (Some([400., 400.]), [800., 800.])), now: 1. }
    }
    fn report(&mut self, fingers: &[(u32, f64)], keys: &[TurnKey]) {
        self.now += 0.008;
        let fingers: Vec<Finger> = fingers.iter().map(|&(id, x)| Finger { id, x, y: 30. }).collect();
        self.c.touchpad(&fingers, keys, self.now);
    }
    /// Two fingers around a place, this far apart.
    fn two(&mut self, x: f64, gap: f64, keys: &[TurnKey]) {
        self.report(&[(1, x - gap / 2.), (2, x + gap / 2.)], keys);
    }
    fn settle(&mut self) {
        for _ in 0..200 {
            if !self.c.tick(0.016, VIEW) {
                break;
            }
        }
    }
}

#[test]
fn moves_the_view_with_two_fingers_without_zooming_or_turning_it() {
    let mut p = Pad::new();
    let was = p.c.pose;
    (0..=20).for_each(|i| p.two(50. + i as f64, 20. + i as f64 * 0.1, &[]));
    p.settle();
    assert!(dist(p.c.pose.target, was.target) > 0.1);
    assert_eq!((p.c.pose.dist, p.c.pose.az), (was.dist, was.az));
}

#[test]
fn moves_and_zooms_at_the_same_time() {
    let mut p = Pad::new();
    let was = p.c.pose;
    (0..=20).for_each(|i| p.two(50. + i as f64, 20. + i as f64, &[]));
    p.settle();
    assert!(dist(p.c.pose.target, was.target) > 0.1);
    assert!(p.c.pose.dist < was.dist * 0.5);
}

#[test]
fn turns_the_view_only_while_a_chosen_key_is_held() {
    let mut p = Pad::new();
    let was = p.c.pose;
    p.c.turn_keys = vec![TurnKey::Alt];
    p.two(50., 20., &[TurnKey::Shift]);
    (1..=10).for_each(|i| p.two(50. + i as f64, 20., &[TurnKey::Alt]));
    p.settle();
    assert!(p.c.pose.az < was.az - 0.3);
    assert_eq!(p.c.pose.target, was.target);
    let turned = p.c.pose.az;
    (11..=20).for_each(|i| p.two(50. + i as f64, 20., &[TurnKey::Shift]));
    p.settle();
    assert_eq!(p.c.pose.az, turned);
    assert!(dist(p.c.pose.target, was.target) > 0.1);
}

#[test]
fn turns_the_view_with_one_finger_after_the_other_lifts_and_moves_it_again_when_that_is_back() {
    let mut p = Pad::new();
    let was = p.c.pose;
    (0..=10).for_each(|i| p.two(60. + i as f64, 20., &[]));
    p.settle();
    let moved = p.c.pose;
    assert!(dist(moved.target, was.target) > 0.1 && moved.az == was.az);
    (0..=40).for_each(|i| p.report(&[(1, 50. + i as f64 * 0.5)], &[]));
    p.settle();
    let turned = p.c.pose;
    assert!(turned.az < was.az - 0.3 && turned.target == moved.target);
    (0..=10).for_each(|i| p.two(80. + i as f64, 20., &[]));
    p.settle();
    assert!(p.c.pose.az == turned.az && dist(p.c.pose.target, moved.target) > 0.1);
    // Either finger may be the one that stays.
    (0..=40).for_each(|i| p.report(&[(2, 90. + i as f64 * 0.5)], &[]));
    p.settle();
    assert!(p.c.pose.az < turned.az - 0.3);
}

#[test]
fn does_not_turn_the_view_when_both_fingers_leave_a_moment_apart_or_with_one_finger_from_the_start() {
    let mut p = Pad::new();
    let az = p.c.pose.az;
    (0..=10).for_each(|i| p.two(60. + i as f64, 20., &[]));
    (0..5).for_each(|i| p.report(&[(1, 50. + i as f64 * 2.)], &[]));
    p.report(&[], &[]);
    (0..40).for_each(|i| p.report(&[(1, 50. + i as f64)], &[]));
    p.settle();
    assert_eq!(p.c.pose.az, az);
}

#[test]
fn leaves_the_wheel_events_that_windows_makes_of_the_same_fingers() {
    let mut p = Pad::new();
    (0..=3).for_each(|i| p.two(60. + i as f64, 20., &[]));
    p.report(&[], &[]);
    let dist = p.c.pose.dist;
    p.c.wheel(400., 400., 100., false, VIEW, p.now + 0.1);
    assert_eq!(p.c.pose.dist, dist);
    p.c.wheel(400., 400., 100., false, VIEW, p.now + 1.);
    assert!(p.c.pose.dist > dist);
}

#[test]
fn a_click_is_a_press_that_goes_nowhere_with_the_first_button() {
    let (mut c, v) = screen(800.);
    c.press(Grab::Turn, 100., 100., 0.);
    c.drag(102., 101., v, 0.01);
    assert!(c.release(0.02));
    c.press(Grab::Turn, 100., 100., 1.);
    c.drag(120., 100., v, 1.01);
    assert!(!c.release(1.02));
    c.press(Grab::Pan, 100., 100., 2.);
    assert!(!c.release(2.01));
}

#[test]
fn a_ray_through_a_point_of_the_screen_meets_what_is_drawn_there() {
    for ortho in [false, true] {
        let c = camera(|c| c.ortho = ortho);
        let lens = c.lens(1.5);
        let p = [0.3, -0.2, 0.4];
        let [x, y] = lens.project(p).unwrap();
        let (from, dir) = lens.ray(x, y);
        let t = facet_engine::vec::dot(facet_engine::vec::sub(p, from), dir);
        assert!(dist(facet_engine::vec::add(from, facet_engine::vec::scale(dir, t)), p) < 1e-9);
    }
}

#[test]
fn spreads_a_move_over_frames_and_ends_exactly_where_the_fingers_asked() {
    let mut p = Pad::new();
    let keys = [TurnKey::Shift];
    p.two(50., 20., &keys);
    p.two(51., 20., &keys);
    let az = p.c.pose.az;
    p.two(61., 20., &keys);
    p.c.tick(0.008, VIEW);
    let part = az - p.c.pose.az;
    p.settle();
    let all = az - p.c.pose.az;
    assert!(part > 0. && part < all / 2.);
    assert!((all - 10. * 8. * 5.2 / 800.).abs() < 1e-9);
}

#[test]
fn leaves_three_fingers_resting_fingers_and_fingers_beside_the_view_alone() {
    let mut p = Pad::new();
    let was = p.c.pose;
    (0..10).for_each(|i| p.report(&[(1, 20. + i as f64), (2, 40. + i as f64), (3, 60. + i as f64)], &[]));
    (0..10).for_each(|i| p.two(50. + (i % 2) as f64 * 0.2, 20. + (i % 2) as f64, &[]));
    p.report(&[], &[]);
    p.c.mouse = None;
    p.two(50., 20., &[]);
    p.two(60., 40., &[]);
    p.settle();
    assert_eq!(p.c.pose, was);
}
