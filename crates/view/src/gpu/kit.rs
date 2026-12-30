//! Shaders and pipelines. Making them takes a moment, so it happens once, on a background thread.

use super::uniform::{DrawU, FinishU, FrameU, WhereU};
use rune_gpu as wgpu;
use std::mem::size_of;
use std::num::NonZeroU64;
use wgpu::TextureFormat as Format;

pub const COLOR: Format = Format::Rgba16Float;
/// Averages many pictures without losing the darkest shades.
pub const EXACT: Format = Format::Rgba32Float;
pub const DEPTH: Format = Format::Depth32Float;
pub const DEPTH_COPY: Format = Format::R32Float;
pub const SCREEN: Format = Format::Rgba8Unorm;
pub const CORNERS: Format = Format::R8Unorm;

const COMMON: &str = include_str!("../shader/common.wgsl");

/// Everything that is made once for a graphics card and a number of samples per pixel.
pub struct Kit {
    pub samples: u32,
    pub frame_layout: wgpu::BindGroupLayout,
    pub draw_layout: wgpu::BindGroupLayout,
    pub rich_layout: wgpu::BindGroupLayout,
    pub line_layout: wgpu::BindGroupLayout,
    pub finish_layout: wgpu::BindGroupLayout,
    pub resolve_layout: wgpu::BindGroupLayout,
    pub blit_layout: wgpu::BindGroupLayout,
    pub body: Solid,
    pub changed: Solid,
    pub rich: Solid,
    pub body_shadow: wgpu::RenderPipeline,
    pub changed_shadow: wgpu::RenderPipeline,
    pub grid: wgpu::RenderPipeline,
    pub ground: wgpu::RenderPipeline,
    pub outline: wgpu::RenderPipeline,
    pub edges: wgpu::RenderPipeline,
    pub travel: wgpu::RenderPipeline,
    pub points: wgpu::RenderPipeline,
    pub resolve: wgpu::RenderPipeline,
    pub corners: wgpu::RenderPipeline,
    pub average: wgpu::RenderPipeline,
    pub average_exact: wgpu::RenderPipeline,
    pub screen: wgpu::RenderPipeline,
    blit_shader: wgpu::ShaderModule,
    pub smooth: wgpu::Sampler,
    pub compare: wgpu::Sampler,
    pub room: super::room::RoomKit,
}

/// The ways to draw one kind of surface.
pub struct Solid {
    pub solid: wgpu::RenderPipeline,
    /// A little further away than it is.
    pub back: wgpu::RenderPipeline,
    /// Lets what is behind it through.
    pub clear: wgpu::RenderPipeline,
}

/// The number of samples per pixel this graphics card can do, up to `wanted`. All can do 4.
pub fn most_samples(adapter: Option<&wgpu::Adapter>, wanted: u32) -> u32 {
    const EVERYWHERE: u32 = 4;
    let more = |a: &wgpu::Adapter| [COLOR, DEPTH].iter().all(|f| a.get_texture_format_features(*f).flags.sample_count_supported(wanted));
    match wanted {
        0 | 1 => 1,
        2..=EVERYWHERE => EVERYWHERE,
        _ if adapter.is_some_and(more) => wanted,
        _ => EVERYWHERE,
    }
}

pub fn shader(device: &wgpu::Device, label: &str, parts: &[&str]) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(parts.concat().into()) })
}

pub fn layout(device: &wgpu::Device, label: &str, types: &[wgpu::BindingType]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> =
        types.iter().enumerate().map(|(i, ty)| wgpu::BindGroupLayoutEntry { binding: i as u32, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: *ty, count: None }).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}
pub fn uniform<T>(moves: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: moves, min_binding_size: NonZeroU64::new(size_of::<T>() as u64) }
}
pub fn texture(filterable: bool, dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: dimension, multisampled: false }
}
const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
fn depth(multisampled: bool) -> wgpu::BindingType {
    wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled }
}

/// What one pipeline is made of, where it differs from others.
pub struct Recipe<'a> {
    pub label: &'a str,
    pub layouts: &'a [&'a wgpu::BindGroupLayout],
    pub shader: &'a wgpu::ShaderModule,
    pub vs: &'a str,
    pub fs: Option<(&'a str, Format, Option<wgpu::BlendState>)>,
    pub buffers: &'a [wgpu::VertexBufferLayout<'a>],
    pub depth: Option<wgpu::DepthStencilState>,
    pub samples: u32,
    pub strip: bool,
}

impl Recipe<'_> {
    pub fn make(&self, device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> wgpu::RenderPipeline {
        let groups: Vec<_> = self.layouts.iter().map(|l| Some(*l)).collect();
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(self.label), bind_group_layouts: &groups, immediate_size: 0 });
        let buffers: Vec<_> = self.buffers.iter().cloned().map(Some).collect();
        let target = self.fs.map(|(_, format, blend)| [Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })]);
        let topology = if self.strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(self.label),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: self.shader, entry_point: Some(self.vs), compilation_options: Default::default(), buffers: &buffers },
            fragment: self.fs.zip(target.as_ref()).map(|((entry, ..), t)| wgpu::FragmentState {
                module: self.shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: t,
            }),
            primitive: wgpu::PrimitiveState { topology, ..Default::default() },
            depth_stencil: self.depth.clone(),
            multisample: wgpu::MultisampleState { count: self.samples, ..Default::default() },
            multiview_mask: None,
            cache,
        })
    }
}

/// How much further away surfaces count than they are, so that lines on them stay in front.
const NEAR_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState { constant: 1, slope_scale: 0.6, clamp: 0. };
const BACK_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState { constant: 4, slope_scale: 1.6, clamp: 0. };
const NO_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState { constant: 0, slope_scale: 0., clamp: 0. };

fn depth_state(write: bool, bias: wgpu::DepthBiasState) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias }
}

const fn attribute(at: u32, offset: u64, format: wgpu::VertexFormat) -> wgpu::VertexAttribute {
    wgpu::VertexAttribute { format, offset, shader_location: at }
}
const fn buffer(stride: u64, step_mode: wgpu::VertexStepMode, attributes: &[wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'_> {
    wgpu::VertexBufferLayout { array_stride: stride, step_mode, attributes }
}

impl Kit {
    pub fn new(device: &wgpu::Device, samples: u32, cache: Option<&wgpu::PipelineCache>) -> Kit {
        use wgpu::TextureViewDimension::{Cube, D2};
        use wgpu::VertexFormat::{Float32, Float32x2, Float32x3, Float32x4, Snorm16x4};
        use wgpu::VertexStepMode::{Instance, Vertex};
        let frame_layout = layout(
            device,
            "surfaces",
            &[uniform::<FrameU>(true), texture(true, Cube), texture(true, Cube), SAMPLER, depth(false), wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)],
        );
        let draw_layout = layout(device, "draw", &[uniform::<DrawU>(true)]);
        let rich_layout = layout(device, "materials", &[[texture(true, D2), SAMPLER]; 5].concat());
        let line_layout = layout(device, "lines", &[uniform::<FrameU>(true), texture(false, D2)]);
        let finish_layout = layout(device, "finish", &[&[uniform::<FinishU>(true)][..], &[texture(false, D2); 4]].concat());
        let resolve_layout = layout(device, "resolve", &[depth(samples > 1)]);
        let blit_layout = layout(device, "blit", &[uniform::<WhereU>(true), texture(false, D2)]);

        let surface = shader(device, "surface", &[COMMON, include_str!("../shader/surface.wgsl")]);
        let line = shader(device, "lines", &[COMMON, include_str!("../shader/lines.wgsl")]);
        // It shares a few functions, but not what they read.
        let helpers = &COMMON[COMMON.find("fn to_srgb").expect("it is there")..];
        let finish = shader(device, "finish", &[helpers, include_str!("../shader/finish.wgsl")]);
        let resolve = shader(device, "resolve", &[if samples > 1 { include_str!("../shader/resolve.wgsl") } else { include_str!("../shader/resolve_one.wgsl") }]);
        let blit_shader = shader(device, "blit", &[include_str!("../shader/blit.wgsl")]);

        let (p, n, f) = ([attribute(0, 0, Float32x3)], [attribute(1, 0, Snorm16x4)], [attribute(2, 0, Snorm16x4)]);
        let (n3, f3, dev, to) = ([attribute(1, 0, Float32x3)], [attribute(2, 0, Float32x3)], [attribute(3, 0, Float32)], [attribute(4, 0, Float32x3)]);
        let (uv, color) = ([attribute(5, 0, Float32x2)], [attribute(6, 0, Float32x4)]);
        let body_buffers = [buffer(12, Vertex, &p), buffer(8, Vertex, &n), buffer(8, Vertex, &f)];
        let changed_buffers = [buffer(12, Vertex, &p), buffer(12, Vertex, &n3), buffer(12, Vertex, &f3), buffer(4, Vertex, &dev), buffer(12, Vertex, &to)];
        let rich_buffers = [buffer(12, Vertex, &p), buffer(8, Vertex, &n), buffer(8, Vertex, &uv), buffer(16, Vertex, &color)];

        let over = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent::OVER,
        };
        let layouts = [&frame_layout, &draw_layout];
        let rich_layouts = [&frame_layout, &draw_layout, &rich_layout];
        let make = |label, layouts, vs, fs, buffers, blend, state| {
            Recipe { label, layouts, shader: &surface, vs, fs: Some((fs, COLOR, blend)), buffers, depth: Some(state), samples, strip: false }.make(device, cache)
        };
        let solid = |label, layouts, vs, fs, buffers| Solid {
            solid: make(label, layouts, vs, fs, buffers, None, depth_state(true, NEAR_BIAS)),
            back: make(label, layouts, vs, fs, buffers, None, depth_state(true, BACK_BIAS)),
            clear: make(label, layouts, vs, fs, buffers, Some(over), depth_state(false, NEAR_BIAS)),
        };
        let shadow = |vs, buffers| {
            Recipe { label: "shadow", layouts: &layouts, shader: &surface, vs, fs: None, buffers, depth: Some(depth_state(true, NO_BIAS)), samples: 1, strip: false }
                .make(device, cache)
        };
        let floor = |vs, fs| {
            let depth = Some(depth_state(false, NO_BIAS));
            Recipe { label: "floor", layouts: &layouts, shader: &surface, vs, fs: Some((fs, COLOR, Some(over))), buffers: &[], depth, samples, strip: true }.make(device, cache)
        };

        // Where two lines cross or join, the stronger one counts, so joints get no dark dots.
        let strongest = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Max };
        let strongest = wgpu::BlendState { color: strongest, alpha: strongest };
        let line_layouts = [&line_layout, &draw_layout];
        let lines = |vs, fs, buffers, blend| {
            Recipe { label: "lines", layouts: &line_layouts, shader: &line, vs, fs: Some((fs, SCREEN, Some(blend))), buffers, depth: None, samples: 1, strip: true }
                .make(device, cache)
        };
        let ends = [attribute(0, 0, Float32x3), attribute(1, 12, Float32x3)];
        let ends_to = [attribute(2, 0, Float32x3), attribute(3, 12, Float32x3)];
        let (value4, to1, value2, moved) = ([attribute(4, 0, Float32)], [attribute(1, 0, Float32x3)], [attribute(2, 0, Float32)], [attribute(3, 0, Float32)]);
        let place_buffers = [buffer(12, Instance, &p), buffer(12, Instance, &to1), buffer(4, Instance, &value2), buffer(4, Instance, &moved)];

        let step = |fs, format| {
            Recipe { label: fs, layouts: &[&finish_layout], shader: &finish, vs: "vs", fs: Some((fs, format, None)), buffers: &[], depth: None, samples: 1, strip: false }
                .make(device, cache)
        };
        let linear = wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        };
        let smooth = device.create_sampler(&linear);
        let resolve = || {
            let fs = Some(("fs", DEPTH_COPY, None));
            Recipe { label: "resolve", layouts: &[&resolve_layout], shader: &resolve, vs: "vs", fs, buffers: &[], depth: None, samples: 1, strip: false }.make(device, cache)
        };

        let outline_buffers = [buffer(24, Instance, &ends)];
        let edge_buffers = [buffer(24, Instance, &ends), buffer(24, Instance, &ends_to), buffer(4, Instance, &value4)];

        // The first picture waits for all of these, so they are made at the same time.
        std::thread::scope(|s| {
            let body = s.spawn(|| solid("body", &layouts, "vs_body", "fs_body", &body_buffers));
            let changed = s.spawn(|| solid("changed", &layouts, "vs_changed", "fs_changed", &changed_buffers));
            let rich = s.spawn(|| solid("materials", &rich_layouts, "vs_rich", "fs_rich", &rich_buffers));
            let shadows = s.spawn(|| (shadow("vs_body_shadow", &body_buffers[..1]), shadow("vs_changed_shadow", &changed_buffers)));
            let floors = s.spawn(|| (floor("vs_grid", "fs_grid"), floor("vs_ground", "fs_ground")));
            let outline = s.spawn(|| lines("vs_outline", "fs_outline", &outline_buffers, strongest));
            let edges = s.spawn(|| lines("vs_changed", "fs_changed", &edge_buffers, strongest));
            let markers = s.spawn(|| {
                let points = lines("vs_point", "fs_point", &place_buffers, wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                (lines("vs_travel", "fs_travel", &place_buffers[..3], strongest), points)
            });
            let corners = s.spawn(|| step("fs_corners", CORNERS));
            let averages = s.spawn(|| (step("fs_average", COLOR), step("fs_average", EXACT)));
            let screen = s.spawn(|| (step("fs_screen", SCREEN), resolve()));
            let room = super::room::RoomKit::new(device, &smooth, cache);

            const MADE: &str = "the shaders are right";
            let (body_shadow, changed_shadow) = shadows.join().expect(MADE);
            let (grid, ground) = floors.join().expect(MADE);
            let (travel, points) = markers.join().expect(MADE);
            let (average, average_exact) = averages.join().expect(MADE);
            let (screen, resolve) = screen.join().expect(MADE);
            Kit {
                samples,
                body: body.join().expect(MADE),
                changed: changed.join().expect(MADE),
                rich: rich.join().expect(MADE),
                body_shadow,
                changed_shadow,
                grid,
                ground,
                outline: outline.join().expect(MADE),
                edges: edges.join().expect(MADE),
                travel,
                points,
                resolve,
                corners: corners.join().expect(MADE),
                average,
                average_exact,
                screen,
                compare: device.create_sampler(&wgpu::SamplerDescriptor { compare: Some(wgpu::CompareFunction::LessEqual), ..linear.clone() }),
                room,
                smooth: smooth.clone(),
                blit_shader,
                frame_layout: frame_layout.clone(),
                draw_layout: draw_layout.clone(),
                rich_layout: rich_layout.clone(),
                line_layout: line_layout.clone(),
                finish_layout: finish_layout.clone(),
                resolve_layout: resolve_layout.clone(),
                blit_layout,
            }
        })
    }

    /// Puts a picture into a pass of the window, whose format only the window knows.
    pub fn blit(&self, device: &wgpu::Device, format: Format) -> wgpu::RenderPipeline {
        let fs = Some(("fs", format, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)));
        Recipe { label: "blit", layouts: &[&self.blit_layout], shader: &self.blit_shader, vs: "vs", fs, buffers: &[], depth: None, samples: 1, strip: true }.make(device, None)
    }
}
