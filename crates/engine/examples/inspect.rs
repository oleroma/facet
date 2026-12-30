//! Prints what the engine reads from model files.

use facet_engine::load::Files;
use facet_engine::model::Model;
use std::{fs, path::Path, time::Instant};

fn main() {
    for path in std::env::args().skip(1) {
        let path = Path::new(&path);
        let beside = |rel: &str| fs::read(path.parent()?.join(rel)).ok();
        let start = Instant::now();
        let Ok(data) = fs::read(path) else { continue };
        let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        match Model::read(&name, &data, &Files::new(&beside, false), None) {
            Ok(m) => {
                let s = &m.stats;
                println!(
                    "{name}: {} triangles, size {:.4?}, min {:.4?}, area {:.5e}, volume {:.5e}, {} ms",
                    s.triangles,
                    s.size,
                    s.min,
                    s.area,
                    s.volume,
                    start.elapsed().as_millis()
                );
                m.materials.iter().for_each(|m| println!("    {}", m.replace('\t', " | ")));
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
}
