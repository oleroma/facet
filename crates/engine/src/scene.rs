//! The colours of a model: materials, textures and vertex colours beside its triangles.

use crate::mesh::Flat;
use crate::vec::*;
use std::sync::Arc;

pub type Rgba = [f32; 4];

/// Surfaces that say nothing about their colour, as `#b4bac4`.
pub const PLAIN: Rgba = [0.456, 0.491, 0.552, 1.];
pub const WHITE: Rgba = [1.; 4];
const PLAIN_ROUGHNESS: f32 = 0.7;

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel.
    pub rgba: Vec<u8>,
}

/// How a texture lies on a surface.
#[derive(Clone)]
pub struct Map {
    pub image: Arc<Image>,
    /// Whether it repeats along each side.
    pub repeat: [bool; 2],
    /// `u = a*u + b*v + c`, `v = d*u + e*v + f`.
    pub place: [f32; 6],
}

impl Map {
    pub const STRAIGHT: [f32; 6] = [1., 0., 0., 0., 1., 0.];
    pub fn new(image: Arc<Image>) -> Self {
        Map { image, repeat: [true; 2], place: Self::STRAIGHT }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Alpha {
    Solid,
    /// Holes where the texture is less covering than this.
    Cut(f32),
    Blend,
}

#[derive(Clone)]
pub struct Material {
    pub name: String,
    /// Linear, like all colours here.
    pub color: Rgba,
    pub roughness: f32,
    pub metalness: f32,
    pub emissive: [f32; 3],
    pub alpha: Alpha,
    pub unlit: bool,
    pub map: Option<Map>,
    pub normal: Option<Map>,
    pub normal_strength: f32,
    /// Roughness in green, metalness in blue.
    pub rough_metal: Option<Map>,
    pub glow: Option<Map>,
    /// Shade in red.
    pub shade: Option<Map>,
}

impl Default for Material {
    fn default() -> Self {
        Material {
            name: String::new(),
            color: PLAIN,
            roughness: PLAIN_ROUGHNESS,
            metalness: 0.,
            emissive: [0.; 3],
            alpha: Alpha::Solid,
            unlit: false,
            map: None,
            normal: None,
            normal_strength: 1.,
            rough_metal: None,
            glow: None,
            shade: None,
        }
    }
}

impl Material {
    pub fn named(name: impl Into<String>) -> Self {
        Material { name: name.into(), ..Self::default() }
    }
    pub fn faded(mut self, opacity: f32) -> Self {
        self.color[3] = opacity;
        if opacity < 1. {
            self.alpha = Alpha::Blend;
        }
        self
    }
    pub fn textured(mut self, map: Option<Map>) -> Self {
        if map.is_some() {
            self.map = map;
            self.color = [1., 1., 1., self.color[3]];
        }
        self
    }
}

/// Triangles that share a material: `count` corners from `start` in the model's index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    pub start: usize,
    pub count: usize,
    pub material: usize,
}

#[derive(Default)]
pub struct Scene {
    /// One for every vertex, or empty. The top of an image is 0.
    pub uv: Vec<[f32; 2]>,
    /// One for every vertex, or empty.
    pub color: Vec<Rgba>,
    pub groups: Vec<Group>,
    pub materials: Vec<Material>,
}

/// A piece of a model with one material, in its own space. Lists that a file lacks are empty.
#[derive(Default, Clone)]
pub struct Piece {
    pub pos: Vec<f32>,
    pub index: Vec<u32>,
    pub nrm: Vec<f32>,
    pub uv: Vec<[f32; 2]>,
    pub color: Vec<Rgba>,
    pub material: usize,
}

impl Piece {
    /// Adds a corner of its own.
    pub fn corner(&mut self, p: V3) {
        self.index.push(self.pos.len() as u32 / 3);
        self.pos.extend(f32s(p));
    }
    pub fn vertices(&self) -> usize {
        self.pos.len() / 3
    }
}

/// Puts pieces together into one model.
#[derive(Default)]
pub struct Build {
    pub scene: Scene,
    pos: Vec<f32>,
    index: Vec<u32>,
    nrm: Vec<f32>,
    /// Some piece has no normals, so all are worked out again.
    bare: bool,
}

impl Build {
    pub fn material(&mut self, m: Material) -> usize {
        self.scene.materials.push(m);
        self.scene.materials.len() - 1
    }

    pub fn add(&mut self, p: &Piece, m: &M4) {
        let (n, base) = (p.vertices(), self.pos.len() / 3);
        // An index past the end would point into the next piece.
        let whole = |t: &&[u32]| t.iter().all(|&i| (i as usize) < n);
        let mirrored = determinant3(m) < 0.;
        let start = self.index.len();
        self.index.extend(p.index.chunks_exact(3).filter(whole).flat_map(|t| {
            // Mirrored parts keep their outside on the outside.
            let t = if mirrored { [t[2], t[1], t[0]] } else { [t[0], t[1], t[2]] };
            t.map(|i| i + base as u32)
        }));
        let count = self.index.len() - start;
        if count == 0 {
            return;
        }
        self.pos.extend((0..n).flat_map(|i| f32s(apply(m, at(&p.pos, i)))));
        if p.nrm.len() == p.pos.len() {
            let nm = normal_matrix(m);
            self.nrm.extend((0..n).flat_map(|i| f32s(unit(turn(&nm, at(&p.nrm, i))))));
        } else {
            self.bare = true;
        }
        let end = base + n;
        fill(&mut self.scene.uv, &p.uv, [0.; 2], base, end);
        fill(&mut self.scene.color, &p.color, WHITE, base, end);
        match self.scene.groups.last_mut() {
            Some(g) if g.material == p.material => g.count += count,
            _ => self.scene.groups.push(Group { start, count, material: p.material }),
        }
    }

    pub fn finish(mut self) -> (Flat, Scene) {
        let n = self.pos.len() / 3;
        if !self.scene.uv.is_empty() {
            self.scene.uv.resize(n, [0.; 2]);
        }
        if !self.scene.color.is_empty() {
            self.scene.color.resize(n, WHITE);
        }
        (Flat { pos: self.pos, index: self.index, nrm: (!self.bare && n > 0).then_some(self.nrm) }, self.scene)
    }
}

/// Appends values for the vertices from `base` to `end`, where earlier pieces may have had none.
fn fill<T: Copy>(all: &mut Vec<T>, new: &[T], none: T, base: usize, end: usize) {
    if new.len() == end - base {
        all.resize(base, none);
        all.extend_from_slice(new);
    }
}

pub fn linear(x: f32) -> f32 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}
pub fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1. / 2.4) - 0.055 }
}
pub fn from_srgb(c: [f32; 3]) -> Rgba {
    [linear(c[0]), linear(c[1]), linear(c[2]), 1.]
}
/// `#rrggbb` or `#rrggbbaa`.
pub fn from_hex(s: &str) -> Option<Rgba> {
    let h = s.trim().strip_prefix('#')?;
    let byte = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map(|x| x as f32 / 255.);
    let [r, g, b, _] = from_srgb([byte(0)?, byte(2)?, byte(4)?]);
    Some([r, g, b, byte(6).unwrap_or(1.)])
}

const THUMB: u32 = 24;

/// Changes when the picture does.
fn image_hash(i: &Image) -> String {
    let small = |x: u32, y: u32| {
        let span = |k: u32, size: u32| (k * size / THUMB) as usize..(((k + 1) * size).div_ceil(THUMB) as usize).min(size as usize);
        let (mut sum, mut n) = ([0u64; 4], 0);
        for row in span(y, i.height) {
            for col in span(x, i.width) {
                let p = &i.rgba[(row * i.width as usize + col) * 4..][..4];
                (0..4).for_each(|k| sum[k] += p[k] as u64);
                n += 1;
            }
        }
        sum.map(|s| (s / n.max(1)) as u8)
    };
    const FNV: (u32, u32) = (2166136261, 16777619);
    let h = (0..THUMB * THUMB).flat_map(|k| small(k % THUMB, k / THUMB)).fold(FNV.0, |h, v| (h ^ v as u32).wrapping_mul(FNV.1));
    format!("{}×{} {}", i.width, i.height, &format!("{h:08x}")[..6])
}

/// One comparable line for each material in use, so that a recoloured or retextured model shows up as changed.
pub fn list_materials(s: &Scene) -> Vec<String> {
    let mut used: Vec<usize> = Vec::new();
    for g in &s.groups {
        if !used.contains(&g.material) {
            used.push(g.material);
        }
    }
    used.iter()
        .enumerate()
        .map(|(i, &m)| {
            let m = &s.materials[m];
            let [r, g, b] = [0, 1, 2].map(|k| (srgb(m.color[k].clamp(0., 1.)) * 255.).round() as u8);
            let mut f = vec![format!("colour #{r:02x}{g:02x}{b:02x}"), format!("roughness {:.2}", m.roughness), format!("metalness {:.2}", m.metalness)];
            if m.color[3] < 1. {
                f.push(format!("opacity {:.2}", m.color[3]));
            }
            let maps = [("map", &m.map), ("normalMap", &m.normal), ("roughnessMap", &m.rough_metal), ("emissiveMap", &m.glow), ("aoMap", &m.shade)];
            f.extend(maps.iter().filter_map(|(k, t)| t.as_ref().map(|t| format!("{k} {}", image_hash(&t.image)))));
            let name = if m.name.is_empty() { format!("Material {}", i + 1) } else { m.name.replace('\t', " ") };
            format!("{name}\t{}", f.join("\t"))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialChange {
    pub name: String,
    pub what: String,
}

pub fn material_changes(a: &[String], b: &[String]) -> Vec<MaterialChange> {
    let read = |l: &[String]| -> Vec<(String, Vec<(String, String)>)> {
        l.iter()
            .map(|s| {
                let mut f = s.split('\t');
                let name = f.next().unwrap_or("").to_string();
                (name, f.filter_map(|x| x.split_once(' ')).map(|(k, v)| (k.into(), v.into())).collect())
            })
            .collect()
    };
    let (a, b) = (read(a), read(b));
    let mut out = Vec::new();
    let mut say = |name: &str, what: String| out.push(MaterialChange { name: name.into(), what });
    for (name, now) in &b {
        let Some((_, was)) = a.iter().find(|x| &x.0 == name) else {
            say(name, "new material".into());
            continue;
        };
        let of = |l: &[(String, String)], k: &str| l.iter().find(|x| x.0 == k).map(|x| x.1.clone());
        let is_map = |k: &str| k.to_lowercase().ends_with("map");
        let changed = now.iter().filter(|(k, v)| of(was, k).as_ref() != Some(v)).map(|(k, v)| match k.as_str() {
            "map" => "texture replaced".into(),
            k if is_map(k) => format!("{} texture replaced", k.trim_end_matches("Map")),
            k => format!("{k} {} → {v}", of(was, k).unwrap_or("-".into())),
        });
        let gone = was.iter().filter(|(k, _)| is_map(k) && of(now, k).is_none()).map(|_| "texture removed".to_string());
        let what: Vec<String> = changed.chain(gone).collect();
        if !what.is_empty() {
            say(name, what.join(", "));
        }
    }
    for (name, _) in a.iter().filter(|x| !b.iter().any(|y| y.0 == x.0)) {
        say(name, "material removed".into());
    }
    out
}
