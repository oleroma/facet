//! OBJ files with their material library.

use super::*;
use crate::scene::Material;

pub fn read(b: &[u8], files: &Files) -> Res<Read> {
    let o = parse::obj(b)?;
    let library = match &o.mtllib {
        Some(name) if !files.bare => files.companion(name).map(|b| materials(&String::from_utf8_lossy(&b), files)).unwrap_or_default(),
        _ => Vec::new(),
    };
    if library.is_empty() && o.color.is_none() {
        return Ok(Read { flat: o.flat, scene: None });
    }
    let mut scene = Scene { materials: library, uv: o.uv.unwrap_or_default(), ..Scene::default() };
    scene.uv.iter_mut().for_each(|t| t[1] = 1. - t[1]);
    let plain = if o.color.is_some() { WHITE } else { PLAIN };
    scene.color = o.color.unwrap_or_default().into_iter().map(|[r, g, b]| [r, g, b, 1.]).collect();
    scene.groups = o
        .groups
        .iter()
        .map(|g| {
            let material = scene.materials.iter().position(|m| m.name == g.material).unwrap_or_else(|| {
                scene.materials.push(Material { color: plain, ..Material::named(&g.material) });
                scene.materials.len() - 1
            });
            Group { start: g.start, count: g.count, material }
        })
        .collect();
    Ok(Read { flat: o.flat, scene: Some(scene) })
}

fn materials(text: &str, files: &Files) -> Vec<Material> {
    let mut out: Vec<Material> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(char::is_whitespace) else { continue };
        let value = value.trim();
        if key == "newmtl" {
            out.push(Material { color: WHITE, ..Material::named(value) });
            continue;
        }
        let Some(m) = out.last_mut() else { continue };
        let n: Vec<f32> = value.split_ascii_whitespace().map(|x| x.parse().unwrap_or(0.)).collect();
        let first = n.first().copied().unwrap_or(0.);
        let rgb = || match n[..] {
            [r, g, b, ..] => [r, g, b],
            _ => [first; 3],
        };
        let texture = || files.image(file_name(value)).map(Map::new);
        match key {
            "Kd" => {
                m.color = {
                    let [r, g, b, _] = from_srgb(rgb());
                    [r, g, b, m.color[3]]
                }
            }
            "Ke" => {
                m.emissive = {
                    let [r, g, b, _] = from_srgb(rgb());
                    [r, g, b]
                }
            }
            "Ns" => m.roughness = (2. / (first.max(0.) + 2.)).sqrt(),
            "Pr" => m.roughness = first,
            "Pm" => m.metalness = first,
            "d" => *m = m.clone().faded(first),
            "Tr" => *m = m.clone().faded(1. - first),
            "map_Kd" => *m = m.clone().textured(texture()),
            _ if key.eq_ignore_ascii_case("norm") || key.eq_ignore_ascii_case("map_kn") => m.normal = texture(),
            _ => {}
        }
    }
    // A texture stands instead of the colour, also when the colour comes after it.
    out.into_iter()
        .map(|m| {
            let map = m.map.clone();
            m.textured(map)
        })
        .collect()
}

/// Drops options such as "-bm 1.0" in front of the file name.
fn file_name(value: &str) -> &str {
    let mut v = value;
    while v.starts_with('-') {
        let word_end = |s: &str| s.find(char::is_whitespace).unwrap_or(s.len());
        let option = &v[..word_end(v)];
        v = v[option.len()..].trim_start();
        // -o, -s and -t take up to three numbers, -mm two, the others one word.
        let most = match option {
            "-o" | "-s" | "-t" => 3,
            "-mm" => 2,
            _ => 1,
        };
        for k in 0..most {
            let word = &v[..word_end(v)];
            if word.len() == v.len() || (k > 0 && word.parse::<f32>().is_err()) {
                break;
            }
            v = v[word.len()..].trim_start();
        }
    }
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_file_behind_options() {
        for (v, name) in [("a b.png", "a b.png"), ("-bm 1.0 a.png", "a.png"), ("-s 1 1 1 -o 0 0 my tex.png", "my tex.png"), ("-clamp on 2.png", "2.png")] {
            assert_eq!(super::file_name(v), name);
        }
    }
}
