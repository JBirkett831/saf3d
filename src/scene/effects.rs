//! Render effects. All off by default, which renders as stage 3 did.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub soft_shadows: bool,
    /// Degrees across the sun's disc, for soft shadows.
    pub sun_size: f32,
    pub blurred_reflections: bool,
    pub depth_blur: bool,
    /// 0..1.
    pub aperture: f32,
    /// World units from the camera.
    pub focus: f32,
    pub sky_light: bool,
    /// 0..1.
    pub sky_light_amount: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            soft_shadows: false,
            sun_size: 1.0,
            blurred_reflections: false,
            depth_blur: false,
            aperture: 0.2,
            focus: 6.0,
            sky_light: false,
            sky_light_amount: 0.5,
        }
    }
}
