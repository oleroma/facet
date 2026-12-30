//! Models and comparisons in the memory of the graphics card.

use super::kit::Kit;
use super::uniform::{DrawU, flag};
use crate::viewer::Shape;
use bytemuck::{Pod, Zeroable};
use facet_engine::diff::Side;
use facet_engine::scene::{Alpha, Image, Map, Material, Scene, WHITE};
use rune_gpu as wgpu;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

pub fn upload<T: Pod>(device: &wgpu::Device, data: &[T], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let bytes: &[u8] = bytemuck::cast_slice(data);
    // An empty buffer cannot be bound.
    let size = bytes.len().max(4).next_multiple_of(4);
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: size as u64, usage, mapped_at_creation: true });
    b.slice(..).get_mapped_range_mut().expect("the buffer starts out mapped").slice(..bytes.len()).copy_from_slice(bytes);
    b.unmap();
    b
}
pub fn vertices<T: Pod>(device: &wgpu::Device, data: &[T]) -> wgpu::Buffer {
    upload(device, data, wgpu::BufferUsages::VERTEX)
}

pub struct Body {
    pub pos: wgpu::Buffer,
    pub nrm: wgpu::Buffer,
    pub face: wgpu::Buffer,
    pub corners: u32,
    pub outline: wgpu::Buffer,
    pub outlines: u32,
    /// The materials of its file, once they are asked for.
    pub rich: Option<Rich>,
}

impl Body {
    pub fn new(device: &wgpu::Device, s: &Shape) -> Self {
        Body {
            pos: vertices(device, s.soup()),
            nrm: vertices(device, s.normals()),
            face: vertices(device, s.facets()),
            corners: (s.soup().len() / 3) as u32,
            outline: vertices(device, s.edges()),
            outlines: (s.edges().len() / 6) as u32,
            rich: None,
        }
    }
}

pub struct Rich {
    pub uv: wgpu::Buffer,
    pub color: wgpu::Buffer,
    pub groups: Vec<(Range<u32>, usize)>,
    pub stuffs: Vec<Stuff>,
}
pub struct Stuff {
    pub draw: DrawU,
    pub maps: wgpu::BindGroup,
    pub clear: bool,
}

impl Rich {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, kit: &Kit, scene: &Scene, index: &[u32]) -> Self {
        // The other buffers have every corner of every triangle, and the file one for every vertex.
        fn corners<T: Copy + Pod>(list: &[T], index: &[u32], or: T) -> Vec<T> {
            index.iter().map(|&i| list.get(i as usize).copied().unwrap_or(or)).collect()
        }
        let mut shelf = Shelf { device, queue, kit, pictures: HashMap::new(), white: None };
        Rich {
            uv: vertices(device, &corners(&scene.uv, index, [0.; 2])),
            color: vertices(device, &corners(&scene.color, index, WHITE)),
            groups: scene.groups.iter().map(|g| (g.start as u32..(g.start + g.count) as u32, g.material)).collect(),
            stuffs: scene.materials.iter().map(|m| shelf.stuff(m)).collect(),
        }
    }
}

/// Pictures by where they are in memory and whether they hold colors, so that shared ones are sent once.
struct Shelf<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    kit: &'a Kit,
    pictures: HashMap<(usize, bool), wgpu::TextureView>,
    white: Option<wgpu::TextureView>,
}

/// Every graphics card takes pictures of this size.
const MOST_PIXELS: u32 = 8192;

impl Shelf<'_> {
    fn picture(&mut self, image: Option<&Arc<Image>>, colors: bool) -> wgpu::TextureView {
        let (device, queue) = (self.device, self.queue);
        let Some(image) = image.filter(|i| i.width > 0 && i.height > 0 && i.width <= MOST_PIXELS && i.height <= MOST_PIXELS) else {
            return self.white.get_or_insert_with(|| send(device, queue, 1, 1, &[255; 4], false)).clone();
        };
        self.pictures.entry((Arc::as_ptr(image) as usize, colors)).or_insert_with(|| send(device, queue, image.width, image.height, &image.rgba, colors)).clone()
    }

    fn sampler(&self, m: Option<&Map>) -> wgpu::Sampler {
        let mode = |i: usize| if m.is_none_or(|m| m.repeat[i]) { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
        self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: mode(0),
            address_mode_v: mode(1),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        })
    }

    fn stuff(&mut self, m: &Material) -> Stuff {
        let maps = [(&m.map, true), (&m.normal, false), (&m.rough_metal, false), (&m.glow, true), (&m.shade, false)];
        let pictures = maps.map(|(map, colors)| self.picture(map.as_ref().map(|m| &m.image), colors));
        let samplers = maps.map(|(map, _)| self.sampler(map.as_ref()));
        let entries: Vec<_> = pictures
            .iter()
            .zip(&samplers)
            .flat_map(|(p, s)| [wgpu::BindingResource::TextureView(p), wgpu::BindingResource::Sampler(s)])
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource })
            .collect();
        let mut draw = DrawU::zeroed();
        draw.color = m.color;
        draw.surface = [m.roughness, m.metalness, m.normal_strength, if let Alpha::Cut(at) = m.alpha { at } else { 0. }];
        draw.glow = [m.emissive[0], m.emissive[1], m.emissive[2], flag(m.unlit)];
        let has = maps.map(|(map, _)| flag(map.is_some()));
        draw.has = [has[0], has[1], has[2], has[3]];
        draw.more[0] = has[4];
        for (i, (map, _)) in maps.iter().enumerate() {
            let p = map.as_ref().map_or(Map::STRAIGHT, |m| m.place);
            draw.place[i * 2] = [p[0], p[1], p[2], 0.];
            draw.place[i * 2 + 1] = [p[3], p[4], p[5], 0.];
        }
        let clear = matches!(m.alpha, Alpha::Blend);
        if !clear {
            draw.color[3] = if matches!(m.alpha, Alpha::Solid) { 1. } else { m.color[3] };
        }
        Stuff { draw, maps: self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("material"), layout: &self.kit.rich_layout, entries: &entries }), clear }
    }
}

/// Sends a picture with all its smaller copies.
fn send(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8], colors: bool) -> wgpu::TextureView {
    let mips = w.max(h).ilog2() + 1;
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("picture"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if colors { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let (mut w, mut h, mut data) = (w, h, std::borrow::Cow::Borrowed(rgba));
    for mip in 0..mips {
        if mip > 0 {
            data = halved(w, h, &data).into();
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
        }
        let to = wgpu::TexelCopyTextureInfo { mip_level: mip, ..t.as_image_copy() };
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) };
        queue.write_texture(to, &data, layout, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
    }
    t.create_view(&Default::default())
}

fn halved(w: u32, h: u32, from: &[u8]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let rows = [y * 2, (y * 2 + 1).min(h - 1)];
        for x in 0..nw {
            let columns = [x * 2, (x * 2 + 1).min(w - 1)];
            for c in 0..4 {
                let sum: u32 = rows.iter().flat_map(|y| columns.map(|x| from[(y * w + x) * 4 + c] as u32)).sum();
                out.push((sum / 4) as u8);
            }
        }
    }
    out
}

/// One version's side of a comparison.
pub struct Part {
    pub same: wgpu::Buffer,
    pub same_count: u32,
    pub pos: wgpu::Buffer,
    pub nrm: wgpu::Buffer,
    pub face: wgpu::Buffer,
    pub dev: wgpu::Buffer,
    pub to: wgpu::Buffer,
    pub corners: u32,
    /// The real edges come first; the rest lie flat inside a surface.
    pub edges: [wgpu::Buffer; 3],
    pub real: u32,
    pub all: u32,
    pub points: [wgpu::Buffer; 4],
    pub dots: u32,
    pub travel: [wgpu::Buffer; 3],
    pub travels: u32,
    /// Typical distance between changed vertices, or 0 if there are few.
    pub spacing: f64,
}

impl Part {
    pub fn new(device: &wgpu::Device, s: &Side) -> Self {
        let make = |k: &[f32]| vertices(device, k);
        let (seg, seg_to): (&[[f32; 6]], &[[f32; 6]]) = (bytemuck::cast_slice(&s.edges), bytemuck::cast_slice(&s.edge_to));
        let (real, flat): (Vec<usize>, Vec<usize>) = (0..s.edge_val.len()).partition(|&i| s.edge_val[i] >= 0.);
        let order: Vec<usize> = real.iter().chain(&flat).copied().collect();
        let pick = |l: &[[f32; 6]]| vertices(device, &order.iter().map(|&i| l[i]).collect::<Vec<_>>());
        let (points, point_to): (&[[f32; 3]], &[[f32; 3]]) = (bytemuck::cast_slice(&s.points), bytemuck::cast_slice(&s.point_to));
        // Only vertices with a counterpart really went from one place to another.
        let moved: Vec<usize> = (0..s.point_moved.len()).filter(|&i| s.point_moved[i]).collect();
        let pick3 = |l: &[[f32; 3]]| vertices(device, &moved.iter().map(|&i| l[i]).collect::<Vec<_>>());
        let same: Vec<u32> = s.same.iter().flat_map(|f| [f * 3, f * 3 + 1, f * 3 + 2]).collect();
        Part {
            same: upload(device, &same, wgpu::BufferUsages::INDEX),
            same_count: same.len() as u32,
            pos: vertices(device, &s.mesh.pos),
            nrm: vertices(device, &s.mesh.nrm),
            face: vertices(device, &s.mesh.face),
            dev: make(&s.mesh.dev),
            to: vertices(device, &s.mesh.to),
            corners: s.mesh.pos.len() as u32,
            edges: [pick(seg), pick(seg_to), make(&order.iter().map(|&i| s.edge_val[i]).collect::<Vec<_>>())],
            real: real.len() as u32,
            all: order.len() as u32,
            points: [make(&s.points), make(&s.point_to), make(&s.point_val), make(&s.point_moved.iter().map(|&m| flag(m)).collect::<Vec<_>>())],
            dots: s.point_val.len() as u32,
            travel: [pick3(points), pick3(point_to), make(&moved.iter().map(|&i| s.point_val[i]).collect::<Vec<_>>())],
            travels: moved.len() as u32,
            spacing: spacing(s),
        }
    }
}

/// On dense meshes, markers shrink with the room they have, so the surface color stays readable.
fn spacing(s: &Side) -> f64 {
    const FEW: usize = 300;
    const LOOKED_AT: usize = 2000;
    if s.point_val.len() <= FEW || s.edges.is_empty() {
        return 0.;
    }
    let seg: &[[f32; 6]] = bytemuck::cast_slice(&s.edges);
    let mut len: Vec<f32> = seg.iter().step_by((seg.len() / LOOKED_AT).max(1)).map(|e| ((e[0] - e[3]).powi(2) + (e[1] - e[4]).powi(2) + (e[2] - e[5]).powi(2)).sqrt()).collect();
    len.sort_by(f32::total_cmp);
    len[len.len() / 4] as f64
}
