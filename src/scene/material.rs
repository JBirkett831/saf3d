use serde::{Deserialize, Serialize};

/// Linear 0..1 colour.
pub type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    None,
    Checker,
    Marble,
    Wood,
    Stone,
    Noise,
    Clouds,
    Rust,
    Stripes,
    Rings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    pub colour: Rgb,
    pub colour2: Rgb,
    pub pattern: Pattern,
    pub pattern_scale: f32,
    /// Highlight strength 0..1.
    pub gloss: f32,
    /// Highlight sharpness 1..512.
    pub shine: f32,
    /// 0..1.
    pub mirror: f32,
    /// See-through 0..1.
    pub clear: f32,
    /// Index of refraction 1.0..2.5.
    pub bend: f32,
    /// 0..1.
    pub bump: f32,
    /// Mirror reflections are tinted by the colour.
    #[serde(default)]
    pub metal: bool,
}

/// One sRGB byte as linear light.
pub(crate) fn lin(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `0xRRGGBB` sRGB to linear.
pub fn srgb_hex(hex: u32) -> Rgb {
    [
        lin((hex >> 16) as u8),
        lin((hex >> 8) as u8),
        lin(hex as u8),
    ]
}
