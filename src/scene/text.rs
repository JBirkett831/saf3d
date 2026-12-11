//! Specs for the extruded kinds: text, logos and pictures.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BevelStyle {
    Flat,
    Round,
    Chisel,
    Step,
}

pub const BEVEL_STYLES: [BevelStyle; 4] = [
    BevelStyle::Flat,
    BevelStyle::Round,
    BevelStyle::Chisel,
    BevelStyle::Step,
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bevel {
    pub style: BevelStyle,
    /// Em (text) or logo units, 0..0.2.
    pub size: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextSpec {
    pub text: String,
    /// Font family; empty means the sans-serif family.
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub depth: f32,
    pub front: Bevel,
    pub back: Bevel,
    /// Extra letter spacing, em.
    pub spacing: f32,
    pub line_spacing: f32,
    pub align: Align,
}

impl Default for TextSpec {
    fn default() -> Self {
        TextSpec {
            text: "Text".to_string(),
            font: String::new(),
            bold: true,
            italic: false,
            depth: 0.3,
            front: Bevel {
                style: BevelStyle::Round,
                size: 0.04,
            },
            back: Bevel {
                style: BevelStyle::Flat,
                size: 0.0,
            },
            spacing: 0.0,
            line_spacing: 1.0,
            align: Align::Center,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogoSpec {
    /// File name in the asset folder.
    pub asset: String,
    pub depth: f32,
    pub front: Bevel,
    pub back: Bevel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PictureSpec {
    /// File name in the asset folder.
    pub asset: String,
    /// Width / height, kept so the quad needs no decode.
    pub aspect: f32,
}
