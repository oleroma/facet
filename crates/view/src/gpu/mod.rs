//! Draws the view on the graphics card.

mod blit;
mod kit;
mod model;
mod room;
mod shaders;
mod stage;
mod uniform;

pub use blit::{Blit, Spot};
pub use kit::{Kit, most_samples};
pub use shaders::{keep_shaders, save_shaders};
pub use stage::{Picture, SAVED_SAMPLES, Shot, Stage};

use rune_gpu as wgpu;

/// The pixels of a finished picture, as red, green, blue and alpha. Waits for the graphics card.
pub fn read_pixels(device: &wgpu::Device, queue: &wgpu::Queue, t: &wgpu::Texture) -> Option<Vec<u8>> {
    let (w, h) = (t.width(), t.height());
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) };
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(t.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, t.size());
    let sent = queue.submit([encoder.finish()]);
    let (tell, done) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        // Whoever waited may have given up.
        let _ = tell.send(r.is_ok());
    });
    device.poll(wgpu::PollType::Wait { submission_index: Some(sent), timeout: None }).ok()?;
    if !done.recv().ok()? {
        return None;
    }
    let data = buffer.slice(..).get_mapped_range().ok()?;
    Some(data.chunks_exact(row as usize).flat_map(|r| &r[..w as usize * 4]).copied().collect())
}
