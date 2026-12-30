//! The rooms that light the model, as blurred pictures for every roughness.

use super::kit::{COLOR, Recipe, layout, shader, texture, uniform};
use super::uniform::{Arena, V4};
use crate::look::{Room, color};
use bytemuck::{Pod, Zeroable};
use rune_gpu as wgpu;
use wgpu::TextureViewDimension::{Cube, D2};

/// Sizes of the sides of the cubes. The mirror picture halves for each step of roughness.
const SHARP: u32 = 256;
const SHARP_MIPS: u32 = 9;
const MIRROR: u32 = 128;
const MIRROR_MIPS: u32 = 6;
const SOFT: u32 = 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct PanelU {
    at: V4,
    size: V4,
    light: V4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RoomU {
    top: V4,
    middle: V4,
    low: V4,
    panels: [PanelU; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StepU {
    right: V4,
    up: V4,
    out: V4,
    look: V4,
}

/// Right, up and outwards of the six sides of a cube, as graphics cards order them.
const SIDES: [[[f32; 3]; 3]; 6] = [
    [[0., 0., -1.], [0., -1., 0.], [1., 0., 0.]],
    [[0., 0., 1.], [0., -1., 0.], [-1., 0., 0.]],
    [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
    [[1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
    [[1., 0., 0.], [0., -1., 0.], [0., 0., 1.]],
    [[-1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
];

fn describe(kind: Room) -> RoomU {
    let ([top, middle, low], k) = match kind {
        Room::Studio => (["#aab4c4", "#5b636f", "#2a2d33"], 0.8),
        Room::Soft => (["#ffffff", "#d5dae2", "#9aa0a8"], 0.95),
        Room::Contrast => (["#20242b", "#0d0f12", "#050506"], 0.7),
        Room::Daylight => (["#5d95e8", "#dfe9f5", "#6f685c"], 1.25),
    };
    let panel = |at: [f32; 3], w: f32, h: f32, power: f32, c: &str| {
        let c = color(c);
        PanelU { at: [at[0], at[1], at[2], 0.], size: [w, h, 0., 0.], light: [c[0] * power, c[1] * power, c[2] * power, 1.] }
    };
    const W: &str = "#ffffff";
    let list = match kind {
        Room::Studio => vec![
            panel([-8., 9., 6.], 9., 6., 9., W),
            panel([10., 4., 4.], 3., 9., 5., "#dbe7ff"),
            panel([0., 5., -11.], 12., 3., 4., "#fff1dd"),
            panel([0., 12., 0.], 6., 6., 5., W),
        ],
        Room::Soft => vec![panel([0., 12., 0.], 16., 16., 2.2, W), panel([-10., 5., 6.], 10., 10., 1.6, W)],
        Room::Contrast => vec![panel([-9., 6., 5.], 1.6, 12., 26., W), panel([10., 3., -3.], 1.4, 12., 20., "#cfe0ff"), panel([0., 11., -4.], 12., 1.2, 14., W)],
        Room::Daylight => vec![panel([-7., 12., 7.], 2.4, 2.4, 60., "#fff0d6")],
    };
    let mut panels = [PanelU::default(); 4];
    panels[..list.len()].copy_from_slice(&list);
    let c = color(top);
    RoomU { top: [c[0], c[1], c[2], k], middle: color(middle), low: color(low), panels }
}

pub struct RoomKit {
    layout: wgpu::BindGroupLayout,
    sharp_layout: wgpu::BindGroupLayout,
    smooth: wgpu::Sampler,
    sharp: wgpu::RenderPipeline,
    half: wgpu::RenderPipeline,
    blurred: wgpu::RenderPipeline,
    /// Stands in where a picture is not known yet.
    nothing: wgpu::TextureView,
}

/// What a room reflects in a mirror of some roughness, and all its light together.
pub struct RoomLight {
    pub mirror: wgpu::TextureView,
    pub soft: wgpu::TextureView,
}

fn cube(device: &wgpu::Device, size: u32, mips: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("room"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 6 },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}
fn view(t: &wgpu::Texture, mips: std::ops::Range<u32>) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(Cube), base_mip_level: mips.start, mip_level_count: Some(mips.len() as u32), ..Default::default() })
}

impl RoomKit {
    pub fn new(device: &wgpu::Device, _: &wgpu::Queue, smooth: &wgpu::Sampler, cache: Option<&wgpu::PipelineCache>) -> Self {
        let own = layout(device, "room", &[uniform::<RoomU>(true), uniform::<StepU>(true)]);
        let sharp_layout = layout(device, "room picture", &[texture(true, Cube), wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)]);
        let shader = shader(device, "room", &[include_str!("../shader/room.wgsl")]);
        let make = |fs, layouts: &[&wgpu::BindGroupLayout]| {
            Recipe { label: fs, layouts, shader: &shader, vs: "vs", fs: Some((fs, COLOR, None)), buffers: &[], depth: None, samples: 1, strip: false }.make(device, cache)
        };
        RoomKit {
            sharp: make("fs_sharp", &[&own]),
            half: make("fs_half", &[&own, &sharp_layout]),
            blurred: make("fs_blurred", &[&own, &sharp_layout]),
            layout: own,
            sharp_layout,
            smooth: smooth.clone(),
            nothing: view(&cube(device, 1, 1), 0..1),
        }
    }

    pub fn light(&self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, kind: Room) -> RoomLight {
        let mut arena = Arena::default();
        let room = arena.add(&describe(kind));
        let (sharp, mirror, soft) = (cube(device, SHARP, SHARP_MIPS), cube(device, MIRROR, MIRROR_MIPS), cube(device, SOFT, 1));
        // The picture to make, its size and roughness, and the picture it is made of.
        type Part<'a> = (&'a wgpu::Texture, u32, u32, [f32; 2], Option<std::ops::Range<u32>>, &'a wgpu::RenderPipeline);
        let parts: Vec<Part> = std::iter::once((&sharp, 0, SHARP, [0.; 2], None, &self.sharp))
            .chain((1..SHARP_MIPS).map(|m| (&sharp, m, SHARP >> m, [0.; 2], Some(m - 1..m), &self.half)))
            .chain((0..MIRROR_MIPS).map(|m| {
                let rough = (m as f32 / (MIRROR_MIPS - 1) as f32).max(0.045);
                (&mirror, m, MIRROR >> m, [rough, 0.], Some(0..SHARP_MIPS), &self.blurred)
            }))
            .chain([(&soft, 0, SOFT, [1., 1.], Some(0..SHARP_MIPS), &self.blurred)])
            .collect();
        let steps: Vec<u32> = parts
            .iter()
            .flat_map(|&(_, _, size, [rough, soft], ..)| {
                SIDES.map(|[r, u, o]| StepU {
                    right: [r[0], r[1], r[2], 0.],
                    up: [u[0], u[1], u[2], 0.],
                    out: [o[0], o[1], o[2], 0.],
                    look: [rough, size as f32, soft, SHARP as f32],
                })
            })
            .map(|s| arena.add(&s))
            .collect();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("room"),
            size: arena.bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, &arena.bytes);
        fn slice<T>(buffer: &wgpu::Buffer) -> wgpu::BindingResource<'_> {
            wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size: std::num::NonZeroU64::new(size_of::<T>() as u64) })
        }
        let own = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("room"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: slice::<RoomU>(&buffer) }, wgpu::BindGroupEntry { binding: 1, resource: slice::<StepU>(&buffer) }],
        });
        for (i, (to, mip, _, _, from, pipeline)) in parts.iter().enumerate() {
            let from = from.as_ref().map(|mips| view(&sharp, mips.clone()));
            let sharp = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("room picture"),
                layout: &self.sharp_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(from.as_ref().unwrap_or(&self.nothing)) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                ],
            });
            for side in 0..6 {
                let side_view = to.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(D2),
                    base_mip_level: *mip,
                    mip_level_count: Some(1),
                    base_array_layer: side,
                    array_layer_count: Some(1),
                    ..Default::default()
                });
                let mut pass = super::stage::pass(encoder, "room", Some((&side_view, super::stage::NONE)), None);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &own, &[room, steps[i * 6 + side as usize]]);
                if from.is_some() {
                    pass.set_bind_group(1, &sharp, &[]);
                }
                pass.draw(0..3, 0..1);
            }
        }
        RoomLight { mirror: view(&mirror, 0..MIRROR_MIPS), soft: view(&soft, 0..1) }
    }
}
