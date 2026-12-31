//! Everything that can be chosen about how the view looks.

use crate::camera::TurnKey;
use facet_engine::scene::{Rgba, from_hex};
use serde::{Deserialize, Serialize};

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($(#[$v:meta])* $variant:ident),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
        pub enum $name { $($(#[$v])* $variant),* }
        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),*];
        }
    };
}

choices!(
    /// The way two versions are shown together.
    Mode { Changes, Heat, Overlay, Swipe, Side, Morph, Blink }
);
choices!(Shade { Studio, Original, Clay, Metal, Zebra, Normals, Flat, Xray });
choices!(Room { Studio, Soft, Contrast, Daylight });
choices!(Tone { Neutral, Aces, Agx, None });
choices!(Backdrop { Auto, Black, White, Blueprint });
choices!(Section { Off, X, Y, Z });
choices!(Palette { Git, Safe, Neon });

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub shade: Shade,
    #[serde(skip)]
    pub mode: Mode,
    /// Lines along the sharp edges. Was saved as `edges`, and on, before it became off by default.
    #[serde(rename = "outline")]
    pub edges: bool,
    pub edge_width: f32,
    #[serde(skip)]
    pub wire: bool,
    /// Turns flat triangles into a round surface.
    pub smooth: bool,
    pub grid: bool,
    pub shadow: bool,
    pub ortho: bool,
    pub inertia: bool,
    pub turn_keys: Vec<TurnKey>,
    pub pad_speed: f32,
    pub fov: f32,
    /// Samples per pixel along the edges of triangles.
    pub msaa: u32,
    /// How many pictures a still view is averaged from.
    pub samples: u32,
    /// Resolution of the surfaces, compared with the screen.
    pub scale: f32,
    /// Strength of the shading of corners.
    pub ao: f32,
    pub ao_radius: f32,
    pub room: Room,
    pub room_turn: f32,
    pub exposure: f32,
    pub light: f32,
    pub tone: Tone,
    pub backdrop: Backdrop,
    pub color: Rgba,
    #[serde(skip)]
    pub backfaces: bool,
    #[serde(skip)]
    pub section: Section,
    #[serde(skip)]
    pub section_at: f32,
    #[serde(skip)]
    pub section_flip: bool,
    #[serde(skip)]
    pub bounds: bool,
    /// Changes up to this size are not shown.
    #[serde(skip)]
    pub tol: f64,
    /// The size of change that gets the strongest color.
    #[serde(skip)]
    pub range: f64,
    #[serde(skip)]
    pub blend: f32,
    #[serde(skip)]
    pub exaggerate: f32,
    #[serde(skip)]
    pub fade: f32,
    pub xray_changes: bool,
    /// Shows what was removed.
    pub ghost: bool,
    pub travel: bool,
    pub diff_edges: bool,
    pub diff_points: bool,
    /// Also marks new triangles on an unchanged surface.
    pub topo: bool,
    /// Tells growing from shrinking in the heat map.
    pub heat_signed: bool,
    pub palette: Palette,
    pub blink_ms: u32,
    pub pins: bool,
    pub tiny_pins: bool,
    /// Counts changes as small as the errors that exporting makes.
    pub mesh_noise: bool,
    pub dark: bool,
}

pub const BODY: &str = "#b4bac4";

/// A color of this program, which is always written right.
pub fn color(hex: &str) -> Rgba {
    from_hex(hex).expect("the color is six digits")
}

impl Default for Look {
    /// What a comparison needs and nothing else.
    fn default() -> Self {
        Look {
            shade: Shade::Studio,
            mode: Mode::Changes,
            edges: false,
            edge_width: 1.1,
            wire: false,
            smooth: false,
            grid: true,
            shadow: false,
            ortho: false,
            inertia: false,
            turn_keys: vec![TurnKey::Shift],
            pad_speed: 1.,
            fov: 32.,
            msaa: 4,
            samples: 8,
            scale: 1.,
            ao: 0.,
            ao_radius: 0.12,
            room: Room::Studio,
            room_turn: 0.,
            exposure: 1.,
            light: 1.,
            tone: Tone::Neutral,
            backdrop: Backdrop::Auto,
            color: color(BODY),
            backfaces: false,
            section: Section::Off,
            section_at: 0.5,
            section_flip: false,
            bounds: false,
            tol: 0.,
            range: 1.,
            blend: 0.5,
            exaggerate: 1.,
            fade: 1.,
            xray_changes: false,
            ghost: true,
            travel: false,
            diff_edges: true,
            diff_points: false,
            topo: false,
            heat_signed: true,
            palette: Palette::Git,
            blink_ms: 650,
            pins: false,
            tiny_pins: true,
            mesh_noise: false,
            dark: true,
        }
    }
}

/// How much work the picture takes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quality {
    pub msaa: u32,
    pub samples: u32,
    pub scale: f32,
    pub ao: f32,
    pub shadow: bool,
    pub diff_points: bool,
    pub travel: bool,
    pub pins: bool,
    pub xray_changes: bool,
}

impl Quality {
    /// The fastest to draw: no shadows, and a few passes once the view is still.
    pub const CLEAN: Quality = Quality { msaa: 4, samples: 8, scale: 1., ao: 0., shadow: false, diff_points: false, travel: false, pins: false, xray_changes: false };
    pub const DETAILED: Quality = Quality { msaa: 4, samples: 24, scale: 1., ao: 0.7, shadow: true, diff_points: true, travel: true, pins: true, xray_changes: true };
}

impl Look {
    pub fn quality(&self) -> Quality {
        let l = self;
        Quality {
            msaa: l.msaa,
            samples: l.samples,
            scale: l.scale,
            ao: l.ao,
            shadow: l.shadow,
            diff_points: l.diff_points,
            travel: l.travel,
            pins: l.pins,
            xray_changes: l.xray_changes,
        }
    }
    pub fn set_quality(&mut self, q: Quality) {
        (self.msaa, self.samples, self.scale, self.ao, self.shadow) = (q.msaa, q.samples, q.scale, q.ao, q.shadow);
        (self.diff_points, self.travel, self.pins, self.xray_changes) = (q.diff_points, q.travel, q.pins, q.xray_changes);
    }
    /// The same look with what belongs to one file as it is at the start.
    pub fn for_new_file(&self) -> Look {
        let d = Look::default();
        Look {
            section: d.section,
            section_at: d.section_at,
            section_flip: d.section_flip,
            tol: d.tol,
            range: d.range,
            exaggerate: d.exaggerate,
            blend: d.blend,
            fade: d.fade,
            mode: d.mode,
            bounds: d.bounds,
            backfaces: d.backfaces,
            wire: d.wire,
            ..self.clone()
        }
    }
    /// The colors in the middle and at the border of the backdrop.
    pub fn backdrop_colors(&self) -> [&'static str; 2] {
        match (self.backdrop, self.dark) {
            (Backdrop::Black, _) => ["#000000"; 2],
            (Backdrop::White, _) => ["#ffffff"; 2],
            (Backdrop::Blueprint, _) => ["#1c4b82", "#0f2d54"],
            (Backdrop::Auto, true) => ["#30343b", "#16181b"],
            (Backdrop::Auto, false) => ["#fbfbfc", "#d9dce1"],
        }
    }
}

pub struct Colors {
    pub add: &'static str,
    pub del: &'static str,
    pub moved: &'static str,
    pub topo: &'static str,
}

impl Palette {
    pub fn colors(self) -> Colors {
        match self {
            Palette::Git => Colors { add: "#22c55e", del: "#f0384b", moved: "#ffb020", topo: "#8b7cf6" },
            Palette::Safe => Colors { add: "#1f8fff", del: "#ff7a00", moved: "#ffe14d", topo: "#b48cff" },
            Palette::Neon => Colors { add: "#00f0b5", del: "#ff2d95", moved: "#ffe600", topo: "#7aa2ff" },
        }
    }
}
