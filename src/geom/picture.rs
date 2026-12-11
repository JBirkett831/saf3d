//! Pictures for picture objects: decoded, size-capped and sampled.

use std::sync::OnceLock;

use resvg::{tiny_skia, usvg};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Kept pictures are at most this many pixels on their longer side.
pub const MAX_SIDE: u32 = 2048;
/// SVGs are drawn with their longer side this long.
const SVG_SIDE: f32 = 1024.0;
/// Largest decoded PNG or JPEG, in bytes (8192 × 8192 RGBA, or a wide
/// panorama of as many pixels).
const DECODE_LIMIT: usize = 256 << 20;

/// A decoded picture: sRGB RGBA8 with straight alpha, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// A PNG, JPEG or SVG, scaled down (box filter) to at most `MAX_SIDE`
    /// on its longer side. `None` if it can't be read.
    pub fn decode(bytes: &[u8]) -> Option<Picture> {
        let (w, h, rgba) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            crate::io::png::decode_png_within(bytes, DECODE_LIMIT)?
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            jpeg(bytes)?
        } else {
            svg(bytes)?
        };
        if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
            return None;
        }
        Some(cap(Picture { w, h, rgba }))
    }

    pub fn encode_png(&self) -> Vec<u8> {
        crate::io::png::encode_png(self.w, self.h, &self.rgba)
    }

    /// Width / height.
    pub fn aspect(&self) -> f32 {
        self.w as f32 / self.h.max(1) as f32
    }

    /// Linear-light RGB and alpha at (`u`, `v`), each 0..1 with `v` running
    /// down; bilinear between pixel centres, clamped at the edges. Colour is
    /// weighted by alpha, so clear pixels don't bleed their colour in.
    pub fn texel(&self, u: f32, v: f32) -> [f32; 4] {
        let lut = srgb_lut();
        let (w, h) = (self.w as f32, self.h as f32);
        let x = (u * w - 0.5).clamp(0.0, w - 1.0);
        let y = (v * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x as u32, y as u32);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let mut out = [0.0f32; 4];
        for (px, py, wt) in [
            (x0, y0, (1.0 - fx) * (1.0 - fy)),
            (x1, y0, fx * (1.0 - fy)),
            (x0, y1, (1.0 - fx) * fy),
            (x1, y1, fx * fy),
        ] {
            let i = (py as usize * self.w as usize + px as usize) * 4;
            let p = &self.rgba[i..i + 4];
            let a = wt * f32::from(p[3]) / 255.0;
            for k in 0..3 {
                out[k] += lut[p[k] as usize] * a;
            }
            out[3] += a;
        }
        let a = out[3];
        if a > 0.0 {
            for c in &mut out[..3] {
                *c /= a;
            }
        }
        out
    }

    /// Linear-light RGB at (`u`, `v`), each wrapping round 0..1 with `v`
    /// running down, so the picture tiles without a seam; bilinear
    /// between pixel centres. Alpha is ignored (a texture's colour).
    pub fn texel_tiled(&self, u: f32, v: f32) -> [f32; 3] {
        let lut = srgb_lut();
        let finite = |t: f32| {
            if t.is_finite() {
                t.rem_euclid(1.0)
            } else {
                0.0
            }
        };
        let x = finite(u) * self.w as f32 - 0.5;
        let y = finite(v) * self.h as f32 - 0.5;
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let wrap = |i: f32, n: u32| (i as i64).rem_euclid(i64::from(n)) as usize;
        let (x0, x1) = (wrap(x.floor(), self.w), wrap(x.floor() + 1.0, self.w));
        let (y0, y1) = (wrap(y.floor(), self.h), wrap(y.floor() + 1.0, self.h));
        let mut out = [0.0f32; 3];
        for (px, py, wt) in [
            (x0, y0, (1.0 - fx) * (1.0 - fy)),
            (x1, y0, fx * (1.0 - fy)),
            (x0, y1, (1.0 - fx) * fy),
            (x1, y1, fx * fy),
        ] {
            let i = (py * self.w as usize + px) * 4;
            for k in 0..3 {
                out[k] += lut[self.rgba[i + k] as usize] * wt;
            }
        }
        out
    }
}

fn srgb_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| crate::scene::material::lin(i as u8)))
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = JpegDecoder::new_with_options(bytes, opts);
    dec.decode_headers().ok()?;
    let info = dec.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if w as usize * h as usize * 4 > DECODE_LIMIT {
        return None;
    }
    let rgba = dec.decode().ok()?;
    Some((w, h, rgba))
}

fn svg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let tree = usvg::Tree::from_data(bytes, &super::outline::svg_options()).ok()?;
    let size = tree.size();
    let k = SVG_SIDE / size.width().max(size.height());
    let w = (size.width() * k).round().max(1.0) as u32;
    let h = (size.height() * k).round().max(1.0) as u32;
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pm.as_mut(),
    );
    let rgba = pm
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some((w, h, rgba))
}

/// Box-filters `p` down to at most `MAX_SIDE` on its longer side, averaging
/// colour weighted by alpha.
fn cap(p: Picture) -> Picture {
    let long = p.w.max(p.h);
    if long <= MAX_SIDE {
        return p;
    }
    let k = f64::from(MAX_SIDE) / f64::from(long);
    let nw = ((f64::from(p.w) * k).round() as u32).clamp(1, MAX_SIDE);
    let nh = ((f64::from(p.h) * k).round() as u32).clamp(1, MAX_SIDE);
    // Source rows / columns [start, end) for output index i of n.
    let range = |i: u32, n: u32, len: u32| {
        let a = (u64::from(i) * u64::from(len) / u64::from(n)) as usize;
        let b = (u64::from(i + 1) * u64::from(len) / u64::from(n)) as usize;
        a..b.max(a + 1)
    };
    let mut rgba = Vec::with_capacity(nw as usize * nh as usize * 4);
    for oy in 0..nh {
        let ys = range(oy, nh, p.h);
        for ox in 0..nw {
            let xs = range(ox, nw, p.w);
            let mut sum = [0u64; 4];
            for y in ys.clone() {
                let row = y * p.w as usize;
                for x in xs.clone() {
                    let q = &p.rgba[(row + x) * 4..][..4];
                    let a = u64::from(q[3]);
                    for k in 0..3 {
                        sum[k] += u64::from(q[k]) * a;
                    }
                    sum[3] += a;
                }
            }
            let n = (ys.len() * xs.len()) as u64;
            let div = |s: u64, d: u64| ((s + d / 2) / d.max(1)) as u8;
            rgba.extend([
                div(sum[0], sum[3]),
                div(sum[1], sum[3]),
                div(sum[2], sum[3]),
                div(sum[3], n),
            ]);
        }
    }
    Picture { w: nw, h: nh, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::png::encode_png;

    fn pic(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let rgba: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| px(x, y))
            .collect();
        encode_png(w, h, &rgba)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn png_decodes_and_round_trips() {
        let bytes = pic(4, 2, |x, y| [x as u8 * 60, y as u8 * 100, 7, 255 - x as u8]);
        let p = Picture::decode(&bytes).unwrap();
        assert_eq!((p.w, p.h), (4, 2));
        assert!(close(p.aspect(), 2.0));
        assert_eq!(&p.rgba[4..8], &[60, 0, 7, 254]);
        assert_eq!(Picture::decode(&p.encode_png()).unwrap(), p);
    }

    #[test]
    fn jpeg_decodes_opaque() {
        let p = Picture::decode(include_bytes!("testdata/red-16x8.jpg")).unwrap();
        assert_eq!((p.w, p.h), (16, 8));
        for c in p.rgba.chunks(4) {
            assert!(c[0] > 150 && c[1] < 80 && c[2] < 80 && c[3] == 255, "{c:?}");
        }
    }

    #[test]
    fn svg_renders_with_longer_side_1024() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <rect x="0" y="0" width="100" height="100" fill="#ff0000"/></svg>"##;
        let p = Picture::decode(svg).unwrap();
        assert_eq!((p.w, p.h), (1024, 512));
        let at = |x: u32, y: u32| &p.rgba[((y * p.w + x) * 4) as usize..][..4];
        assert_eq!(at(100, 256), &[255, 0, 0, 255]);
        assert_eq!(at(900, 256)[3], 0, "the right half is clear");
    }

    #[test]
    fn big_pictures_are_box_filtered_to_2048() {
        // Black and white columns: each output pixel averages one of each.
        let bytes = pic(4096, 8, |x, _| {
            let v = if x % 2 == 0 { 0 } else { 255 };
            [v, v, v, 255]
        });
        let p = Picture::decode(&bytes).unwrap();
        assert_eq!((p.w, p.h), (2048, 4));
        for c in p.rgba.chunks(4) {
            assert!((127..=128).contains(&c[0]) && c[3] == 255, "{c:?}");
        }
        // Tall ones too, keeping the aspect.
        let p = Picture::decode(&pic(10, 3000, |_, _| [1, 2, 3, 255])).unwrap();
        assert_eq!(p.h, 2048);
        assert_eq!(p.w, 7);
    }

    #[test]
    fn clear_pixels_do_not_darken_the_average() {
        // Opaque red beside clear black: the 2× box keeps the red, half alpha.
        let bytes = pic(4096, 2, |x, _| {
            if x % 2 == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 0, 0]
            }
        });
        let p = Picture::decode(&bytes).unwrap();
        assert_eq!(&p.rgba[0..4], &[255, 0, 0, 128]);
    }

    #[test]
    fn texel_is_bilinear_in_linear_light() {
        let p = Picture::decode(&pic(2, 1, |x, _| {
            let v = if x == 0 { 0 } else { 255 };
            [v, v, v, 255]
        }))
        .unwrap();
        // Pixel centres are exact; halfway is half the light, not half the sRGB value.
        let t = p.texel(0.25, 0.5);
        assert!(close(t[0], 0.0) && close(t[3], 1.0), "{t:?}");
        let t = p.texel(0.75, 0.5);
        assert!(close(t[0], 1.0), "{t:?}");
        let t = p.texel(0.5, 0.5);
        assert!(close(t[0], 0.5) && close(t[1], 0.5), "{t:?}");
        // Edges clamp.
        assert!(close(p.texel(0.0, 0.0)[0], 0.0) && close(p.texel(1.0, 1.0)[0], 1.0));
        // Clear texels give their alpha but not their colour; v runs down.
        let p = Picture::decode(&pic(1, 2, |_, y| {
            if y == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 0]
            }
        }))
        .unwrap();
        let t = p.texel(0.5, 0.5);
        assert!(
            close(t[0], 1.0) && close(t[2], 0.0) && close(t[3], 0.5),
            "{t:?}"
        );
        assert!(p.texel(0.5, 0.1)[3] > 0.99 && p.texel(0.5, 0.9)[3] < 0.01);
    }

    #[test]
    fn junk_is_not_a_picture() {
        assert!(Picture::decode(b"not a picture").is_none());
        assert!(Picture::decode(b"\x89PNG\r\n\x1a\nbroken").is_none());
        assert!(Picture::decode(&[0xff, 0xd8, 0xff, 0, 1, 2]).is_none());
        assert!(Picture::decode(b"").is_none());
    }
}
