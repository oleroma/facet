//! VRML 2 files.

use super::*;
use crate::polygon::triangles;
use crate::scene::Material;
use crate::vec::*;
use std::f64::consts::TAU;
use std::rc::Rc;

/// A field's content: numbers, words, nodes, or a list of those.
#[derive(Clone)]
enum Value {
    Numbers(Vec<f64>),
    Words(Vec<String>),
    Nodes(Vec<Rc<Node>>),
}

struct Node {
    kind: String,
    fields: HashMap<String, Value>,
}

impl Node {
    fn numbers(&self, k: &str) -> &[f64] {
        match self.fields.get(k) {
            Some(Value::Numbers(n)) => n,
            _ => &[],
        }
    }
    fn number(&self, k: &str, otherwise: f64) -> f64 {
        self.numbers(k).first().copied().unwrap_or(otherwise)
    }
    fn v3(&self, k: &str, otherwise: V3) -> V3 {
        match self.numbers(k) {
            [x, y, z, ..] => [*x, *y, *z],
            _ => otherwise,
        }
    }
    fn nodes(&self, k: &str) -> &[Rc<Node>] {
        match self.fields.get(k) {
            Some(Value::Nodes(n)) => n,
            _ => &[],
        }
    }
    fn node(&self, k: &str) -> Option<&Rc<Node>> {
        self.nodes(k).first()
    }
    fn word(&self, k: &str) -> Option<&str> {
        match self.fields.get(k) {
            Some(Value::Words(w)) => w.first().map(String::as_str),
            _ => None,
        }
    }
    fn flag(&self, k: &str, otherwise: bool) -> bool {
        self.word(k).map_or(otherwise, |w| w == "TRUE")
    }
}

const DEEPEST: usize = 200;

struct Parser {
    tokens: Vec<String>,
    i: usize,
    named: HashMap<String, Rc<Node>>,
}

/// Quoted text keeps its first quote, to tell it from other words.
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match c {
            '#' => while it.next_if(|x| x.1 != '\n').is_some() {},
            '"' => {
                let mut t = String::from('"');
                while let Some((_, c)) = it.next() {
                    match c {
                        '\\' => t.extend(it.next().map(|x| x.1)),
                        '"' => break,
                        _ => t.push(c),
                    }
                }
                out.push(t);
            }
            '{' | '}' | '[' | ']' => out.push(c.into()),
            c if c.is_whitespace() || c == ',' => {}
            _ => {
                let mut end = i + c.len_utf8();
                while let Some((k, c)) = it.next_if(|x| !x.1.is_whitespace() && !",{}[]\"#".contains(x.1)) {
                    end = k + c.len_utf8();
                }
                out.push(s[i..end].into());
            }
        }
    }
    out
}

impl Parser {
    fn peek(&self) -> &str {
        self.tokens.get(self.i).map_or("", |s| s)
    }
    fn next(&mut self) -> String {
        self.i += 1;
        self.tokens.get(self.i - 1).cloned().unwrap_or_default()
    }
    /// Skips what is between a pair of brackets.
    fn skip(&mut self) {
        let mut depth = 0;
        while self.i < self.tokens.len() {
            match self.next().as_str() {
                "{" | "[" => depth += 1,
                "}" | "]" => depth -= 1,
                _ => {}
            }
            if depth <= 0 {
                return;
            }
        }
    }
    fn node(&mut self, depth: usize) -> Option<Rc<Node>> {
        match self.next().as_str() {
            "DEF" => {
                let name = self.next();
                let n = self.node(depth)?;
                self.named.insert(name, n.clone());
                Some(n)
            }
            "USE" => {
                let name = self.next();
                self.named.get(&name).cloned()
            }
            "ROUTE" => {
                self.i += 3;
                None
            }
            "PROTO" | "EXTERNPROTO" => {
                self.i += 1;
                self.skip();
                if matches!(self.peek(), "{" | "[") {
                    self.skip();
                }
                None
            }
            kind if self.peek() == "{" => {
                let kind = kind.to_string();
                if depth > DEEPEST || kind == "Script" {
                    self.skip();
                    return None;
                }
                self.i += 1;
                let mut fields = HashMap::new();
                while self.i < self.tokens.len() && self.peek() != "}" {
                    let name = self.next();
                    if name == "ROUTE" {
                        self.i += 3;
                        continue;
                    }
                    let value = self.value(depth);
                    fields.insert(name, value);
                }
                self.i += 1;
                Some(Rc::new(Node { kind, fields }))
            }
            _ => None,
        }
    }
    fn value(&mut self, depth: usize) -> Value {
        let list = self.peek() == "[";
        self.i += list as usize;
        let numeric = |s: &str| s.parse::<f64>().ok().or_else(|| s.strip_prefix("0x").and_then(|h| i64::from_str_radix(h, 16).ok()).map(|x| x as f64));
        let value = if numeric(self.peek()).is_some() {
            let mut n = Vec::new();
            while let Some(x) = numeric(self.peek()) {
                n.push(x);
                self.i += 1;
            }
            Value::Numbers(n)
        } else if self.peek().starts_with('"') || matches!(self.peek(), "TRUE" | "FALSE") {
            let mut w = Vec::new();
            while self.peek().starts_with('"') || matches!(self.peek(), "TRUE" | "FALSE") {
                w.push(self.next().trim_start_matches('"').to_string());
                if !list {
                    break;
                }
            }
            Value::Words(w)
        } else if self.peek() == "NULL" {
            self.i += 1;
            Value::Nodes(vec![])
        } else {
            let mut n = Vec::new();
            while self.i < self.tokens.len() && !matches!(self.peek(), "]" | "}") {
                n.extend(self.node(depth + 1));
                if !list {
                    break;
                }
            }
            Value::Nodes(n)
        };
        if list && self.peek() == "]" {
            self.i += 1;
        }
        value
    }
}

pub fn read(b: &[u8], files: &Files) -> Res<Build> {
    let text = String::from_utf8_lossy(b);
    if text.trim_start_matches('\u{feff}').starts_with("#VRML V1") {
        return Err("This file is in an old version of VRML, which Facet cannot open".into());
    }
    let mut p = Parser { tokens: tokens(&text), i: 0, named: HashMap::new() };
    let mut out = Build::default();
    let mut known = HashMap::new();
    while p.i < p.tokens.len() {
        if let Some(n) = p.node(0) {
            show(&n, &IDENTITY, files, &mut out, &mut known);
        }
    }
    Ok(out)
}

fn show(n: &Rc<Node>, m: &M4, files: &Files, out: &mut Build, known: &mut HashMap<*const Node, usize>) {
    let mut below = |list: &[Rc<Node>], m: &M4| list.iter().for_each(|c| show(c, m, files, out, known));
    match n.kind.as_str() {
        "Transform" => {
            let turn = |k: &str| match n.numbers(k) {
                [x, y, z, a, ..] => axis_angle([*x, *y, *z], *a),
                _ => IDENTITY,
            };
            let back = |k: &str| invert(&turn(k)).unwrap_or(IDENTITY);
            let center = n.v3("center", [0.; 3]);
            let steps = [
                translation(n.v3("translation", [0.; 3])),
                translation(center),
                turn("rotation"),
                turn("scaleOrientation"),
                scaling(n.v3("scale", [1.; 3])),
                back("scaleOrientation"),
                translation(scale(center, -1.)),
            ];
            below(n.nodes("children"), &steps.iter().fold(*m, |m, s| mul(&m, s)));
        }
        "Switch" => {
            let which = n.number("whichChoice", -1.);
            below(n.nodes("choice").get(which as usize..which as usize + 1).filter(|_| which >= 0.).unwrap_or(&[]), m);
        }
        "LOD" => below(n.nodes("level").get(..1).unwrap_or(&[]), m),
        "Shape" => shape(n, m, files, out, known),
        _ => below(n.nodes("children"), m),
    }
}

fn shape(n: &Node, m: &M4, files: &Files, out: &mut Build, known: &mut HashMap<*const Node, usize>) {
    let Some(g) = n.node("geometry") else { return };
    let look = n.node("appearance");
    let key = look.map_or(std::ptr::null(), Rc::as_ptr);
    let material = *known.entry(key).or_insert_with(|| out.material(look.map_or_else(Material::default, |l| material(l, files))));
    let piece = Piece { material, ..Piece::default() };
    let piece = match g.kind.as_str() {
        "IndexedFaceSet" => faces(g, piece),
        "ElevationGrid" => grid(g, piece),
        "Extrusion" => extrusion(g, piece),
        "Box" => solid(piece, crate::shapes::block, g.v3("size", [2.; 3])),
        "Sphere" => {
            let r = g.number("radius", 1.);
            Piece { pos: crate::shapes::ball(r, ROUND, ROUND / 2).pos, index: crate::shapes::ball(r, ROUND, ROUND / 2).index, ..piece }
        }
        "Cylinder" => tube(piece, g, g.number("radius", 1.), g.number("radius", 1.), "top"),
        "Cone" => tube(piece, g, g.number("bottomRadius", 1.), 0., ""),
        _ => return,
    };
    out.add(&piece, m);
}

/// Sides of round shapes.
const ROUND: usize = 32;

fn solid(p: Piece, f: fn(f64, f64, f64) -> crate::mesh::Flat, [w, h, d]: V3) -> Piece {
    let f = f(w, h, d);
    Piece { pos: f.pos, index: f.index, ..p }
}

fn tube(mut p: Piece, g: &Node, low: f64, high: f64, lid: &str) -> Piece {
    let h = g.number("height", 2.) / 2.;
    let at = |i: usize, r: f64, y: f64| {
        let a = i as f64 * TAU / ROUND as f64;
        [r * a.sin(), y, r * a.cos()]
    };
    let mut face = |t: [V3; 3]| t.into_iter().for_each(|q| p.corner(q));
    for i in 0..ROUND {
        let (a, b, c, d) = (at(i, low, -h), at(i + 1, low, -h), at(i + 1, high, h), at(i, high, h));
        if g.flag("side", true) {
            face([a, b, c]);
            if high > 0. {
                face([a, c, d]);
            }
        }
        if g.flag("bottom", true) {
            face([b, a, [0., -h, 0.]]);
        }
        if !lid.is_empty() && g.flag(lid, true) {
            face([d, c, [0., h, 0.]]);
        }
    }
    p
}

fn material(look: &Node, files: &Files) -> Material {
    let m = look.node("material");
    let rgb = |k: &str, otherwise: V3| {
        let [r, g, b, _] = from_srgb(f32s(m.map_or(otherwise, |m| m.v3(k, otherwise))));
        [r, g, b]
    };
    let [r, g, b] = rgb("diffuseColor", [0.8; 3]);
    let map = look.node("texture").and_then(|t| t.word("url").or(None).map(str::to_string)).and_then(|u| files.image(&u)).map(Map::new);
    Material { color: [r, g, b, 1.], emissive: rgb("emissiveColor", [0.; 3]), roughness: 1. - m.map_or(0.2, |m| m.number("shininess", 0.2)) as f32, ..Material::default() }
        .textured(map)
        .faded(1. - m.map_or(0., |m| m.number("transparency", 0.)) as f32)
}

/// Lists of places, each ended by -1.
fn split(n: &[f64]) -> Vec<Vec<usize>> {
    n.split(|&x| x < 0.).filter(|l| !l.is_empty()).map(|l| l.iter().map(|&x| x as usize).collect()).collect()
}

fn faces(g: &Node, mut p: Piece) -> Piece {
    let points = g.node("coord").map_or(&[][..], |c| c.numbers("point"));
    let of = |k: &str, field: &str| g.node(k).map_or(&[][..], |c| c.numbers(field));
    let (colors, normals, uvs) = (of("color", "color"), of("normal", "vector"), of("texCoord", "point"));
    let index = split(g.numbers("coordIndex"));
    let [color_at, normal_at, uv_at] = ["colorIndex", "normalIndex", "texCoordIndex"].map(|k| split(g.numbers(k)));
    let flat = [&g.numbers("colorIndex"), &g.numbers("normalIndex")].map(|l| l.to_vec());
    let row = |l: &[f64], i: usize, n: usize| l.get(i * n..(i + 1) * n).map(xml::v3);
    let ccw = g.flag("ccw", true);
    // A value for each corner has a list like that of the points; one for each face has a single number.
    let pick = |lists: &[Vec<usize>], flat: &[f64], per_vertex: bool, f: usize, k: usize, point: usize| match (per_vertex, flat.is_empty()) {
        (true, true) => point,
        (true, false) => lists.get(f).and_then(|l| l.get(k)).copied().unwrap_or(point),
        (false, true) => f,
        (false, false) => flat.get(f).map_or(f, |&x| x.max(0.) as usize),
    };
    let (by_color, by_normal) = (g.flag("colorPerVertex", true), g.flag("normalPerVertex", true));
    for (f, list) in index.iter().enumerate() {
        if list.iter().any(|&i| (i + 1) * 3 > points.len()) {
            continue;
        }
        let around: Vec<f32> = list.iter().flat_map(|&i| f32s(row(points, i, 3).unwrap_or_default())).collect();
        for t in triangles(&around, &parse::iota(list.len())) {
            for k in if ccw { t } else { [t[2], t[1], t[0]] } {
                p.corner(at(&around, k));
                if !colors.is_empty() {
                    p.color.push(from_srgb(f32s(row(colors, pick(&color_at, &flat[0], by_color, f, k, list[k]), 3).unwrap_or([1.; 3]))));
                }
                if !normals.is_empty() {
                    p.nrm.extend(f32s(row(normals, pick(&normal_at, &flat[1], by_normal, f, k, list[k]), 3).unwrap_or_default()));
                }
                if !uvs.is_empty() {
                    let i = uv_at.get(f).and_then(|l| l.get(k)).copied().unwrap_or(list[k]);
                    let t = row(uvs, i, 2).unwrap_or_default();
                    p.uv.push([t[0] as f32, 1. - t[1] as f32]);
                }
            }
        }
    }
    p
}

fn grid(g: &Node, mut p: Piece) -> Piece {
    let [nx, nz] = ["xDimension", "zDimension"].map(|k| g.number(k, 0.).max(0.) as usize);
    let (dx, dz) = (g.number("xSpacing", 1.), g.number("zSpacing", 1.));
    let height = g.numbers("height");
    if nx < 2 || nz < 2 || height.len() < nx.saturating_mul(nz) {
        return p;
    }
    let at = |x: usize, z: usize| [x as f64 * dx, height[z * nx + x], z as f64 * dz];
    for (x, z) in (0..nz - 1).flat_map(|z| (0..nx - 1).map(move |x| (x, z))) {
        let (a, b, c, d) = (at(x, z), at(x, z + 1), at(x + 1, z + 1), at(x + 1, z));
        let t = if g.flag("ccw", true) { [a, b, c, a, c, d] } else { [a, c, b, a, d, c] };
        t.into_iter().for_each(|q| p.corner(q));
    }
    p
}

/// A cross section drawn along a line.
fn extrusion(g: &Node, mut p: Piece) -> Piece {
    let pairs = |k: &str, none: &[[f64; 2]]| {
        let l: Vec<[f64; 2]> = g.numbers(k).chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        if l.is_empty() { none.to_vec() } else { l }
    };
    let section = pairs("crossSection", &[[1., 1.], [1., -1.], [-1., -1.], [-1., 1.], [1., 1.]]);
    let spine: Vec<V3> = {
        let l: Vec<V3> = g.numbers("spine").chunks_exact(3).map(xml::v3).collect();
        if l.is_empty() { vec![[0.; 3], [0., 1., 0.]] } else { l }
    };
    let sizes = pairs("scale", &[[1.; 2]]);
    let turns: Vec<[f64; 4]> = g.numbers("orientation").chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    let n = spine.len();
    let closed = n > 2 && spine[0] == spine[n - 1];
    let side = |i: usize| match i {
        0 if closed => (spine[n - 2], spine[1]),
        i if i == n - 1 && closed => (spine[n - 2], spine[1]),
        0 => (spine[0], spine[1.min(n - 1)]),
        i => (spine[i - 1], spine[(i + 1).min(n - 1)]),
    };
    let mut last_z = [0., 0., 1.];
    let rings: Vec<Vec<V3>> = (0..n)
        .map(|i| {
            let (before, after) = side(i);
            let y = unit(sub(after, before));
            let y = if len2(y) == 0. { [0., 1., 0.] } else { y };
            let mut z = cross(sub(after, spine[i]), sub(before, spine[i]));
            if len2(z) < 1e-12 {
                z = sub(last_z, scale(y, dot(last_z, y)));
            }
            if len2(z) < 1e-12 {
                z = cross([1., 0., 0.], y);
            }
            let mut z = unit(z);
            if dot(z, last_z) < 0. {
                z = scale(z, -1.);
            }
            last_z = z;
            let x = cross(y, z);
            let turned = turns.get(i).or(turns.last()).map_or(IDENTITY, |t| axis_angle([t[0], t[1], t[2]], t[3]));
            let [sx, sz] = sizes.get(i).or(sizes.last()).copied().unwrap_or([1.; 2]);
            section
                .iter()
                .map(|q| {
                    let q = apply(&turned, [q[0] * sx, 0., q[1] * sz]);
                    add(spine[i], add(add(scale(x, q[0]), scale(y, q[1])), scale(z, q[2])))
                })
                .collect()
        })
        .collect();
    let ccw = g.flag("ccw", true);
    let mut face = |t: [V3; 3]| (if ccw { t } else { [t[2], t[1], t[0]] }).into_iter().for_each(|q| p.corner(q));
    for r in rings.windows(2) {
        for k in 1..section.len() {
            let (a, b, c, d) = (r[0][k - 1], r[0][k], r[1][k], r[1][k - 1]);
            face([a, b, c]);
            face([a, c, d]);
        }
    }
    for (cap, ring, up) in [("beginCap", &rings[0], false), ("endCap", &rings[n - 1], true)] {
        if closed || !g.flag(cap, true) {
            continue;
        }
        let around: Vec<f32> = ring.iter().take(ring.len() - (ring.first() == ring.last()) as usize).flat_map(|&q| f32s(q)).collect();
        for t in triangles(&around, &parse::iota(around.len() / 3)) {
            let t = t.map(|k| at(&around, k));
            face(if up { t } else { [t[2], t[1], t[0]] });
        }
    }
    p
}
