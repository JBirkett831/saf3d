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
    /// Hours 0..24 that placed the sun; `None`: the sun is set by azimuth
    /// and elevation alone.
    #[serde(default)]
    pub time: Option<f32>,
    /// Sun halo 0..1.
    #[serde(default)]
    pub glow: f32,
    #[serde(default)]
    pub moon: bool,
    /// 0 new .. 1 full.
    #[serde(default = "full")]
    pub moon_phase: f32,
    #[serde(default)]
    pub stars: bool,
    /// 0..1.
    #[serde(default = "half")]
    pub star_density: f32,
    #[serde(default)]
    pub rainbow: bool,
    /// 0..1.
    #[serde(default = "rainbow_strength")]
    pub rainbow_strength: f32,
    /// Draw the clouds as a 3D slab instead of the flat layer.
    #[serde(default)]
    pub clouds3d: bool,
    /// Slab thickness above `cloud_height`.
    #[serde(default = "cloud_thickness")]
    pub cloud_thickness: f32,
    #[serde(default = "cloud_density")]
    pub cloud_density: f32,
}

// What the new sky numbers start at (R47); their switches start off.
fn full() -> f32 {
    1.0
}
fn half() -> f32 {
    0.5
}
fn rainbow_strength() -> f32 {
    0.6
}
fn cloud_thickness() -> f32 {
    30.0
}
/// R74: white tops over grey bases; a thinner deck is lit evenly.
fn cloud_density() -> f32 {
    0.15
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
            time: None,
            glow: 0.0,
            moon: false,
            moon_phase: full(),
            stars: false,
            star_density: half(),
            rainbow: false,
            rainbow_strength: rainbow_strength(),
            clouds3d: false,
            cloud_thickness: cloud_thickness(),
            cloud_density: cloud_density(),
        }
    }
}

impl Sky {
    /// Places the sun for hour `t` (0..24): up in the east at 6, highest
    /// (60°) at 12, down in the west at 18, below the horizon at night.
    pub fn set_time(&mut self, t: f32) {
        let t = t.clamp(0.0, 24.0);
        self.time = Some(t);
        self.sun_elevation = 60.0 * (std::f32::consts::PI * (t - 6.0) / 12.0).sin();
        self.sun_azimuth = (15.0 * t).rem_euclid(360.0);
    }
}
