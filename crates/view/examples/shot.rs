//! Draws models into a file, to look at what the graphics card makes: `shot out.png model [old model] [name=value ...]`.
//! The names are those of the settings in `Look`, and size, az, el, zoom, frames, clear and small.

use facet_engine::diff::{BUDGET, compare};
use facet_engine::load::Files;
use facet_engine::model::Model;
use facet_view::gpu::{Kit, Shot, Stage, read_pixels};
use facet_view::painter::{self, Changed, Painter};
use facet_view::{Look, Shape, Viewer};
use rune::render::Gpu;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    rune::gpu::register_wgsl_compiler();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sets, files): (Vec<_>, Vec<_>) = args.iter().partition(|a| a.contains('='));
    let sets: Vec<(&str, &str)> = sets.iter().filter_map(|a| a.split_once('=')).collect();
    let get = |name: &str| sets.iter().find(|s| s.0 == name).map(|s| s.1);
    let number = |name: &str, or: f64| get(name).and_then(|x| x.parse().ok()).unwrap_or(or);
    let read = |path: &str| {
        let bytes = std::fs::read(path).expect("the file can be read");
        Arc::new(Model::read(path, &bytes, &Files::new(&|_| None, false), None).unwrap_or_else(|e| panic!("{path}: {e}")))
    };
    let gpu = Gpu::try_with_features(Gpu::instance(), None, Default::default()).expect("there is a graphics card");
    let (device, queue) = (&gpu.device, &gpu.queue);

    let mut look = serde_json::to_value(Look::default()).expect("settings are plain");
    let mut l = Look::default();
    for &(k, x) in &sets {
        match k {
            "mode" => l.mode = serde_json::from_str(&format!("\"{x}\"")).expect("a mode"),
            "section" => l.section = serde_json::from_str(&format!("\"{x}\"")).expect("an axis"),
            "at" => l.section_at = x.parse().expect("a number"),
            "wire" => l.wire = true,
            "bounds" => l.bounds = true,
            "blend" => l.blend = x.parse().expect("a number"),
            "fade" => l.fade = x.parse().expect("a number"),
            "warp" => l.exaggerate = x.parse().expect("a number"),
            _ if look.get(k).is_some() => look[k] = serde_json::from_str(x).unwrap_or_else(|_| x.into()),
            _ => {}
        }
    }
    let l = Look {
        mode: l.mode,
        section: l.section,
        section_at: l.section_at,
        wire: l.wire,
        bounds: l.bounds,
        blend: l.blend,
        fade: l.fade,
        exaggerate: l.exaggerate,
        ..serde_json::from_value(look).expect("the settings are right")
    };

    let now = read(files[1]);
    let old = files.get(2).map(|f| read(f));
    let d = old.as_ref().map(|old| Arc::new(compare(old, &now, false, BUDGET)));
    let tol = d.as_ref().map_or(0., |d| number("tol", d.noise_floor()));
    let start = Instant::now();
    let kit = Arc::new(Kit::new(device, queue, facet_view::gpu::most_samples(Some(&gpu.adapter), l.msaa), None));
    println!("pipelines: {:?}", start.elapsed());

    let (w, h, pixels) = if get("small").is_some() {
        let mut p = Painter::new(device, kit);
        let regions = d.as_ref().map(|d| facet_engine::diff::regions(d, tol)).unwrap_or_default();
        let change = old.zip(d).map(|(old, diff)| Changed { old, diff, place: regions.first(), tol });
        (painter::WIDTH, painter::HEIGHT, p.paint(device, queue, &now, change, l.smooth))
    } else {
        let (w, h) = get("size").and_then(|s| s.split_once('x')).map_or((1200, 800), |(w, h)| (w.parse().expect("a width"), h.parse().expect("a height")));
        let scale = number("dpr", 1.);
        let mut v = Viewer::default();
        v.camera.size = [w as f64 / scale, h as f64 / scale];
        let range = d.as_ref().map_or(1., |d| d.max_dev.max(tol * 2.));
        v.set_look(Look { tol, range, ..l });
        v.set_model(Some(Shape::Model(now)), false);
        v.set_diff(old.zip(d));
        v.frame(true);
        let home = v.camera.pose;
        v.frame_from(number("az", home.az), number("el", home.el), true);
        v.camera.pose.dist /= number("zoom", 1.);
        let mut stage = Stage::new(device, kit);
        let shot = Shot { clear: get("clear").is_some(), ..Shot::new(w, h, scale as f32) };
        let start = Instant::now();
        let t = stage.save(device, queue, &v, &shot, number("frames", 8.) as u32).expect("a picture");
        let pixels = read_pixels(device, queue, &t);
        println!("pictures: {:?}", start.elapsed());
        (w, h, pixels)
    };
    image::save_buffer(files[0], &pixels.expect("the picture can be read"), w, h, image::ColorType::Rgba8).expect("the file can be written");
}
