//! glTF and GLB files, with the extensions that change shapes or common looks.

use super::*;
use crate::scene::Material;
use crate::vec::*;
use serde_json::Value;
use std::borrow::Cow;

const GLB: u32 = 0x46546c67;
const GLB_HEAD: usize = 12;
const CHUNK_HEAD: usize = 8;
const JSON_CHUNK: u32 = 0x4e4f534a;
const DEEPEST: usize = 128;

mod mode {
    pub const TRIANGLES: u64 = 4;
    pub const STRIP: u64 = 5;
    pub const FAN: u64 = 6;
}
mod component {
    pub const I8: u64 = 5120;
    pub const U8: u64 = 5121;
    pub const I16: u64 = 5122;
    pub const U16: u64 = 5123;
    pub const U32: u64 = 5125;
}

struct Reader<'a> {
    json: Value,
    buffers: Vec<Cow<'a, [u8]>>,
    /// Buffer views that were packed, once they are unpacked.
    unpacked: HashMap<usize, Vec<u8>>,
    files: &'a Files<'a>,
    out: Build,
    plain: usize,
    materials: Vec<usize>,
}

/// Number under a key.
fn int(v: &Value, k: &str) -> Option<usize> {
    v[k].as_u64().map(|x| x as usize)
}
fn float(v: &Value, k: &str) -> Option<f32> {
    v[k].as_f64().map(|x| x as f32)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}
fn floats<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let l = v.as_array().filter(|a| a.len() >= N)?;
    Some(std::array::from_fn(|k| l[k].as_f64().unwrap_or(0.)))
}

fn damaged(what: &str) -> String {
    format!("This glTF file is damaged: {what}")
}

pub fn read(ext: &str, b: &[u8], files: &Files) -> Res<Build> {
    let (text, inside) = if ext == "glb" { chunks(b)? } else { (b, None) };
    let json: Value = serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text)).map_err(|e| damaged(&e.to_string()))?;
    let buffers = list(&json["buffers"])
        .iter()
        .enumerate()
        .map(|(i, v)| match v["uri"].as_str() {
            Some(uri) => data_uri(uri).or_else(|| files.companion(uri)).map(Cow::Owned).ok_or_else(|| format!("{} is missing", uri.get(..80).unwrap_or(uri))),
            // Packed views may leave the buffer that they fill without data.
            None => Ok(Cow::Borrowed(inside.filter(|_| i == 0).unwrap_or(&[]))),
        })
        .collect::<Res<Vec<_>>>()?;
    let mut out = Build::default();
    let plain = out.material(Material { color: WHITE, roughness: 1., ..Material::default() });
    let mut r = Reader { json, buffers, unpacked: HashMap::new(), files, out, plain, materials: vec![] };
    r.unpack()?;
    r.materials = list(&r.json["materials"])
        .to_vec()
        .iter()
        .map(|m| {
            let m = r.material(m);
            r.out.material(m)
        })
        .collect();
    let nodes = list(&r.json["nodes"]).to_vec();
    let mut worlds: Vec<Option<M4>> = vec![None; nodes.len()];
    let scene = &r.json["scenes"][int(&r.json, "scene").unwrap_or(0)]["nodes"];
    let roots: Vec<usize> = match scene.as_array() {
        Some(l) => l.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect(),
        None => {
            let below: Vec<usize> = nodes.iter().flat_map(|n| list(&n["children"])).filter_map(|c| c.as_u64().map(|c| c as usize)).collect();
            (0..nodes.len()).filter(|n| !below.contains(n)).collect()
        }
    };
    let mut order = Vec::new();
    for n in roots {
        walk(&nodes, n, &IDENTITY, &mut worlds, &mut order, 0);
    }
    for n in order {
        r.node(&nodes[n], &worlds[n].unwrap_or(IDENTITY), &worlds)?;
    }
    Ok(r.out)
}

fn chunks(b: &[u8]) -> Res<(&[u8], Option<&[u8]>)> {
    let v = Bytes(b);
    if b.len() < GLB_HEAD + CHUNK_HEAD || v.u32(0) != GLB {
        return Err("This is not a valid GLB file".into());
    }
    if v.u32(4) < 2 {
        return Err("This file is in an old version of glTF, which Facet cannot open".into());
    }
    let mut parts = Vec::new();
    let mut i = GLB_HEAD;
    while i + CHUNK_HEAD <= b.len() {
        let from = i + CHUNK_HEAD;
        let to = from.saturating_add(v.u32(i) as usize).min(b.len());
        parts.push((v.u32(i + 4), &b[from..to]));
        i = to;
    }
    match parts[..] {
        [(JSON_CHUNK, json), ..] => Ok((json, parts.get(1).map(|p| p.1))),
        _ => Err("This is not a valid GLB file".into()),
    }
}

fn data_uri(uri: &str) -> Option<Vec<u8>> {
    let (head, data) = uri.strip_prefix("data:")?.split_once(',')?;
    if !head.ends_with(";base64") {
        return Some(percent_decoded(data).into_bytes());
    }
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for v in data.bytes().filter_map(value) {
        bits = bits << 6 | v as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

fn own_matrix(n: &Value) -> M4 {
    if let Some(m) = floats::<16>(&n["matrix"]) {
        return m;
    }
    place(floats(&n["translation"]), floats(&n["rotation"]), floats(&n["scale"]))
}
fn place(t: Option<V3>, r: Option<[f64; 4]>, s: Option<V3>) -> M4 {
    mul(&mul(&translation(t.unwrap_or([0.; 3])), &rotation(r.unwrap_or([0., 0., 0., 1.]))), &scaling(s.unwrap_or([1.; 3])))
}

fn walk(nodes: &[Value], n: usize, above: &M4, worlds: &mut Vec<Option<M4>>, order: &mut Vec<usize>, depth: usize) {
    if n >= nodes.len() || worlds[n].is_some() || depth > DEEPEST {
        return;
    }
    let m = mul(above, &own_matrix(&nodes[n]));
    worlds[n] = Some(m);
    order.push(n);
    for c in list(&nodes[n]["children"]).iter().filter_map(Value::as_u64) {
        walk(nodes, c as usize, &m, worlds, order, depth + 1);
    }
}

fn component_size(t: u64) -> usize {
    match t {
        component::I8 | component::U8 => 1,
        component::I16 | component::U16 => 2,
        _ => 4,
    }
}

/// The numbers of an accessor, `n` in a row.
struct Rows {
    n: usize,
    data: Vec<f64>,
}

impl Rows {
    fn row(&self, i: usize) -> &[f64] {
        self.data.get(i * self.n..(i + 1) * self.n).unwrap_or(&[])
    }
    fn v3(&self, i: usize) -> V3 {
        xml::v3(self.row(i))
    }
}

/// Where whole numbers stand for -1 to 1.
fn full(t: u64) -> f64 {
    match t {
        component::I8 => i8::MAX as f64,
        component::U8 => u8::MAX as f64,
        component::I16 => i16::MAX as f64,
        component::U16 => u16::MAX as f64,
        component::U32 => u32::MAX as f64,
        _ => 1.,
    }
}

impl Reader<'_> {
    /// Unpacks the buffer views that meshopt packed.
    fn unpack(&mut self) -> Res<()> {
        for (i, view) in list(&self.json["bufferViews"]).iter().enumerate() {
            let x = &view["extensions"];
            let Some(p) = ["EXT_meshopt_compression", "KHR_meshopt_compression"].iter().map(|k| &x[*k]).find(|p| p.is_object()) else { continue };
            let (stride, count) = (int(p, "byteStride").unwrap_or(0), int(p, "count").unwrap_or(0));
            let from = int(p, "byteOffset").unwrap_or(0);
            let b = self
                .buffers
                .get(int(p, "buffer").unwrap_or(0))
                .and_then(|b| b.get(from..from.checked_add(int(p, "byteLength").unwrap_or(0))?))
                .ok_or_else(|| damaged("packed data is missing"))?;
            let data =
                meshopt_unpack(b, stride, count, p["mode"].as_str().unwrap_or(""), p["filter"].as_str().unwrap_or("NONE")).ok_or_else(|| damaged("packed data cannot be read"))?;
            self.unpacked.insert(i, data);
        }
        Ok(())
    }

    fn view(&self, i: usize) -> Option<&[u8]> {
        if let Some(d) = self.unpacked.get(&i) {
            return Some(d);
        }
        let v = self.json["bufferViews"].get(i)?;
        let from = int(v, "byteOffset").unwrap_or(0);
        self.buffers.get(int(v, "buffer")?)?.get(from..from.checked_add(int(v, "byteLength")?)?)
    }

    fn accessor(&self, i: &Value) -> Res<Option<Rows>> {
        let Some(i) = i.as_u64() else { return Ok(None) };
        let missing = || damaged("a list of numbers is missing");
        let a = self.json["accessors"].get(i as usize).ok_or_else(missing)?;
        let n = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4" | "MAT2") => 4,
            Some("MAT3") => 9,
            Some("MAT4") => 16,
            _ => return Err(missing()),
        };
        let kind = a["componentType"].as_u64().unwrap_or(0);
        let count = int(a, "count").unwrap_or(0);
        let mut data = match int(a, "bufferView") {
            Some(v) => {
                let b = self.view(v).ok_or_else(missing)?;
                let packed = n * component_size(kind);
                let stride = int(&self.json["bufferViews"][v], "byteStride").unwrap_or(packed);
                numbers(b, int(a, "byteOffset").unwrap_or(0), stride, n, count, kind).ok_or_else(missing)?
            }
            None if count.saturating_mul(n) <= u32::MAX as usize => vec![0.; count * n],
            None => return Err(missing()),
        };
        let s = &a["sparse"];
        if let Some(m) = int(s, "count") {
            let read = |p: &Value, n: usize, kind: u64| numbers(self.view(int(p, "bufferView")?)?, int(p, "byteOffset").unwrap_or(0), n * component_size(kind), n, m, kind);
            let at = read(&s["indices"], 1, s["indices"]["componentType"].as_u64().unwrap_or(0)).ok_or_else(missing)?;
            let values = read(&s["values"], n, kind).ok_or_else(missing)?;
            for (at, v) in at.iter().zip(values.chunks_exact(n)).filter(|(at, _)| (**at as usize) < count) {
                data[*at as usize * n..][..n].copy_from_slice(v);
            }
        }
        if a["normalized"].as_bool() == Some(true) {
            let k = full(kind);
            data.iter_mut().for_each(|x| *x = (*x / k).max(-1.));
        }
        Ok(Some(Rows { n, data }))
    }

    fn image(&self, texture: &Value) -> Option<Map> {
        let t = self.json["textures"].get(int(texture, "index")?)?;
        let other = ["KHR_texture_basisu", "EXT_texture_webp"].iter().find_map(|k| int(&t["extensions"][*k], "source"));
        let i = other.or(int(t, "source"))?;
        let source = self.json["images"].get(i)?;
        let image = self.files.image_from(&format!("image {i}"), || match source["uri"].as_str() {
            Some(uri) => data_uri(uri).or_else(|| self.files.companion(uri)),
            None => self.view(int(source, "bufferView")?).map(<[u8]>::to_vec),
        })?;
        const CLAMP: u64 = 33071;
        let sampler = int(t, "sampler").map(|s| &self.json["samplers"][s]);
        let repeat = ["wrapS", "wrapT"].map(|k| sampler.and_then(|s| s[k].as_u64()) != Some(CLAMP));
        let x = &texture["extensions"]["KHR_texture_transform"];
        let [ox, oy] = floats::<2>(&x["offset"]).unwrap_or([0.; 2]);
        let [sx, sy] = floats::<2>(&x["scale"]).unwrap_or([1.; 2]);
        let (sin, cos) = x["rotation"].as_f64().unwrap_or(0.).sin_cos();
        let place = [cos * sx, sin * sy, ox, -sin * sx, cos * sy, oy].map(|x| x as f32);
        Some(Map { image, repeat, place })
    }

    fn material(&self, m: &Value) -> Material {
        let p = &m["pbrMetallicRoughness"];
        let glow = floats::<3>(&m["emissiveFactor"]).unwrap_or([0.; 3]);
        let strength = float(&m["extensions"]["KHR_materials_emissive_strength"], "emissiveStrength").unwrap_or(1.);
        // Files from before metal and roughness say what they need in an extension.
        let old = &m["extensions"]["KHR_materials_pbrSpecularGlossiness"];
        let (color, map) = if old.is_object() { (&old["diffuseFactor"], &old["diffuseTexture"]) } else { (&p["baseColorFactor"], &p["baseColorTexture"]) };
        Material {
            color: floats::<4>(color).map_or(WHITE, |c| c.map(|x| x as f32)),
            roughness: if old.is_object() { 1. - float(old, "glossinessFactor").unwrap_or(1.) } else { float(p, "roughnessFactor").unwrap_or(1.) },
            metalness: if old.is_object() { 0. } else { float(p, "metallicFactor").unwrap_or(1.) },
            emissive: glow.map(|x| x as f32 * strength),
            alpha: match m["alphaMode"].as_str() {
                Some("MASK") => Alpha::Cut(float(m, "alphaCutoff").unwrap_or(0.5)),
                Some("BLEND") => Alpha::Blend,
                _ => Alpha::Solid,
            },
            unlit: m["extensions"]["KHR_materials_unlit"].is_object(),
            map: self.image(map),
            normal: self.image(&m["normalTexture"]),
            normal_strength: float(&m["normalTexture"], "scale").unwrap_or(1.),
            rough_metal: self.image(&p["metallicRoughnessTexture"]),
            glow: self.image(&m["emissiveTexture"]),
            shade: self.image(&m["occlusionTexture"]),
            ..Material::named(m["name"].as_str().unwrap_or(""))
        }
    }

    fn node(&mut self, node: &Value, world: &M4, worlds: &[Option<M4>]) -> Res<()> {
        let Some(mesh) = int(node, "mesh").and_then(|m| self.json["meshes"].get(m)).cloned() else { return Ok(()) };
        let weights = list(if node["weights"].is_array() { &node["weights"] } else { &mesh["weights"] }).iter().map(|w| w.as_f64().unwrap_or(0.)).collect::<Vec<_>>();
        let bones = int(node, "skin").and_then(|s| self.json["skins"].get(s)).map(|s| self.bones(s, worlds)).transpose()?;
        let placed = self.instances(node, world)?;
        for p in list(&mesh["primitives"]) {
            let Some(mut piece) = self.primitive(p, &weights)? else { continue };
            // Bones say where in the scene a point is, whatever node the mesh hangs on.
            if let Some(b) = &bones {
                self.bend(&mut piece, &p["attributes"], b)?;
                self.out.add(&piece, &IDENTITY);
                continue;
            }
            placed.iter().for_each(|m| self.out.add(&piece, m));
        }
        Ok(())
    }

    fn instances(&self, node: &Value, world: &M4) -> Res<Vec<M4>> {
        let a = &node["extensions"]["EXT_mesh_gpu_instancing"]["attributes"];
        if !a.is_object() {
            return Ok(vec![*world]);
        }
        let [t, r, s] = ["TRANSLATION", "ROTATION", "SCALE"].map(|k| self.accessor(&a[k]));
        let (t, r, s) = (t?, r?, s?);
        let count = [&t, &r, &s].into_iter().flatten().map(|x| x.data.len() / x.n).max().unwrap_or(0);
        let turn = |r: &Rows, i: usize| r.row(i).try_into().unwrap_or([0., 0., 0., 1.]);
        Ok((0..count).map(|i| mul(world, &place(t.as_ref().map(|x| x.v3(i)), r.as_ref().map(|x| turn(x, i)), s.as_ref().map(|x| x.v3(i))))).collect())
    }

    fn bones(&self, skin: &Value, worlds: &[Option<M4>]) -> Res<Vec<M4>> {
        let inverse = self.accessor(&skin["inverseBindMatrices"])?;
        Ok(list(&skin["joints"])
            .iter()
            .enumerate()
            .map(|(i, j)| {
                let world = j.as_u64().and_then(|j| *worlds.get(j as usize)?).unwrap_or(IDENTITY);
                let bind = inverse.as_ref().and_then(|m| m.row(i).try_into().ok()).unwrap_or(IDENTITY);
                mul(&world, &bind)
            })
            .collect())
    }

    fn bend(&self, p: &mut Piece, attributes: &Value, bones: &[M4]) -> Res<()> {
        let mut sets = Vec::new();
        for k in 0.. {
            let (Some(j), Some(w)) = (self.accessor(&attributes[format!("JOINTS_{k}")])?, self.accessor(&attributes[format!("WEIGHTS_{k}")])?) else { break };
            sets.push((j, w));
        }
        for i in 0..p.vertices() {
            let (mut m, mut total) = ([0.; 16], 0.);
            for (j, w) in sets.iter().flat_map(|(j, w)| j.row(i).iter().zip(w.row(i))) {
                let Some(b) = bones.get(*j as usize) else { continue };
                (0..16).for_each(|k| m[k] += b[k] * w);
                total += w;
            }
            if total == 0. {
                continue;
            }
            let m = m.map(|x| x / total);
            let q = f32s(apply(&m, at(&p.pos, i)));
            p.pos[i * 3..][..3].copy_from_slice(&q);
            if !p.nrm.is_empty() {
                let n = f32s(turn(&m, at(&p.nrm, i)));
                p.nrm[i * 3..][..3].copy_from_slice(&n);
            }
        }
        Ok(())
    }

    fn primitive(&self, p: &Value, weights: &[f64]) -> Res<Option<Piece>> {
        let mode = p["mode"].as_u64().unwrap_or(mode::TRIANGLES);
        if !(mode::TRIANGLES..=mode::FAN).contains(&mode) {
            return Ok(None);
        }
        let packed = &p["extensions"]["KHR_draco_mesh_compression"];
        let draco = packed.is_object().then(|| self.draco(packed)).transpose()?;
        let attributes = &p["attributes"];
        let get = |k: &str| -> Res<Option<Rows>> {
            let from = |mesh: &draco_core::Mesh| {
                let a = mesh.attribute_by_unique_id(packed["attributes"][k].as_u64()? as u32)?;
                let accessor = &self.json["accessors"][int(attributes, k)?];
                let n = a.num_components() as usize;
                let by = if accessor["normalized"].as_bool() == Some(true) { full(accessor["componentType"].as_u64()?) } else { 1. };
                Some(Rows { n, data: a.read_f32s(mesh.num_points(), n).into_iter().map(|x| x as f64 / by).collect() })
            };
            match draco.as_ref().and_then(from) {
                Some(r) => Ok(Some(r)),
                None => self.accessor(&attributes[k]),
            }
        };
        let Some(mut pos) = get("POSITION")?.filter(|r| r.n == 3) else { return Ok(None) };
        let mut nrm = get("NORMAL")?.filter(|r| r.n == 3);
        for (t, &w) in list(&p["targets"]).iter().zip(weights).filter(|(_, w)| **w != 0.) {
            for (k, base) in [("POSITION", Some(&mut pos)), ("NORMAL", nrm.as_mut())] {
                if let (Some(base), Some(by)) = (base, self.accessor(&t[k])?) {
                    base.data.iter_mut().zip(&by.data).for_each(|(x, d)| *x += d * w);
                }
            }
        }
        let count = pos.data.len() / 3;
        let index: Vec<u32> = match &draco {
            Some(d) => d.faces().iter().flat_map(|f| f.map(|p| p.0)).collect(),
            None => match self.accessor(&p["indices"])? {
                Some(i) => i.data.iter().map(|&x| x as u32).collect(),
                None => parse::iota(count),
            },
        };
        let index = match mode {
            mode::STRIP => (2..index.len()).flat_map(|i| if i % 2 == 0 { [index[i - 2], index[i - 1], index[i]] } else { [index[i - 1], index[i - 2], index[i]] }).collect(),
            mode::FAN => (2..index.len()).flat_map(|i| [index[0], index[i - 1], index[i]]).collect(),
            _ => index,
        };
        let set = self.uv_set(p);
        let pairs = |r: Rows| r.data.chunks_exact(r.n).map(|t| [t[0] as f32, t[1] as f32]).collect();
        let color = get("COLOR_0")?.filter(|r| r.n >= 3);
        Ok(Some(Piece {
            pos: pos.data.iter().map(|&x| x as f32).collect(),
            nrm: nrm.map_or(vec![], |r| r.data.iter().map(|&x| x as f32).collect()),
            uv: get(&format!("TEXCOORD_{set}"))?.filter(|r| r.n == 2).map_or(vec![], pairs),
            color: color.map_or(vec![], |r| r.data.chunks_exact(r.n).map(|c| [c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.)].map(|x| x as f32)).collect()),
            index,
            material: int(p, "material").and_then(|m| self.materials.get(m)).copied().unwrap_or(self.plain),
        }))
    }

    /// The texture coordinates that the colours of a primitive use.
    fn uv_set(&self, p: &Value) -> usize {
        let m = &self.json["materials"][int(p, "material").unwrap_or(usize::MAX)];
        let t = &m["pbrMetallicRoughness"]["baseColorTexture"];
        let moved = int(&t["extensions"]["KHR_texture_transform"], "texCoord");
        moved.or(int(t, "texCoord")).unwrap_or(0)
    }

    fn draco(&self, packed: &Value) -> Res<draco_core::Mesh> {
        let b = int(packed, "bufferView").and_then(|v| self.view(v)).ok_or_else(|| damaged("packed data is missing"))?;
        draco_core::MeshDecoder::new().decode_bytes(b, draco_core::DecodeLimits::default()).map_err(|_| damaged("packed data cannot be read"))
    }
}

/// `count` rows of `n` numbers.
fn numbers(b: &[u8], from: usize, stride: usize, n: usize, count: usize, kind: u64) -> Option<Vec<f64>> {
    let size = component_size(kind);
    let end = from.checked_add(count.saturating_sub(1).checked_mul(stride)?)?.checked_add(n * size)?;
    if count > 0 && end > b.len() {
        return None;
    }
    let v = Bytes(b);
    let one = |i: usize| match kind {
        component::I8 => v.u8(i) as i8 as f64,
        component::U8 => v.u8(i) as f64,
        component::I16 => v.u16(i) as i16 as f64,
        component::U16 => v.u16(i) as f64,
        component::U32 => v.u32(i) as f64,
        _ => v.f32(i) as f64,
    };
    Some((0..count).flat_map(|r| (0..n).map(move |k| from + r * stride + k * size)).map(one).collect())
}

fn meshopt_unpack(b: &[u8], stride: usize, count: usize, mode: &str, filter: &str) -> Option<Vec<u8>> {
    /// Vertex sizes that the format allows.
    const STRIDES: std::ops::RangeInclusive<usize> = 1..=256;
    /// No list of a real file is longer than this many times its packed size.
    const MOST: usize = 1 << 31;
    if !STRIDES.contains(&stride) || count.checked_mul(stride)? > MOST {
        return None;
    }
    let mut out = vec![0u8; count * stride];
    use meshopt::ffi;
    // SAFETY: `out` holds `count` rows of `stride` bytes, and the decoders check the packed data themselves.
    let done = unsafe {
        let to = out.as_mut_ptr().cast();
        match mode {
            "ATTRIBUTES" if stride.is_multiple_of(4) => ffi::meshopt_decodeVertexBuffer(to, count, stride, b.as_ptr(), b.len()),
            "TRIANGLES" if count.is_multiple_of(3) && matches!(stride, 2 | 4) => ffi::meshopt_decodeIndexBuffer(to, count, stride, b.as_ptr(), b.len()),
            "INDICES" if matches!(stride, 2 | 4) => ffi::meshopt_decodeIndexSequence(to, count, stride, b.as_ptr(), b.len()),
            _ => return None,
        }
    };
    if done != 0 {
        return None;
    }
    // SAFETY: each filter is only used with the row sizes that it is made for.
    unsafe {
        let to = out.as_mut_ptr().cast();
        match (filter, stride) {
            ("OCTAHEDRAL", 4 | 8) => ffi::meshopt_decodeFilterOct(to, count, stride),
            ("QUATERNION", 8) => ffi::meshopt_decodeFilterQuat(to, count, stride),
            ("EXPONENTIAL", s) if s % 4 == 0 => ffi::meshopt_decodeFilterExp(to, count, stride),
            ("COLOR", 4 | 8) => ffi::meshopt_decodeFilterColor(to, count, stride),
            ("NONE", _) => {}
            _ => return None,
        }
    }
    Some(out)
}
