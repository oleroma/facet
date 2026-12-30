//! AMF files: XML, alone or in a zip.

use super::xml::*;
use super::*;
use crate::scene::Material;
use crate::vec::*;
use roxmltree::Node;

const DEEPEST: usize = 32;

pub fn read(b: &[u8]) -> Res<Build> {
    let data = match b.starts_with(b"PK") {
        true => zip::open(b)?.into_iter().find(|f| f.0.ends_with(".amf")).ok_or("This AMF file holds no model")?.1,
        false => b.to_vec(),
    };
    let xml = text_of(&data);
    let doc = document(&xml)?;
    let top = doc.root_element();
    let unit = match attr(top, "unit") {
        Some("inch") => 25.4,
        Some("feet" | "foot") => 304.8,
        Some("meter") => 1000.,
        Some("micron") => 0.001,
        _ => 1.,
    };
    let mut out = Build::default();
    let plain = out.material(Material::default());
    let materials: HashMap<&str, usize> = children(top, "material")
        .filter_map(|m| {
            let name = children(m, "metadata").find(|d| attr(*d, "type") == Some("name")).map_or("", text);
            let color = child(m, "color").map_or(PLAIN, color);
            Some((attr(m, "id")?, out.material(Material { color, ..Material::named(name) }.faded(color[3]))))
        })
        .collect();
    let shapes: HashMap<&str, Vec<Piece>> = children(top, "object").filter_map(|o| Some((attr(o, "id")?, object(o, &materials, plain, &mut out)))).collect();
    let groups: HashMap<&str, Node> = children(top, "constellation").filter_map(|c| Some((attr(c, "id")?, c))).collect();
    let placed: Vec<&str> = children(top, "constellation").flat_map(|c| children(c, "instance")).filter_map(|i| attr(i, "objectid")).collect();
    // What is part of a group is only shown there.
    let all = children(top, "object").chain(children(top, "constellation")).filter_map(|n| attr(n, "id"));
    for id in all.filter(|id| !placed.contains(id)) {
        place(&mut out, &shapes, &groups, id, &scaling([unit; 3]), 0);
    }
    Ok(out)
}

fn color(n: Node) -> Rgba {
    let part = |k: &str| child(n, k).and_then(|c| text(c).trim().parse::<f32>().ok());
    let [r, g, b] = ["r", "g", "b"].map(|k| part(k).unwrap_or(0.));
    let [r, g, b, _] = from_srgb([r, g, b]);
    [r, g, b, part("a").unwrap_or(1.)]
}

fn object(o: Node, materials: &HashMap<&str, usize>, plain: usize, out: &mut Build) -> Vec<Piece> {
    let own = child(o, "color").map(|c| out.material(Material { color: color(c), ..Material::default() }));
    let mut pieces = Sorted::default();
    for m in children(o, "mesh") {
        let points: Vec<V3> = child(m, "vertices")
            .into_iter()
            .flat_map(|v| children(v, "vertex"))
            .map(|v| child(v, "coordinates").map_or([0.; 3], |c| ["x", "y", "z"].map(|k| child(c, k).and_then(|n| text(n).trim().parse().ok()).unwrap_or(0.))))
            .collect();
        for v in children(m, "volume") {
            let colored = child(v, "color").map(|c| out.material(Material { color: color(c), ..Material::default() }));
            let named = attr(v, "materialid").and_then(|id| materials.get(id)).copied();
            let piece = pieces.of(colored.or(named).or(own).unwrap_or(plain));
            for t in children(v, "triangle") {
                let corners = ["v1", "v2", "v3"].map(|k| child(t, k).and_then(|n| text(n).trim().parse::<usize>().ok()).and_then(|i| points.get(i)).copied());
                if let [Some(a), Some(b), Some(c)] = corners {
                    [a, b, c].into_iter().for_each(|p| piece.corner(p));
                }
            }
        }
    }
    pieces.0
}

fn place(out: &mut Build, shapes: &HashMap<&str, Vec<Piece>>, groups: &HashMap<&str, Node>, id: &str, m: &M4, depth: usize) {
    if depth > DEEPEST {
        return;
    }
    shapes.get(id).into_iter().flatten().for_each(|p| out.add(p, m));
    for i in groups.get(id).into_iter().flat_map(|g| children(*g, "instance")) {
        let n = |k: &str| child(i, k).and_then(|c| text(c).trim().parse::<f64>().ok()).unwrap_or(0.);
        let turned = [("rx", [1., 0., 0.]), ("ry", [0., 1., 0.]), ("rz", [0., 0., 1.])];
        let own = turned.iter().fold(IDENTITY, |m, (k, axis)| mul(&axis_angle(*axis, n(k).to_radians()), &m));
        let own = mul(&translation([n("deltax"), n("deltay"), n("deltaz")]), &own);
        if let Some(of) = attr(i, "objectid") {
            place(out, shapes, groups, of, &mul(m, &own), depth + 1);
        }
    }
}
