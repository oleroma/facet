//! 3DS files from 3D Studio.

use super::*;
use crate::scene::Material;
use crate::vec::*;

mod chunk {
    pub const MAIN: u16 = 0x4d4d;
    pub const EDITOR: u16 = 0x3d3d;
    pub const OBJECT: u16 = 0x4000;
    pub const MESH: u16 = 0x4100;
    pub const POINTS: u16 = 0x4110;
    pub const FACES: u16 = 0x4120;
    pub const FACE_MATERIAL: u16 = 0x4130;
    pub const UV: u16 = 0x4140;
    pub const MATERIAL: u16 = 0xafff;
    pub const MATERIAL_NAME: u16 = 0xa000;
    pub const DIFFUSE: u16 = 0xa020;
    pub const SHININESS: u16 = 0xa040;
    pub const TRANSPARENCY: u16 = 0xa050;
    pub const TEXTURE: u16 = 0xa200;
    pub const TEXTURE_NAME: u16 = 0xa300;
    pub const COLOR_F: u16 = 0x0010;
    pub const COLOR_24: u16 = 0x0011;
    pub const COLOR_24_GAMMA: u16 = 0x0012;
    pub const COLOR_F_GAMMA: u16 = 0x0013;
    pub const PERCENT: u16 = 0x0030;
    pub const PERCENT_F: u16 = 0x0031;
}

const HEAD: usize = 6;
const FACE_SIZE: usize = 8;

/// The chunks in a piece of the file.
fn chunks(b: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + HEAD <= b.len() {
        let size = Bytes(b).u32(i + 2) as usize;
        if size < HEAD {
            break;
        }
        let end = i.saturating_add(size).min(b.len());
        out.push((Bytes(b).u16(i), &b[i + HEAD..end]));
        i = end;
    }
    out
}

/// A name that ends with a zero, and what follows it.
fn name(b: &[u8]) -> (String, &[u8]) {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    (String::from_utf8_lossy(&b[..n]).into_owned(), &b[(n + 1).min(b.len())..])
}

pub fn read(b: &[u8], files: &Files) -> Res<Build> {
    let main = chunks(b);
    let Some((chunk::MAIN, main)) = main.first() else { return Err("This is not a valid 3DS file".into()) };
    let mut out = Build::default();
    let plain = out.material(Material::default());
    let editor: Vec<(u16, &[u8])> = chunks(main).into_iter().filter(|c| c.0 == chunk::EDITOR).flat_map(|c| chunks(c.1)).collect();
    for (_, m) in editor.iter().filter(|c| c.0 == chunk::MATERIAL) {
        let m = material(m, files);
        out.material(m);
    }
    for (_, o) in editor.iter().filter(|c| c.0 == chunk::OBJECT) {
        for (_, m) in chunks(name(o).1).into_iter().filter(|c| c.0 == chunk::MESH) {
            for p in mesh(m, &out.scene.materials, plain) {
                out.add(&p, &IDENTITY);
            }
        }
    }
    Ok(out)
}

fn material(b: &[u8], files: &Files) -> Material {
    let mut m = Material::default();
    for (id, b) in chunks(b) {
        match id {
            chunk::MATERIAL_NAME => m.name = name(b).0,
            chunk::DIFFUSE => m.color = color(b).unwrap_or(m.color),
            chunk::SHININESS => m.roughness = 1. - percent(b),
            chunk::TRANSPARENCY => m = m.faded(1. - percent(b)),
            chunk::TEXTURE => {
                let file = chunks(b).into_iter().find(|c| c.0 == chunk::TEXTURE_NAME).map(|c| name(c.1).0);
                m = m.textured(file.and_then(|f| files.image(&f)).map(Map::new));
            }
            _ => {}
        }
    }
    let map = m.map.clone();
    m.textured(map)
}

fn color(b: &[u8]) -> Option<Rgba> {
    chunks(b).into_iter().find_map(|(id, c)| match id {
        chunk::COLOR_24 | chunk::COLOR_24_GAMMA => Some(from_srgb([0, 1, 2].map(|k| Bytes(c).u8(k) as f32 / 255.))),
        chunk::COLOR_F | chunk::COLOR_F_GAMMA => Some(from_srgb([0, 1, 2].map(|k| Bytes(c).f32(k * 4)))),
        _ => None,
    })
}
fn percent(b: &[u8]) -> f32 {
    chunks(b)
        .into_iter()
        .find_map(|(id, c)| match id {
            chunk::PERCENT => Some(Bytes(c).u16(0) as f32 / 100.),
            chunk::PERCENT_F => Some(Bytes(c).f32(0)),
            _ => None,
        })
        .unwrap_or(0.)
        .clamp(0., 1.)
}

fn mesh(b: &[u8], materials: &[Material], plain: usize) -> Vec<Piece> {
    let mut all = Piece::default();
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (id, b) in chunks(b) {
        let v = Bytes(b);
        let count = v.u16(0) as usize;
        match id {
            chunk::POINTS => all.pos = (0..count * 3).map(|k| v.f32(2 + k * 4)).collect(),
            chunk::UV => all.uv = (0..count).map(|k| [v.f32(2 + k * 8), 1. - v.f32(6 + k * 8)]).collect(),
            chunk::FACES => {
                all.index = (0..count).flat_map(|f| [0, 2, 4].map(|k| v.u16(2 + f * FACE_SIZE + k) as u32)).collect();
                for (_, g) in chunks(&b[(2 + count * FACE_SIZE).min(b.len())..]).into_iter().filter(|c| c.0 == chunk::FACE_MATERIAL) {
                    let (name, list) = name(g);
                    let v = Bytes(list);
                    let faces = (0..v.u16(0) as usize).map(|k| v.u16(2 + k * 2) as usize).collect();
                    groups.push((materials.iter().position(|m| m.name == name).unwrap_or(plain), faces));
                }
            }
            _ => {}
        }
    }
    let faces = all.index.len() / 3;
    let mut of = vec![plain; faces];
    for (material, list) in &groups {
        list.iter().filter(|&&f| f < faces).for_each(|&f| of[f] = *material);
    }
    let mut used = of.clone();
    used.sort();
    used.dedup();
    used.into_iter()
        .map(|material| Piece {
            index: (0..faces).filter(|&f| of[f] == material).flat_map(|f| [0, 1, 2].map(|k| all.index[f * 3 + k])).collect(),
            material,
            ..all.clone()
        })
        .collect()
}
