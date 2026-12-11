use super::material::{Rgb, srgb_hex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sky {
    pub sun_azimuth: f32,
    pub sun_elevation: f32,
    pub sun_colour: Rgb,
    pub sun_strength: f32,
    pub top: Rgb,
    pub horizon: Rgb,
    pub haze: f32,
    pub haze_colour: Rgb,
    pub fog: f32,
    pub fog_height: f32,
    pub fog_colour: Rgb,
    pub cloud_cover: f32,
    pub cloud_height: f32,
    pub cloud_scale: f32,
    pub cloud_colour: Rgb,
    pub ambient: f32,
}

impl Default for Sky {
    fn default() -> Self {
        Sky {
            sun_azimuth: 135.0,
            sun_elevation: 35.0,
            sun_colour: srgb_hex(0xfff4e0),
            sun_strength: 1.0,
            top: srgb_hex(0x2f6fd0),
            horizon: srgb_hex(0xcfe3f5),
            haze: 0.25,
            haze_colour: srgb_hex(0xdfe8f2),
            fog: 0.0,
            fog_height: 10.0,
            fog_colour: srgb_hex(0xdfe8f2),
            cloud_cover: 0.35,
            cloud_height: 60.0,
            cloud_scale: 1.0,
            cloud_colour: [1.0; 3],
            ambient: 0.25,
        }
    }
}
