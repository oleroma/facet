//! Collada files.

use super::xml::*;
use super::*;
use crate::polygon::triangles;
use crate::scene::Material;
use crate::vec::*;
use roxmltree::Node;

const DEEPEST: usize = 64;

struct Source {
    data: Vec<f64>,
    stride: usize,
}

impl Source {
    fn row(&self, i: usize) -> &[f64] {
        self.data.get(i * self.stride..(i + 1) * self.stride).unwrap_or(&[])
    }
}

/// A mesh by symbol, because each use of it binds its own materials.
struct Shape {
    pieces: Vec<(String, Piece)>,
    /// For each vertex of each piece, the point it comes from.
    points: Vec<Vec<usize>>,
}

struct Reader<'a, 'i, 'f> {
    ids: HashMap<&'a str, Vec<Node<'a, 'i>>>,
    files: &'f Files<'f>,
    out: Build,
    /// The turn and scale of the whole file.
    base: M4,
    plain: usize,
    materials: HashMap<&'a str, usize>,
    shapes: HashMap<&'a str, Shape>,
}

pub fn read(b: &[u8], files: &Files) -> Res<Build> {
    let text = text_of(b);
    let doc = document(&text)?;
    let top = doc.root_element();
    if top.tag_name().name() != "COLLADA" {
        return Err("This Collada file could not be read".into());
    }
    let asset = child(top, "asset");
    let unit = asset.and_then(|a| child(a, "unit")).and_then(|u| number(u, "meter")).unwrap_or(1.);
    let up = match asset.and_then(|a| child(a, "up_axis")).map(|u| text_trim(u)) {
        Some("Z_UP") => axis_angle([1., 0., 0.], -std::f64::consts::FRAC_PI_2),
        Some("X_UP") => axis_angle([0., 0., 1.], std::f64::consts::FRAC_PI_2),
        _ => IDENTITY,
    };
    let mut ids: HashMap<&str, Vec<Node>> = HashMap::new();
    for n in doc.descendants() {
        if let Some(id) = attr(n, "id") {
            ids.entry(id).or_default().push(n);
        }
    }
    let mut out = Build::default();
    let plain = out.material(Material::default());
    let m = mul(&up, &scaling([unit; 3]));
    let mut r = Reader { ids, files, out, base: m, plain, materials: HashMap::new(), shapes: HashMap::new() };
    let scene = find(top, "instance_visual_scene").and_then(|s| r.target(s, "url", &["visual_scene"])).or_else(|| find(top, "visual_scene"));
    match scene {
        Some(s) => children(s, "node").for_each(|n| r.node(n, &m, 0)),
        // Without a scene, everything there is.
        None => doc.descendants().filter(|n| n.tag_name().name() == "geometry").for_each(|g| r.geometry(g, None, &m, &HashMap::new())),
    }
    Ok(r.out)
}

fn text_trim<'a>(n: Node<'a, '_>) -> &'a str {
    text(n).trim()
}

fn own_matrix(n: Node) -> M4 {
    n.children().fold(IDENTITY, |m, c| {
        let v: Vec<f64> = numbers(text(c));
        let step = match (c.tag_name().name(), &v[..]) {
            ("matrix", v) => rows(v),
            ("translate", v) => translation(v3(v)),
            ("scale", v) => scaling(v3(v)),
            ("rotate", [x, y, z, a]) => axis_angle([*x, *y, *z], a.to_radians()),
            _ => return m,
        };
        mul(&m, &step)
    })
}
/// A matrix written row by row.
fn rows(v: &[f64]) -> M4 {
    if v.len() < 16 { IDENTITY } else { std::array::from_fn(|i| v[i % 4 * 4 + i / 4]) }
}

impl<'a, 'i: 'a> Reader<'a, 'i, '_> {
    /// What an attribute refers to. Some files use a name for things of several kinds.
    fn target(&self, n: Node<'a, 'i>, by: &str, kinds: &[&str]) -> Option<Node<'a, 'i>> {
        self.named(attr(n, by)?, kinds)
    }
    fn named(&self, id: &str, kinds: &[&str]) -> Option<Node<'a, 'i>> {
        self.ids.get(id.trim_start_matches('#'))?.iter().find(|n| kinds.contains(&n.tag_name().name())).copied()
    }

    fn node(&mut self, n: Node<'a, 'i>, above: &M4, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let m = mul(above, &own_matrix(n));
        for c in n.children() {
            match c.tag_name().name() {
                "node" => self.node(c, &m, depth + 1),
                "instance_node" => {
                    if let Some(t) = self.target(c, "url", &["node"]) {
                        self.node(t, &m, depth + 1);
                    }
                }
                "instance_geometry" => {
                    let bound = self.bindings(c);
                    if let Some(g) = self.target(c, "url", &["geometry"]) {
                        self.geometry(g, None, &m, &bound);
                    }
                }
                "instance_controller" => {
                    let bound = self.bindings(c);
                    let Some(skin) = self.target(c, "url", &["controller"]).and_then(|t| child(t, "skin").or(child(t, "morph"))) else { continue };
                    // A morph stands on its base shape, and a skin may stand on a morph.
                    let base = self.target(skin, "source", &["geometry", "controller"]).map(|s| child(s, "morph").and_then(|m| self.target(m, "source", &["geometry"])).unwrap_or(s));
                    let Some(g) = base else { continue };
                    if skin.tag_name().name() == "skin" {
                        let skeletons: Vec<Node> = children(c, "skeleton").filter_map(|s| self.named(text_trim(s), &["node"])).collect();
                        let bones = self.bones(skin, &skeletons);
                        self.geometry(g, bones.as_ref(), &m, &bound);
                    } else {
                        self.geometry(g, None, &m, &bound);
                    }
                }
                _ => {}
            }
        }
    }

    /// Materials by the symbol that a mesh knows them by.
    fn bindings(&mut self, n: Node<'a, 'i>) -> HashMap<&'a str, usize> {
        let uses: Vec<_> = n
            .descendants()
            .filter(|b| b.tag_name().name() == "instance_material")
            .filter_map(|b| Some((attr(b, "symbol")?, self.target(b, "target", &["material"])?)))
            .collect();
        uses.into_iter().map(|(symbol, m)| (symbol, self.material(m))).collect()
    }

    fn material(&mut self, n: Node<'a, 'i>) -> usize {
        let id = attr(n, "id").unwrap_or("");
        if let Some(&m) = self.materials.get(id) {
            return m;
        }
        let name = attr(n, "name").unwrap_or(id);
        let effect = child(n, "instance_effect").and_then(|e| self.target(e, "url", &["effect"]));
        let m = effect.map_or_else(|| Material::named(name), |e| Material { name: name.into(), ..self.effect(e) });
        let m = self.out.material(m);
        self.materials.insert(id, m);
        m
    }

    fn effect(&self, e: Node<'a, 'i>) -> Material {
        let Some(t) = ["phong", "blinn", "lambert", "constant"].iter().find_map(|k| find(e, k)) else { return Material::default() };
        let color = |k: &str| {
            let v: Vec<f32> = numbers(text(child(child(t, k)?, "color")?));
            (v.len() >= 3).then(|| { let [r, g, b, _] = from_srgb([v[0], v[1], v[2]]); [r, g, b, v.get(3).copied().unwrap_or(1.)] })
        };
        let float = |k: &str| text_trim(child(child(t, k)?, "float")?).parse::<f32>().ok();
        let map = |k: &str| {
            let sid = attr(child(child(t, k)?, "texture")?, "texture")?;
            let param = |s: &str| e.descendants().find(|n| attr(*n, "sid") == Some(s));
            // From the sampler to its surface to the image; some files name the image at once.
            let surface = param(sid).and_then(|p| find(p, "source")).and_then(|s| param(text_trim(s))).and_then(|p| find(p, "init_from")).map(text_trim);
            let image = self.named(surface.unwrap_or(sid), &["image"])?;
            Some(Map::new(self.files.image(text_trim(find(image, "init_from")?))?))
        };
        let mut m = Material { color: color("diffuse").map_or(PLAIN, |[r, g, b, _]| [r, g, b, 1.]), ..Material::default() };
        if let Some([r, g, b, _]) = color("emission") {
            m.emissive = [r, g, b];
        }
        m.roughness = float("shininess").map_or(m.roughness, |s| (2. / (s.max(0.) + 2.)).sqrt());
        let zero = child(t, "transparent").and_then(|n| attr(n, "opaque")) == Some("RGB_ZERO");
        let opacity = float("transparency").unwrap_or(1.) * color("transparent").map_or(1., |c| if zero { c[0] } else { c[3] });
        let opacity = if zero { 1. - opacity } else { opacity };
        // Many exporters mix up the two meanings; nothing is invisible on purpose.
        m.textured(map("diffuse")).faded(if child(t, "transparent").is_none() || opacity <= 0. { 1. } else { opacity })
    }

    fn source(&self, n: Node<'a, 'i>) -> Option<Source> {
        let array = child(n, "float_array")?;
        let stride = find(n, "accessor").and_then(|a| number(a, "stride")).unwrap_or(1usize).max(1);
        Some(Source { data: numbers(text(array)), stride })
    }

    /// Where the bones take each point of a skinned mesh.
    fn bones(&self, skin: Node<'a, 'i>, skeletons: &[Node<'a, 'i>]) -> Option<Vec<M4>> {
        let shape = child(skin, "bind_shape_matrix").map_or(IDENTITY, |m| rows(&numbers(text(m))));
        let weights = child(skin, "vertex_weights")?;
        let input = |n: Node<'a, 'i>, k: &str| children(n, "input").find(|i| attr(*i, "semantic") == Some(k));
        let names = self.target(input(weights, "JOINT")?, "source", &["source"])?;
        let names: Vec<&str> = text(find(names, "Name_array").or(find(names, "IDREF_array"))?).split_ascii_whitespace().collect();
        let inverse = self.source(self.target(input(child(skin, "joints")?, "INV_BIND_MATRIX")?, "source", &["source"])?)?;
        let weight = self.source(self.target(input(weights, "WEIGHT")?, "source", &["source"])?)?;
        let moves: Vec<M4> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let bone = skeletons
                    .iter()
                    .flat_map(|s| s.descendants())
                    .find(|n| attr(*n, "sid") == Some(name) || attr(*n, "id") == Some(name))
                    .or_else(|| self.named(name, &["node"]));
                let world = bone.map_or(IDENTITY, |b| b.ancestors().filter(|n| n.tag_name().name() == "node").fold(IDENTITY, |m, n| mul(&own_matrix(n), &m)));
                mul(&mul(&world, &rows(inverse.row(i))), &shape)
            })
            .collect();
        let offset = |k: &str| input(weights, k).and_then(|i| number(i, "offset")).unwrap_or(0usize);
        let (joint_at, weight_at) = (offset("JOINT"), offset("WEIGHT"));
        let step = children(weights, "input").filter_map(|i| number::<usize>(i, "offset")).max()? + 1;
        let counts: Vec<usize> = numbers(text(child(weights, "vcount")?));
        let v: Vec<i64> = numbers(text(child(weights, "v")?));
        let mut rows = v.chunks_exact(step);
        Some(
            counts
                .iter()
                .map(|&n| {
                    let (mut sum, mut total) = ([0.; 16], 0.);
                    for r in rows.by_ref().take(n) {
                        let w = weight.row(r[weight_at] as usize).first().copied().unwrap_or(0.);
                        let m = moves.get(r[joint_at] as usize).unwrap_or(&shape);
                        (0..16).for_each(|k| sum[k] += m[k] * w);
                        total += w;
                    }
                    if total == 0. { shape } else { sum.map(|x| x / total) }
                })
                .collect(),
        )
    }

    fn geometry(&mut self, g: Node<'a, 'i>, bones: Option<&Vec<M4>>, m: &M4, bound: &HashMap<&str, usize>) {
        let id = attr(g, "id").unwrap_or("");
        if !self.shapes.contains_key(id) {
            let shape = child(g, "mesh").map_or(Shape { pieces: vec![], points: vec![] }, |mesh| self.mesh(mesh));
            self.shapes.insert(id, shape);
        }
        let shape = &self.shapes[id];
        // Bones say where in the scene a point is, whatever node the mesh hangs on.
        let m = if bones.is_some() { &self.base } else { m };
        for ((symbol, piece), points) in shape.pieces.iter().zip(&shape.points) {
            let mut p = Piece { material: bound.get(symbol.as_str()).copied().unwrap_or(self.plain), ..piece.clone() };
            if let Some(b) = bones {
                for (i, &from) in points.iter().enumerate() {
                    let Some(m) = b.get(from) else { continue };
                    p.pos[i * 3..i * 3 + 3].copy_from_slice(&f32s(apply(m, at(&piece.pos, i))));
                    if !p.nrm.is_empty() {
                        p.nrm[i * 3..i * 3 + 3].copy_from_slice(&f32s(turn(m, at(&piece.nrm, i))));
                    }
                }
            }
            self.out.add(&p, m);
        }
    }

    fn mesh(&self, mesh: Node<'a, 'i>) -> Shape {
        let mut out = Shape { pieces: vec![], points: vec![] };
        for part in mesh.children().filter(|c| matches!(c.tag_name().name(), "triangles" | "polylist" | "polygons" | "tristrips" | "trifans")) {
            self.part(part, &mut out);
        }
        out
    }

    fn part(&self, part: Node<'a, 'i>, out: &mut Shape) {
        let inputs: Vec<Node> = children(part, "input").collect();
        let step = inputs.iter().filter_map(|i| number::<usize>(*i, "offset")).max().unwrap_or(0) + 1;
        let input = |k: &str| {
            let i = inputs.iter().find(|i| attr(**i, "semantic") == Some(k))?;
            Some((number(*i, "offset").unwrap_or(0usize), self.target(*i, "source", &["source"])?))
        };
        // A mesh has one list of points, however its parts call it.
        let Some(vertices) = part.parent().and_then(|m| child(m, "vertices")) else { return };
        let point_at = inputs.iter().find(|i| attr(**i, "semantic") == Some("VERTEX")).and_then(|i| number(*i, "offset")).unwrap_or(0usize);
        // Some files hang normals and the rest on the points themselves.
        let own = |k: &str| children(vertices, "input").find(|i| attr(*i, "semantic") == Some(k)).and_then(|i| self.source(self.target(i, "source", &["source"])?));
        let Some(points) = own("POSITION") else { return };
        let with = |k: &str| input(k).and_then(|(at, s)| Some((at, self.source(s)?))).or_else(|| own(k).map(|s| (point_at, s)));
        let (normals, uvs, colors) = (with("NORMAL"), with("TEXCOORD"), with("COLOR"));
        let lists: Vec<Vec<usize>> = children(part, "p").chain(children(part, "ph").filter_map(|h| child(h, "p"))).map(|p| numbers(text(p))).collect();
        let faces: Vec<Vec<&[usize]>> = match part.tag_name().name() {
            "polylist" => {
                let counts: Vec<usize> = child(part, "vcount").map(|c| numbers(text(c))).unwrap_or_default();
                let mut rows = lists.iter().flat_map(|l| l.chunks_exact(step));
                counts.iter().map(|&n| rows.by_ref().take(n).collect()).collect()
            }
            "polygons" => lists.iter().map(|l| l.chunks_exact(step).collect()).collect(),
            "tristrips" => lists
                .iter()
                .flat_map(|l| {
                    let r: Vec<&[usize]> = l.chunks_exact(step).collect();
                    (2..r.len()).map(move |i| if i % 2 == 0 { vec![r[i - 2], r[i - 1], r[i]] } else { vec![r[i - 1], r[i - 2], r[i]] })
                })
                .collect(),
            "trifans" => lists
                .iter()
                .flat_map(|l| {
                    let r: Vec<&[usize]> = l.chunks_exact(step).collect();
                    (2..r.len()).map(move |i| vec![r[0], r[i - 1], r[i]])
                })
                .collect(),
            _ => lists.iter().flat_map(|l| l.chunks_exact(step * 3)).map(|t| t.chunks_exact(step).collect()).collect(),
        };
        let (mut piece, mut from) = (Piece::default(), Vec::new());
        for f in &faces {
            let around: Vec<f32> = f.iter().flat_map(|r| f32s(v3(points.row(r[point_at])))).collect();
            for k in triangles(&around, &parse::iota(f.len())).into_iter().flatten() {
                let r = f[k];
                from.push(r[point_at]);
                piece.corner(v3(points.row(r[point_at])));
                if let Some((at, s)) = &normals {
                    piece.nrm.extend(f32s(v3(s.row(r[*at]))));
                }
                if let Some((at, s)) = &uvs {
                    let t = v3(s.row(r[*at]));
                    piece.uv.push([t[0] as f32, 1. - t[1] as f32]);
                }
                if let Some((at, s)) = &colors {
                    piece.color.push(from_srgb(f32s(v3(s.row(r[*at])))));
                }
            }
        }
        out.pieces.push((attr(part, "material").unwrap_or("").into(), piece));
        out.points.push(from);
    }
}
