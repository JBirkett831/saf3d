//! A light object's settings: its shape, shadow and gel.

use super::material::{Pattern, Rgb};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LampShape {
    /// Shines every way.
    Point,
    /// A round cone along the light's −y. `cone` is the full angle in
    /// degrees (5–170); `softness` 0–1 is the fraction of the half-angle
    /// that fades out.
    Spot { cone: f32, softness: f32 },
    /// Like a spot, with a square opening in the light's local xz.
    Square { cone: f32, softness: f32 },
    /// A `width` × `height` rectangle in the light's local xz, shining
    /// toward −y.
    Area { width: f32, height: f32 },
}

impl LampShape {
    pub const SPOT: LampShape = LampShape::Spot {
        cone: 45.0,
        softness: 0.2,
    };
    pub const SQUARE: LampShape = LampShape::Square {
        cone: 45.0,
        softness: 0.2,
    };
    pub const AREA: LampShape = LampShape::Area {
        width: 1.0,
        height: 1.0,
    };
}

/// A pattern the light shines through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gel {
    pub pattern: Pattern,
    pub scale: f32,
}

/// A light. Stage 1–3 files hold only colour, strength and range; they
/// load as a point light.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lamp {
    pub colour: Rgb,
    pub strength: f32,
    pub range: f32,
    #[serde(default = "point")]
    pub shape: LampShape,
    /// 0–1; used when the Soft shadows effect is on.
    #[serde(default)]
    pub shadow_softness: f32,
    #[serde(default)]
    pub gel: Option<Gel>,
}

fn point() -> LampShape {
    LampShape::Point
}

impl Default for Lamp {
    /// A white point light, strength 1, range 5.
    fn default() -> Self {
        Lamp::point([1.0; 3], 1.0, 5.0)
    }
}

impl Lamp {
    pub fn point(colour: Rgb, strength: f32, range: f32) -> Lamp {
        Lamp {
            colour,
            strength,
            range,
            shape: LampShape::Point,
            shadow_softness: 0.0,
            gel: None,
        }
    }
}
