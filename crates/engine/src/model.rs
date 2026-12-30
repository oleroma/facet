//! One version of one file, ready to draw and to compare.

use crate::diff::{Probe, Tree};
use crate::load::{self, Files, NO_TRIANGLES};
use crate::mesh::*;
use crate::parse::Res;
use crate::scene::{Scene, list_materials};
use crate::vec::*;
use std::sync::{Arc, OnceLock};

/// Above this many triangles, outlines would be a black mass and take seconds.
const EDGES_UP_TO: usize = 3_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Up {
    Y,
    Z,
}

pub struct Model {
    pub name: String,
    pub ext: String,
    pub bytes: usize,
    pub up: Up,
    pub flat: Flat,
    pub topo: Topo,
    /// Positions of the corners of all triangles.
    pub soup: Vec<f32>,
    pub normals: Vec<[i16; 4]>,
    /// Like `normals`, but each triangle flat.
    pub facets: Vec<[i16; 4]>,
    pub edges: Vec<f32>,
    pub stats: Stats,
    /// Original materials and textures, for files that have them.
    pub scene: Option<Scene>,
    pub materials: Vec<String>,
    tree: OnceLock<Arc<Tree>>,
}

/// What of a big model can be drawn before the rest is known.
pub struct FirstLook {
    pub soup: Vec<f32>,
    pub normals: Vec<[i16; 4]>,
    pub min: V3,
    pub max: V3,
}
/// Smaller files are ready as fast.
const FIRST_LOOK_FROM: usize = 900_000;

pub fn extension(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_lowercase()
}

impl Model {
    /// Reads a file. `early` gets a first look at a big one.
    pub fn read(name: &str, b: &[u8], files: &Files, early: Option<&dyn Fn(FirstLook)>) -> Res<Model> {
        let ext = extension(name);
        let r = load::read(&ext, b, files)?;
        if let Some(show) = early.filter(|_| r.flat.index.len() > FIRST_LOOK_FROM) {
            show(first_look(&r.flat));
        }
        let up = if load::z_up(&ext) { Up::Z } else { Up::Y };
        Model::of(name, b.len(), up, r.flat, r.scene)
    }

    pub fn of(name: &str, bytes: usize, up: Up, mut flat: Flat, scene: Option<Scene>) -> Res<Model> {
        flat.pos.iter_mut().filter(|x| !x.is_finite()).for_each(|x| *x = 0.);
        let topo = topo(&flat);
        if topo.n_t == 0 {
            return Err(NO_TRIANGLES.into());
        }
        let ((soup, normals), facets, edges, stats) = std::thread::scope(|s| {
            let shape = s.spawn(|| (soup(&flat), corner_normals(&flat, &topo)));
            let facets = s.spawn(|| facet_normals(&topo));
            let edges = s.spawn(|| if topo.n_t < EDGES_UP_TO { feature_edges(&topo) } else { vec![] });
            let stats = stats(&topo);
            (shape.join().unwrap(), facets.join().unwrap(), edges.join().unwrap(), stats)
        });
        let materials = scene.as_ref().map(list_materials).unwrap_or_default();
        Ok(Model { name: name.into(), ext: extension(name), bytes, up, flat, topo, soup, normals, facets, edges, stats, scene, materials, tree: OnceLock::new() })
    }

    /// Finds nearest points and hit triangles; built when first needed.
    pub fn tree(&self) -> Arc<Tree> {
        self.tree.get_or_init(|| Arc::new(Tree::new(&self.topo))).clone()
    }
    pub fn probe(&self) -> Probe<'_> {
        Probe::new(&self.topo, self.tree())
    }

    /// A moved copy.
    pub fn moved(&self, m: &M4) -> Res<Model> {
        let each = |list: &[f32], f: fn(&M4, V3) -> V3| (0..list.len() / 3).flat_map(|i| f32s(f(m, at(list, i)))).collect();
        let flat = Flat { pos: each(&self.flat.pos, apply), index: self.flat.index.clone(), nrm: self.flat.nrm.as_ref().map(|n| each(n, turn)) };
        Model::of(&self.name, self.bytes, self.up, flat, None)
    }
}

/// Positions and one normal per face, without welding.
fn first_look(flat: &Flat) -> FirstLook {
    let soup = soup(flat);
    let normals = soup
        .chunks_exact(9)
        .flat_map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| at(t, k));
            [pack(cross(sub(b, a), sub(c, a))); 3]
        })
        .collect();
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in soup.chunks_exact(3) {
        for k in 0..3 {
            min[k] = min[k].min(p[k] as f64);
            max[k] = max[k].max(p[k] as f64);
        }
    }
    FirstLook { soup, normals, min, max }
}
