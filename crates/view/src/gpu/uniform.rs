//! The numbers that shaders read. The layout is that of the structs in shader/common.wgsl, finish.wgsl and room.wgsl.

use bytemuck::{Pod, Zeroable};
use facet_engine::vec::M4;

pub type V4 = [f32; 4];
pub type Mat = [f32; 16];

pub fn mat(m: &M4) -> Mat {
    m.map(|x| x as f32)
}
pub fn with(c: [f32; 4], last: f32) -> V4 {
    [c[0], c[1], c[2], last]
}
pub fn flag(b: bool) -> f32 {
    b as u8 as f32
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FrameU {
    pub view: Mat,
    pub world: Mat,
    pub proj: Mat,
    pub unproj: Mat,
    pub to_room: Mat,
    pub to_shadow: Mat,
    pub clip: V4,
    pub add: V4,
    pub del: V4,
    pub moved: V4,
    pub topo: V4,
    pub wire: V4,
    pub cap: V4,
    pub key: V4,
    pub level: V4,
    pub show: V4,
    pub light: V4,
    pub kind: [u32; 4],
    pub screen: V4,
    pub depth_from: V4,
    pub depth_scale: V4,
    pub lens: V4,
    pub grid: V4,
    pub grid_look: V4,
    pub grid_color: V4,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DrawU {
    pub color: V4,
    pub tint: V4,
    pub a: V4,
    pub b: V4,
    pub c: V4,
    pub surface: V4,
    pub glow: V4,
    pub has: V4,
    pub more: V4,
    pub place: [V4; 10],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FinishU {
    pub unproj: Mat,
    pub proj: Mat,
    pub rect: V4,
    pub size: V4,
    pub ao: V4,
    pub blend: V4,
    pub inner: V4,
    pub outer: V4,
    pub lines: V4,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct WhereU {
    pub rect: V4,
    pub window: [f32; 2],
    pub encoded: f32,
    pub opacity: f32,
}

/// Collects everything that one picture needs, for a single buffer.
#[derive(Default)]
pub struct Arena {
    pub bytes: Vec<u8>,
}

impl Arena {
    /// Every graphics card can start reading at multiples of this.
    const STEP: usize = 256;

    /// Returns where it starts.
    pub fn add<T: Pod>(&mut self, v: &T) -> u32 {
        let at = self.bytes.len().next_multiple_of(Self::STEP);
        self.bytes.resize(at, 0);
        self.bytes.extend_from_slice(bytemuck::bytes_of(v));
        at as u32
    }
}
