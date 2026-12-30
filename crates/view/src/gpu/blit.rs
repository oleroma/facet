//! Puts the finished picture into the window.

use super::kit::Kit;
use super::uniform::WhereU;
use rune_gpu as wgpu;
use std::collections::HashMap;

pub struct Blit {
    /// By the format of what is drawn into, which only the window knows.
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    place: wgpu::Buffer,
    picture: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

/// Where the picture goes, in pixels.
pub struct Spot {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub window: [f32; 2],
    /// Whether the window takes colors as sRGB numbers.
    pub encoded: bool,
    pub opacity: f32,
}

impl Blit {
    pub fn new(device: &wgpu::Device) -> Self {
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("place"),
            size: size_of::<WhereU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Blit { pipelines: HashMap::new(), place, picture: None }
    }

    /// Takes the picture to draw from now on.
    pub fn show(&mut self, device: &wgpu::Device, kit: &Kit, picture: &wgpu::Texture) {
        if self.picture.as_ref().is_some_and(|(t, _)| t == picture) {
            return;
        }
        let view = picture.create_view(&Default::default());
        let entries = [
            wgpu::BindGroupEntry { binding: 0, resource: self.place.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
        ];
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("picture"), layout: &kit.blit_layout, entries: &entries });
        self.picture = Some((picture.clone(), group));
    }

    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, kit: &Kit, pass: &mut wgpu::RenderPass, format: wgpu::TextureFormat, at: &Spot) {
        let Some((_, group)) = &self.picture else { return };
        let place = WhereU { rect: at.rect, window: at.window, encoded: at.encoded as u32 as f32, opacity: at.opacity };
        queue.write_buffer(&self.place, 0, bytemuck::bytes_of(&place));
        pass.set_pipeline(self.pipelines.entry(format).or_insert_with(|| kit.blit(device, format)));
        pass.set_bind_group(0, group, &[0]);
        pass.draw(0..4, 0..1);
    }
}
