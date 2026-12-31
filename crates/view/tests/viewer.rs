//! What the view shows, and from where.

use facet_engine::load::Files;
use facet_engine::mesh::soup;
use facet_engine::model::Model;
use facet_engine::shapes::ball;
use facet_view::camera::{Camera, HOME_AZ};
use facet_view::{Entry, Look, Shape, Viewer};
use std::sync::Arc;

/// A ball as a file would hold it.
fn model(radius: f64) -> Shape {
    let points = soup(&ball(radius, 24, 12));
    let mut file = vec![0; 80];
    file.extend((points.len() as u32 / 9).to_le_bytes());
    for t in points.chunks_exact(9) {
        file.extend([0; 12]);
        file.extend(t.iter().flat_map(|x| x.to_le_bytes()));
        file.extend([0; 2]);
    }
    Shape::Model(Arc::new(Model::read("ball.stl", &file, &Files::new(&|_| None, false), None).unwrap()))
}

#[test]
fn the_camera_stays_when_another_model_takes_the_place_of_the_first() {
    let mut v = Viewer::default();
    // Nothing was there to look at, so the first one is shown whole.
    v.set_model(Some(model(10.)), Entry::Switched);
    let first = v.camera.pose;
    let usual = |v: &Viewer| (v.camera.pose.az - HOME_AZ).abs() < 1e-9;
    assert!(usual(&v));
    (v.camera.pose.az, v.camera.pose.dist, v.camera.pose.target) = (2., first.dist * 0.4, [3., 1., 0.]);
    let mine = v.camera.pose;
    v.set_model(Some(model(25.)), Entry::Switched);
    assert_eq!(v.camera.pose, mine);
    v.set_model(Some(model(25.)), Entry::Fresh);
    assert!(usual(&v) && v.camera.pose.dist > first.dist);
}

#[test]
fn a_small_model_far_from_where_the_camera_looks_is_not_behind_an_orthographic_eye() {
    let mut c = Camera::default();
    (c.ortho, c.radius, c.home) = (true, 1., [0., 90., 0.]);
    (c.pose.el, c.pose.dist) = (1.5, 40.);
    assert!(c.lens(1.).project(c.home).is_some());
}

#[test]
fn outlines_are_off_also_for_someone_whose_settings_were_saved_when_they_were_on() {
    let saved: Look = serde_json::from_str(r#"{"edges": true, "grid": false}"#).unwrap();
    assert!(!saved.edges && !saved.grid);
    let chosen = Look { edges: true, ..Look::default() };
    assert_eq!(serde_json::from_str::<Look>(&serde_json::to_string(&chosen).unwrap()).unwrap(), chosen);
}
