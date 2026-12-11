//! Terrain heights: a square grid of heights 0..1 over x, z in [-1, 1].

pub mod brush;
pub mod erode;
pub mod generate;

use std::sync::{Arc, Mutex};

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::io::assets;

/// Heightmap files over this many bytes are refused.
const MAX_FILE: usize = 32 << 20;
/// Largest decoded image, in bytes.
const DECODE_LIMIT: usize = 256 << 20;
/// Imported grids are this many cells a side, at least and at most.
pub const MIN_RES: u32 = 128;
pub const MAX_RES: u32 = 1024;

/// A grid of heights, row-major by z then x. Cell (i, j) sits at
/// x = -1 + 2i/(res-1), z = -1 + 2j/(res-1).
#[derive(Clone, Debug, PartialEq)]
pub struct Heights {
    pub res: u32,
    pub h: Vec<f32>,
}

impl Heights {
    pub fn flat(res: u32, h0: f32) -> Heights {
        let res = res.max(2);
        Heights {
            res,
            h: vec![h0; res as usize * res as usize],
        }
    }

    pub fn at(&self, i: u32, j: u32) -> f32 {
        self.h[j as usize * self.res as usize + i as usize]
    }

    /// Bilinear height at object x, z; coordinates outside clamp to the edge.
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        let n = (self.res - 1) as f32;
        let fx = ((x + 1.0) * 0.5 * n).clamp(0.0, n);
        let fz = ((z + 1.0) * 0.5 * n).clamp(0.0, n);
        let (i0, j0) = (fx as u32, fz as u32);
        let (i1, j1) = ((i0 + 1).min(self.res - 1), (j0 + 1).min(self.res - 1));
        let (tx, tz) = (fx - i0 as f32, fz - j0 as f32);
        let top = self.at(i0, j0) * (1.0 - tx) + self.at(i1, j0) * tx;
        let bot = self.at(i0, j1) * (1.0 - tx) + self.at(i1, j1) * tx;
        top * (1.0 - tz) + bot * tz
    }

    /// Unit surface normal at object x, z by central differences. `size` is
    /// the world extent: the width of x in [-1, 1], the height of h = 1, and
    /// the width of z in [-1, 1].
    pub fn normal(&self, x: f32, z: f32, size: Vec3) -> Vec3 {
        let e = 1.0 / (self.res - 1) as f32;
        let (xa, xb) = ((x - e).max(-1.0), (x + e).min(1.0));
        let (za, zb) = ((z - e).max(-1.0), (z + e).min(1.0));
        let dhx = (self.sample(xb, z) - self.sample(xa, z)) / (xb - xa).max(1e-9);
        let dhz = (self.sample(x, zb) - self.sample(x, za)) / (zb - za).max(1e-9);
        // d(world y) / d(world x) = dh/dx * size.y / (size.x / 2).
        let sx = dhx * size.y / (size.x * 0.5);
        let sz = dhz * size.y / (size.z * 0.5);
        Vec3::new(-sx, 1.0, -sz).normalize()
    }

    /// The same shape on a `res` grid (bilinear, corners kept).
    pub fn resample(&self, res: u32) -> Heights {
        let res = res.max(2);
        let n = (res - 1) as f32;
        let mut h = Vec::with_capacity(res as usize * res as usize);
        for j in 0..res {
            let z = -1.0 + 2.0 * j as f32 / n;
            for i in 0..res {
                h.push(self.sample(-1.0 + 2.0 * i as f32 / n, z));
            }
        }
        Heights { res, h }
    }

    /// A 16-bit grey PNG: 0 is 0.0, 65535 is 1.0.
    pub fn to_png16(&self) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, self.res, self.res);
            e.set_color(png::ColorType::Grayscale);
            e.set_depth(png::BitDepth::Sixteen);
            let mut w = e.write_header().expect("PNG header into memory");
            let data: Vec<u8> = self
                .h
                .iter()
                .flat_map(|v| ((v.clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes())
                .collect();
            w.write_image_data(&data).expect("PNG data into memory");
        }
        out
    }

    /// Only a square 16-bit grey PNG.
    pub fn from_png16(bytes: &[u8]) -> Option<Heights> {
        let dec = png::Decoder::new_with_limits(
            std::io::Cursor::new(bytes),
            png::Limits {
                bytes: DECODE_LIMIT,
            },
        );
        let mut r = dec.read_info().ok()?;
        let i = r.info();
        if i.color_type != png::ColorType::Grayscale
            || i.bit_depth != png::BitDepth::Sixteen
            || i.width != i.height
            || i.width < 2
        {
            return None;
        }
        let mut buf = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut buf).ok()?;
        let h = buf[..info.buffer_size()]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| f32::from(u16::from_be_bytes([c[0], c[1]])) / 65535.0)
            .collect();
        Some(Heights { res: info.width, h })
    }

    /// Any PNG (8 or 16 bit; grey, grey+alpha, RGB, RGBA) or JPEG as a
    /// heightmap: Rec. 709 luminance, centre-cropped square, then resampled
    /// to the square's side clamped to 128..1024.
    pub fn from_image(bytes: &[u8]) -> Option<Heights> {
        if bytes.len() > MAX_FILE {
            return None;
        }
        let (w, h, lum) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            png_luma(bytes)?
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            jpeg_luma(bytes)?
        } else {
            return None;
        };
        if w == 0 || h == 0 || lum.len() != w as usize * h as usize {
            return None;
        }
        let side = w.min(h);
        let (x0, y0) = ((w - side) / 2, (h - side) / 2);
        let mut grid = Vec::with_capacity(side as usize * side as usize);
        for y in y0..y0 + side {
            let i = y as usize * w as usize + x0 as usize;
            grid.extend_from_slice(&lum[i..i + side as usize]);
        }
        let sq = Heights {
            res: side.max(2),
            h: if side < 2 { vec![grid[0]; 4] } else { grid },
        };
        let target = side.clamp(MIN_RES, MAX_RES);
        Some(if target == sq.res {
            sq
        } else {
            sq.resample(target)
        })
    }
}

fn rec709(r: f32, g: f32, b: f32) -> f32 {
    (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0)
}

fn png_luma(bytes: &[u8]) -> Option<(u32, u32, Vec<f32>)> {
    let mut dec = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: DECODE_LIMIT,
        },
    );
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let (ch, wide) = (
        match info.color_type {
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Indexed => return None,
        },
        info.bit_depth == png::BitDepth::Sixteen,
    );
    if !wide && info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let bps = if wide { 2 } else { 1 };
    let max = if wide { 65535.0 } else { 255.0 };
    let val = |p: &[u8], k: usize| {
        let b = &p[k * bps..];
        if wide {
            f32::from(u16::from_be_bytes([b[0], b[1]])) / max
        } else {
            f32::from(b[0]) / max
        }
    };
    let lum = buf
        .chunks_exact(ch * bps)
        .map(|p| {
            if ch < 3 {
                val(p, 0)
            } else {
                rec709(val(p, 0), val(p, 1), val(p, 2))
            }
        })
        .collect();
    Some((info.width, info.height, lum))
}

fn jpeg_luma(bytes: &[u8]) -> Option<(u32, u32, Vec<f32>)> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut dec = JpegDecoder::new_with_options(bytes, opts);
    dec.decode_headers().ok()?;
    let info = dec.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if w as usize * h as usize * 3 > DECODE_LIMIT {
        return None;
    }
    let rgb = dec.decode().ok()?;
    let lum = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            rec709(
                f32::from(p[0]) / 255.0,
                f32::from(p[1]) / 255.0,
                f32::from(p[2]) / 255.0,
            )
        })
        .collect();
    Some((w, h, lum))
}

/// The last 8 heights used, by asset name, most recent last.
static CACHE: Mutex<Vec<(String, Arc<Heights>)>> = Mutex::new(Vec::new());

/// Puts `h` in the cache as asset `name`, as most recently used.
fn cache_put(c: &mut Vec<(String, Arc<Heights>)>, name: &str, h: Arc<Heights>) {
    c.retain(|(n, _)| n != name);
    if c.len() >= 8 {
        c.remove(0);
    }
    c.push((name.to_string(), h));
}

/// Heights kept as asset `asset`, through a cache of the last 8 used.
pub fn load(asset: &str) -> Option<Arc<Heights>> {
    {
        let mut c = CACHE.lock().ok()?;
        if let Some(p) = c.iter().position(|(n, _)| n == asset) {
            let e = c.remove(p);
            let a = e.1.clone();
            c.push(e);
            return Some(a);
        }
    }
    let bytes = std::fs::read(assets::path(asset)?).ok()?;
    let a = Arc::new(Heights::from_png16(&bytes)?);
    cache_put(&mut *CACHE.lock().ok()?, asset, a.clone());
    Some(a)
}

/// Tells [`load`]'s cache that asset `name` holds `h`, so the next load
/// doesn't decode the file. `h` must be what the file decodes to.
pub fn remember(name: &str, h: Arc<Heights>) {
    if let Ok(mut c) = CACHE.lock() {
        cache_put(&mut c, name, h);
    }
}

/// Keeps `h` in the asset folder and returns its name.
pub fn keep(h: &Heights) -> std::io::Result<String> {
    assets::put(&h.to_png16(), "png")
}

/// [`keep`]s `h` and [`remember`]s it, as the file holds it (to 16 bits),
/// so the first draw after an edit doesn't read the file back.
pub fn keep_and_remember(mut h: Heights) -> std::io::Result<(String, Arc<Heights>)> {
    let name = keep(&h)?;
    for v in &mut h.h {
        *v = (v.clamp(0.0, 1.0) * 65535.0).round() / 65535.0;
    }
    let h = Arc::new(h);
    remember(&name, h.clone());
    Ok((name, h))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Brush {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Roughen,
}

impl Brush {
    pub const ALL: [Brush; 5] = [
        Brush::Raise,
        Brush::Lower,
        Brush::Smooth,
        Brush::Flatten,
        Brush::Roughen,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    Hills,
    Mountains,
    Ridges,
    Dunes,
    Islands,
    Terraces,
}

impl Style {
    pub const ALL: [Style; 6] = [
        Style::Hills,
        Style::Mountains,
        Style::Ridges,
        Style::Dunes,
        Style::Islands,
        Style::Terraces,
    ];
}

#[cfg(test)]
mod tests;
