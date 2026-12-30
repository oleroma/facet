//! 3MF files: a zip with XML inside.

use super::xml::*;
use super::*;
use crate::scene::Material;
use crate::vec::*;
use roxmltree::Node;

enum Property {
    /// Materials, one for each place.
    Materials(Vec<usize>),
    Colors(Vec<Rgba>),
    /// Places on the picture of a material.
    Texture(usize, Vec<[f32; 2]>),
}

struct Shape {
    pieces: Vec<Piece>,
    parts: Vec<(Key, M4)>,
}

/// An object is known by the file it is in and its number.
type Key = (String, String);

const MODEL_TYPE: &str = "3dmodel.model";
/// Parts in parts, deeper than any real file has them.
const DEEPEST: usize = 32;

pub fn read(b: &[u8], files: &Files) -> Res<Build> {
    let parts = zip::open(b)?;
    let mut out = Build::default();
    let plain = out.material(Material::default());
    let painted = out.material(Material { color: WHITE, ..Material::default() });
    let mut shapes: HashMap<Key, Shape> = HashMap::new();
    let mut items: Vec<(Key, M4)> = Vec::new();
    let root = parts.iter().find(|p| p.0.starts_with("_rels/")).and_then(|p| root_model(&text_of(&p.1)));
    let is_root = |path: &str| root.as_deref().is_some_and(|r| r == path) || (root.is_none() && path.ends_with(MODEL_TYPE));
    for (path, data) in parts.iter().filter(|p| p.0.ends_with(".model")) {
        let text = text_of(data);
        let doc = document(&text)?;
        let top = doc.root_element();
        let mut properties: HashMap<&str, Property> = HashMap::new();
        let mut pictures: HashMap<&str, usize> = HashMap::new();
        for r in child(top, "resources").into_iter().flat_map(|r| r.children()).filter(|n| n.is_element()) {
            let Some(id) = attr(r, "id") else { continue };
            match r.tag_name().name() {
                "basematerials" => {
                    let list = children(r, "base").map(|m| {
                        let c = attr(m, "displaycolor").and_then(from_hex).unwrap_or(PLAIN);
                        out.material(Material { color: c, ..Material::named(attr(m, "name").unwrap_or("")) }.faded(c[3]))
                    });
                    properties.insert(id, Property::Materials(list.collect()));
                }
                "colorgroup" => {
                    let list = children(r, "color").map(|c| attr(c, "color").and_then(from_hex).unwrap_or(WHITE));
                    properties.insert(id, Property::Colors(list.collect()));
                }
                "texture2d" => {
                    let name = attr(r, "path").unwrap_or("").trim_start_matches('/').to_lowercase();
                    let image = files.image_from(&name, || parts.iter().find(|p| p.0 == name).map(|p| p.1.clone()));
                    pictures.insert(id, out.material(Material::default().textured(image.map(Map::new))));
                }
                "texture2dgroup" => {
                    let uv = children(r, "tex2coord").map(|t| [number(t, "u").unwrap_or(0.), 1. - number(t, "v").unwrap_or(0f32)]);
                    let material = attr(r, "texid").and_then(|t| pictures.get(t)).copied().unwrap_or(plain);
                    properties.insert(id, Property::Texture(material, uv.collect()));
                }
                "object" => {
                    let parts = child(r, "components").into_iter().flat_map(|c| children(c, "component")).filter_map(|c| part(c, path)).collect();
                    let pieces = child(r, "mesh").map(|m| mesh(r, m, &properties, plain, painted)).transpose()?.unwrap_or_default();
                    shapes.insert((path.clone(), id.into()), Shape { pieces, parts });
                }
                _ => {}
            }
        }
        if is_root(path) {
            items.extend(child(top, "build").into_iter().flat_map(|b| children(b, "item")).filter_map(|i| part(i, path)));
        }
    }
    for (key, m) in &items {
        place(&mut out, &shapes, key, m, 0);
    }
    Ok(out)
}

fn root_model(rels: &str) -> Option<String> {
    let doc = document(rels).ok()?;
    let start = doc.root_element().children().find(|r| attr(*r, "Type").is_some_and(|t| t.to_lowercase().ends_with("/3dmodel")))?;
    Some(attr(start, "Target")?.trim_start_matches('/').to_lowercase())
}

/// The object that an item or component places, and where.
fn part(n: Node, here: &str) -> Option<(Key, M4)> {
    let file = attr(n, "path").map_or(here.to_string(), |p| p.trim_start_matches('/').to_lowercase());
    let m = match numbers::<f64>(attr(n, "transform").unwrap_or(""))[..] {
        [a, b, c, d, e, f, g, h, i, x, y, z] => [a, b, c, 0., d, e, f, 0., g, h, i, 0., x, y, z, 1.],
        _ => IDENTITY,
    };
    Some(((file, attr(n, "objectid")?.into()), m))
}

fn place(out: &mut Build, shapes: &HashMap<Key, Shape>, key: &Key, m: &M4, depth: usize) {
    let Some(s) = shapes.get(key).filter(|_| depth < DEEPEST) else { return };
    s.pieces.iter().for_each(|p| out.add(p, m));
    s.parts.iter().for_each(|(k, own)| place(out, shapes, k, &mul(m, own), depth + 1));
}

fn mesh(object: Node, m: Node, properties: &HashMap<&str, Property>, plain: usize, painted: usize) -> Res<Vec<Piece>> {
    let points: Vec<V3> = child(m, "vertices")
        .into_iter()
        .flat_map(|v| children(v, "vertex"))
        .map(|v| ["x", "y", "z"].map(|k| number(v, k).unwrap_or(0.)))
        .collect();
    let mut out = Sorted::default();
    for t in child(m, "triangles").into_iter().flat_map(|t| children(t, "triangle")) {
        let corners = ["v1", "v2", "v3"].map(|k| number::<usize>(t, k).and_then(|i| points.get(i)).copied());
        let [Some(a), Some(b), Some(c)] = corners else { return Err("This 3MF file refers to missing vertices".into()) };
        let property = attr(t, "pid").or(attr(object, "pid")).and_then(|id| properties.get(id));
        let first = number(t, "p1").or(number(object, "pindex")).unwrap_or(0usize);
        let of = [first, number(t, "p2").unwrap_or(first), number(t, "p3").unwrap_or(first)];
        let material = match property {
            Some(Property::Materials(l)) => l.get(first).copied().unwrap_or(plain),
            Some(Property::Colors(_)) => painted,
            Some(Property::Texture(m, _)) => *m,
            None => plain,
        };
        let piece = out.of(material);
        [a, b, c].into_iter().for_each(|p| piece.corner(p));
        match property {
            Some(Property::Colors(l)) => piece.color.extend(of.map(|i| l.get(i).copied().unwrap_or(WHITE))),
            Some(Property::Texture(_, l)) => piece.uv.extend(of.map(|i| l.get(i).copied().unwrap_or_default())),
            _ => {}
        }
    }
    Ok(out.0)
}
