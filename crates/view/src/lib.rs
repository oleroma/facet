//! The 3D view: the camera, the ways to compare two versions, and drawing them on the graphics card.

pub mod camera;
pub mod gpu;
pub mod look;
pub mod pad;
pub mod painter;
pub mod viewer;

pub use look::{Look, Mode, Quality, Shade};
pub use viewer::{Entry, Shape, Viewer};
