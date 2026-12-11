//! A terrain object's settings, and how its look follows height and slope.

use serde::{Deserialize, Serialize};

use super::Material;
use super::presets::preset;
pub use crate::terrain::{Brush, Style};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainLook {
    pub flats: Material,
    pub cliffs: Material,
    pub peaks: Material,
    /// Degrees from level where flats turn to cliffs.
    pub cliff_slope: f32,
    /// Height 0..1 where peaks start.
    pub snow_line: f32,
}

impl Default for TerrainLook {
    fn default() -> Self {
        let p = |n| preset(n).unwrap_or_default();
        TerrainLook {
            flats: p("Grass"),
            cliffs: p("Rock"),
            peaks: p("Snow"),
            cliff_slope: 60.0,
            snow_line: 0.75,
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// (cliff weight, peak weight) at object-space height `h` (0..1) and slope
/// `slope_deg` (world normal to +y).
pub fn band_weights(h: f32, slope_deg: f32, look: &TerrainLook) -> (f32, f32) {
    let wc = smoothstep(look.cliff_slope - 5.0, look.cliff_slope + 5.0, slope_deg);
    let wp = smoothstep(look.snow_line - 0.05, look.snow_line + 0.05, h) * (1.0 - wc);
    (wc, wp)
}

impl TerrainLook {
    /// The surface material at height `h` and slope `slope_deg`.
    pub fn material_at(&self, h: f32, slope_deg: f32) -> Material {
        let (wc, wp) = band_weights(h, slope_deg, self);
        self.flats.mix(&self.cliffs, wc).mix(&self.peaks, wp)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainSpec {
    /// File name in the asset folder: a 16-bit grey PNG, `res` a side.
    pub heights: String,
    pub res: u32,
    pub style: Style,
    pub roughness: f32,
    pub seed: u32,
    pub brush: Brush,
    /// Fraction of the terrain's width, 0.01..1.
    pub brush_size: f32,
    pub strength: f32,
    /// Erosion amount 0.05..1.
    pub erosion: f32,
    pub look: TerrainLook,
    /// Mirrored below y = 0 into a closed lattice.
    #[serde(default)]
    pub symmetric: bool,
}

impl TerrainSpec {
    /// A new terrain's settings over heights `heights` (`res` a side).
    pub fn new(heights: String, res: u32) -> TerrainSpec {
        TerrainSpec {
            heights,
            res,
            style: Style::Mountains,
            roughness: 0.5,
            seed: 1,
            brush: Brush::Raise,
            brush_size: 0.15,
            strength: 0.5,
            erosion: 0.5,
            look: TerrainLook::default(),
            symmetric: false,
        }
    }
}

/// A rock: a displaced, faceted icosphere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RockSpec {
    pub seed: u32,
    /// 0..1.
    pub roughness: f32,
    /// 0..1.
    pub sharpness: f32,
}

impl Default for RockSpec {
    fn default() -> Self {
        RockSpec {
            seed: 1,
            roughness: 0.6,
            sharpness: 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeKind {
    Leafy,
    Conifer,
    Palm,
}

/// A tree: bark is the object's material, leaves are `leaves`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeSpec {
    pub kind: TreeKind,
    pub seed: u32,
    pub height: f32,
    pub trunk: f32,
    /// 1..4 levels.
    pub branches: u32,
    pub leaf_size: f32,
    pub leaf_density: f32,
    pub leaves: Material,
}

impl Default for TreeSpec {
    fn default() -> Self {
        let mut leaves = preset("Grass").unwrap_or_default();
        leaves.colour = leaves.colour.map(|c| c * 0.6);
        leaves.colour2 = leaves.colour2.map(|c| c * 0.6);
        TreeSpec {
            kind: TreeKind::Leafy,
            seed: 1,
            height: 6.0,
            trunk: 0.3,
            branches: 3,
            leaf_size: 1.0,
            leaf_density: 0.7,
            leaves,
        }
    }
}
