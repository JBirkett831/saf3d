use serde::{Deserialize, Deserializer, Serialize};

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

/// How a picture texture wraps an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mapping {
    Flat,
    Box,
    Cylinder,
    Sphere,
}

/// A picture asset that replaces the material colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub asset: String,
    pub mapping: Mapping,
    pub scale: f32,
    /// The picked file's name without its extension, for the pill.
    #[serde(default)]
    pub name: String,
}

/// What a layer changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Drive {
    Colour,
    Gloss,
    Mirror,
    Clear,
    Bump,
}

/// One pattern laid over a material (at most 4 per material).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub pattern: Pattern,
    pub drives: Drive,
    /// 0..1.
    pub amount: f32,
    pub scale: f32,
    pub colour: Rgb,
}

/// Fog-like medium inside a closed shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Volume {
    /// 0.01..10 per unit.
    pub density: f32,
    pub colour: Rgb,
    /// 0..1.
    pub patchiness: f32,
}

pub const MAX_LAYERS: usize = 4;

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
    /// Mirror blur 0..1 (with the Blurred reflections effect).
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub texture: Option<Texture>,
    /// At most [`MAX_LAYERS`]: a file with more keeps the first ones.
    #[serde(default, deserialize_with = "at_most_max_layers")]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub volume: Option<Volume>,
}

impl Default for Material {
    /// Plain white matte: no pattern, no highlight, no mirror, opaque.
    fn default() -> Self {
        Material {
            name: "White".to_string(),
            colour: [1.0; 3],
            colour2: [1.0; 3],
            pattern: Pattern::None,
            pattern_scale: 1.0,
            gloss: 0.0,
            shine: 10.0,
            mirror: 0.0,
            clear: 0.0,
            bend: 1.5,
            bump: 0.0,
            metal: false,
            blur: 0.0,
            texture: None,
            layers: Vec::new(),
            volume: None,
        }
    }
}

impl Material {
    /// Between `self` (t = 0) and `other` (t = 1): numbers and colours are
    /// lerped; the name, pattern and metal switch at t = 0.5.
    pub fn mix(&self, other: &Material, t: f32) -> Material {
        let f = |a: f32, b: f32| a + (b - a) * t;
        let c = |a: Rgb, b: Rgb| [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])];
        let far = t >= 0.5;
        let layers = if self.layers.len() == other.layers.len() {
            self.layers
                .iter()
                .zip(&other.layers)
                .map(|(a, b)| Layer {
                    amount: f(a.amount, b.amount),
                    colour: c(a.colour, b.colour),
                    ..if far { b.clone() } else { a.clone() }
                })
                .collect()
        } else {
            pick_layers(far, self, other)
        };
        let volume = match (&self.volume, &other.volume) {
            (Some(a), Some(b)) => Some(Volume {
                density: f(a.density, b.density),
                colour: c(a.colour, b.colour),
                patchiness: f(a.patchiness, b.patchiness),
            }),
            _ => if far { &other.volume } else { &self.volume }.clone(),
        };
        let pick = if far { other } else { self };
        Material {
            name: pick.name.clone(),
            colour: c(self.colour, other.colour),
            colour2: c(self.colour2, other.colour2),
            pattern: pick.pattern,
            pattern_scale: f(self.pattern_scale, other.pattern_scale),
            gloss: f(self.gloss, other.gloss),
            shine: f(self.shine, other.shine),
            mirror: f(self.mirror, other.mirror),
            clear: f(self.clear, other.clear),
            bend: f(self.bend, other.bend),
            bump: f(self.bump, other.bump),
            metal: pick.metal,
            blur: f(self.blur, other.blur),
            texture: pick.texture.clone(),
            layers,
            volume,
        }
    }
}

fn at_most_max_layers<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Layer>, D::Error> {
    let mut v = Vec::<Layer>::deserialize(d)?;
    v.truncate(MAX_LAYERS);
    Ok(v)
}

fn pick_layers(far: bool, a: &Material, b: &Material) -> Vec<Layer> {
    if far { &b.layers } else { &a.layers }.clone()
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
