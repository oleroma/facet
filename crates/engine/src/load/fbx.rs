//! FBX files, read by the ufbx library.

use super::*;
use crate::scene::Material;
use crate::vec::*;
use ufbx::{CoordinateAxes, LoadOpts, MaterialMap, Matrix};

pub fn read(b: &[u8], files: &Files) -> Res<Build> {
    let opts = LoadOpts { target_axes: CoordinateAxes::right_handed_y_up(), evaluate_skinning: true, generate_missing_normals: false, ..LoadOpts::default() };
    let scene = ufbx::load_memory(b, opts).map_err(|e| format!("This FBX file could not be read: {}", e.description))?;
    let mut out = Build::default();
    let plain = out.material(Material::default());
    let known: HashMap<u32, usize> = scene.materials.as_ref().iter().map(|m| (m.element.element_id, out.material(material(m, files)))).collect();
    for node in scene.nodes.as_ref().iter().filter(|n| n.visible) {
        let Some(mesh) = &node.mesh else { continue };
        let m = if mesh.skinned_is_local { matrix(&node.geometry_to_world) } else { IDENTITY };
        for piece in
            pieces(mesh, |slot| node.materials.as_ref().get(slot).or(mesh.materials.as_ref().get(slot)).and_then(|m| known.get(&m.element.element_id)).copied().unwrap_or(plain))
        {
            out.add(&piece, &m);
        }
    }
    Ok(out)
}

fn matrix(m: &Matrix) -> M4 {
    [m.m00, m.m10, m.m20, 0., m.m01, m.m11, m.m21, 0., m.m02, m.m12, m.m22, 0., m.m03, m.m13, m.m23, 1.]
}

fn pieces(mesh: &ufbx::Mesh, material: impl Fn(usize) -> usize) -> Vec<Piece> {
    let mut out = Sorted::default();
    let mut tri = vec![0u32; mesh.max_face_triangles * 3];
    for (f, face) in mesh.faces.iter().enumerate() {
        let n = ufbx::triangulate_face(&mut tri, mesh, *face) as usize;
        let piece = out.of(material(mesh.face_material.get(f).map_or(0, |&m| m as usize)));
        for &c in &tri[..n * 3] {
            let c = c as usize;
            let p = mesh.skinned_position[c];
            piece.corner([p.x, p.y, p.z]);
            if mesh.skinned_normal.exists {
                let n = mesh.skinned_normal[c];
                piece.nrm.extend([n.x as f32, n.y as f32, n.z as f32]);
            }
            if mesh.vertex_uv.exists {
                let t = mesh.vertex_uv[c];
                piece.uv.push([t.x as f32, 1. - t.y as f32]);
            }
            if mesh.vertex_color.exists {
                let c = mesh.vertex_color[c];
                let [r, g, b, _] = from_srgb([c.x as f32, c.y as f32, c.z as f32]);
                piece.color.push([r, g, b, c.w as f32]);
            }
        }
    }
    out.0
}

fn material(m: &ufbx::Material, files: &Files) -> Material {
    let value = |v: &MaterialMap, otherwise: f32| if v.has_value { v.value_vec4.x as f32 } else { otherwise };
    let map = |v: &MaterialMap| {
        let t = v.texture.as_ref().filter(|_| v.texture_enabled)?;
        // Layers and other mixes show their first picture.
        let t = t.file_textures.as_ref().first().map_or(&**t, |f| f);
        let content = t.content.as_ref();
        let name = if t.relative_filename.is_empty() { &*t.filename } else { &*t.relative_filename };
        let read = || if content.is_empty() { files.companion(name) } else { Some(content.to_vec()) };
        Some(Map::new(files.image_from(&format!("{} {name}", t.element.element_id), read)?))
    };
    let base = &m.pbr.base_color;
    let factor = value(&m.pbr.base_factor, 1.);
    let c = base.value_vec4;
    let color = if base.has_value { from_srgb([c.x as f32, c.y as f32, c.z as f32]) } else { PLAIN };
    let glow = m.pbr.emission_color.value_vec4;
    let strength = value(&m.pbr.emission_factor, 1.);
    let [er, eg, eb, _] = from_srgb([glow.x as f32, glow.y as f32, glow.z as f32]);
    let mut out = Material {
        color: [color[0] * factor, color[1] * factor, color[2] * factor, 1.],
        roughness: value(&m.pbr.roughness, 0.7),
        metalness: value(&m.pbr.metalness, 0.),
        emissive: if m.pbr.emission_color.has_value { [er * strength, eg * strength, eb * strength] } else { [0.; 3] },
        normal: map(&m.pbr.normal_map),
        glow: map(&m.pbr.emission_color),
        ..Material::named(&*m.element.name)
    };
    if out.glow.is_some() {
        out.emissive = [strength; 3];
    }
    out.textured(map(base)).faded(value(&m.pbr.opacity, 1.))
}
