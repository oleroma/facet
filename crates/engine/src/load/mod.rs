//! Reads every format Facet opens into triangles, with colours where a file has them.

mod amf;
mod collada;
mod fbx;
mod gltf;
mod max;
mod obj;
mod ply;
mod threemf;
mod vrml;
mod xml;

use crate::mesh::Flat;
use crate::parse::{self, Res};
use crate::scene::*;
use std::collections::HashMap;
use crate::zip;
use std::sync::{Arc, Mutex};

/// Reads a file that sits next to the model: textures, .bin buffers, .mtl libraries.
pub type Sibling<'a> = &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync);

/// Formats whose models stand along Z.
const Z_UP: [&str; 5] = ["stl", "3mf", "amf", "off", "3ds"];

pub fn z_up(ext: &str) -> bool {
    Z_UP.contains(&ext)
}

/// What a file is read with.
pub struct Files<'a> {
    pub sibling: Sibling<'a>,
    /// Leaves out the textures: enough for a small picture.
    pub bare: bool,
    seen: Mutex<HashMap<String, Option<Arc<Image>>>>,
}

impl<'a> Files<'a> {
    pub fn new(sibling: Sibling<'a>, bare: bool) -> Self {
        Files { sibling, bare, seen: Mutex::default() }
    }
    /// A file named in the model, whose name may be a whole path on another computer.
    fn companion(&self, name: &str) -> Option<Vec<u8>> {
        let name = percent_decoded(name.trim()).replace('\\', "/");
        let name = name.strip_prefix("file://").unwrap_or(&name);
        if name.is_empty() || name.starts_with("http:") || name.starts_with("https:") {
            return None;
        }
        let rel = name.strip_prefix("./").unwrap_or(name);
        (self.sibling)(rel).or_else(|| (self.sibling)(rel.rsplit('/').next()?))
    }
    /// A texture by its file name.
    fn image(&self, name: &str) -> Option<Arc<Image>> {
        self.image_from(name, || self.companion(name))
    }
    /// A texture under a name of its own, read once.
    fn image_from(&self, name: &str, data: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<Image>> {
        if self.bare {
            return None;
        }
        if let Some(known) = self.seen.lock().unwrap().get(name) {
            return known.clone();
        }
        let image = data().and_then(|d| picture(&d)).map(Arc::new);
        self.seen.lock().unwrap().insert(name.into(), image.clone());
        image
    }
}

fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|x| u8::from_str_radix(x, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}

const KTX2: &[u8] = b"\xabKTX 20\xbb";

/// The pixels of an image file, or nothing when it cannot be read.
fn picture(b: &[u8]) -> Option<Image> {
    if b.starts_with(KTX2) {
        let t = basisu::Transcoder::new(b).ok()?;
        let (width, height) = t.base_dimensions();
        return Some(Image { width, height, rgba: t.transcode(0, basisu::TargetFormat::Rgba32, basisu::DecodeFlags::NONE).ok()? });
    }
    // TGA has no mark to know it by, so it is what is left.
    let kind = image::guess_format(b).unwrap_or(image::ImageFormat::Tga);
    let i = image::load_from_memory_with_format(b, kind).ok()?.into_rgba8();
    Some(Image { width: i.width(), height: i.height(), rgba: i.into_raw() })
}

/// A model straight from its file.
pub struct Read {
    pub flat: Flat,
    /// Only for files that say something about colours.
    pub scene: Option<Scene>,
}

/// `ext` is in lower case.
pub fn read(ext: &str, b: &[u8], files: &Files) -> Res<Read> {
    if b.is_empty() {
        return Err("This file is empty".into());
    }
    let plain = |flat| Ok(Read { flat, scene: None });
    let build = match ext {
        "stl" => return plain(parse::stl(b)?),
        "off" => return plain(parse::off(b)?),
        "obj" => return obj::read(b, files),
        "ply" => {
            let (flat, scene) = ply::read(b)?.finish();
            return with_triangles(Read { flat, scene: (!scene.color.is_empty()).then_some(scene) }, "This PLY file is a point cloud, which Facet cannot show yet");
        }
        "glb" | "gltf" => gltf::read(ext, b, files)?,
        "fbx" => fbx::read(b, files)?,
        "dae" => collada::read(b, files)?,
        "3mf" => threemf::read(b, files)?,
        "amf" => amf::read(b)?,
        "3ds" => max::read(b, files)?,
        "wrl" => vrml::read(b, files)?,
        _ => return Err(format!("Facet cannot open .{ext} files")),
    };
    let (flat, scene) = build.finish();
    with_triangles(Read { flat, scene: Some(scene) }, NO_TRIANGLES)
}

pub const NO_TRIANGLES: &str = "This file has no triangles to show";

fn with_triangles(r: Read, otherwise: &str) -> Res<Read> {
    if r.flat.index.is_empty() { Err(otherwise.into()) } else { Ok(r) }
}

/// Little-endian numbers from a binary file. Past the end there are zeros.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn get<const N: usize>(&self, i: usize) -> [u8; N] {
        self.0.get(i..i.saturating_add(N)).and_then(|x| x.try_into().ok()).unwrap_or([0; N])
    }
    fn u8(&self, i: usize) -> u8 {
        self.get::<1>(i)[0]
    }
    fn u16(&self, i: usize) -> u16 {
        u16::from_le_bytes(self.get(i))
    }
    fn u32(&self, i: usize) -> u32 {
        u32::from_le_bytes(self.get(i))
    }
    fn f32(&self, i: usize) -> f32 {
        f32::from_le_bytes(self.get(i))
    }
}

/// Collects loose corners into one piece for each material, in order of first use.
#[derive(Default)]
struct Sorted(Vec<Piece>);

impl Sorted {
    fn of(&mut self, material: usize) -> &mut Piece {
        let i = self.0.iter().position(|p| p.material == material).unwrap_or_else(|| {
            self.0.push(Piece { material, ..Piece::default() });
            self.0.len() - 1
        });
        &mut self.0[i]
    }
}
