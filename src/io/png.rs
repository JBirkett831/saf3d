//! PNG and JPEG files, written from sRGB RGBA bytes.

use std::path::{Path, PathBuf};

/// `rgba` (`w` x `h`, 8 bits a channel) as a PNG file.
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().expect("PNG header into memory");
        wr.write_image_data(rgba).expect("PNG data into memory");
    }
    out
}

/// `rgba` (`w` x `h`, opaque: alpha is dropped) as a JPEG file at quality
/// 92. Sides are at most 65535 (renders are at most 8192).
pub fn encode_jpeg(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| [c[0], c[1], c[2]])
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 92)
        .encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .expect("JPEG into memory");
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureFormat {
    Png,
    Jpeg,
}

/// The format and final path for a picked picture `path`: the extension
/// wins (`png`; `jpg` or `jpeg`, any case); with none, the picker's
/// `filter` decides; the default is PNG. As with exports (R33), the JPEG
/// filter, chosen, turns the suggested `.png` into `.jpg`. Any other
/// extension is kept, as a PNG.
pub fn picture_format_for(path: &Path, filter: Option<&str>) -> (PictureFormat, PathBuf) {
    use PictureFormat::{Jpeg, Png};
    let jpeg_filter = filter.is_some_and(|f| f.to_ascii_lowercase().contains("*.jpg"));
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg") => {
            (Jpeg, path.to_path_buf())
        }
        Some(e) if jpeg_filter && e.eq_ignore_ascii_case("png") => {
            (Jpeg, path.with_extension("jpg"))
        }
        Some(_) => (Png, path.to_path_buf()),
        None if jpeg_filter => (Jpeg, path.with_extension("jpg")),
        None => (Png, path.with_extension("png")),
    }
}

/// Decode a PNG into (w, h, RGBA bytes).
pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    decode_png_within(bytes, png::Limits::default().bytes)
}

/// [`decode_png`], refusing files that need more than `limit` bytes decoded.
pub fn decode_png_within(bytes: &[u8], limit: usize) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec =
        png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: limit });
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Indexed => return None,
    };
    Some((info.width, info.height, rgba))
}

/// Write `bytes` to `path` whole or not at all: a temp file beside it,
/// synced, then renamed over it.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Unique per call, so two threads writing the same file don't collide.
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// The middle square of a `w` x `h` RGBA picture (for round beads, which
/// would squash a wide one): (side, RGBA bytes).
pub fn centre_square(w: u32, h: u32, rgba: &[u8]) -> (u32, Vec<u8>) {
    let side = w.min(h);
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in y0..y0 + side {
        let i = ((y * w + x0) * 4) as usize;
        out.extend_from_slice(&rgba[i..i + (side * 4) as usize]);
    }
    (side, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip_size() {
        let px: Vec<u8> = (0..5 * 3 * 4).map(|i| i as u8).collect();
        let bytes = encode_png(5, 3, &px);
        assert_eq!(&bytes[1..4], b"PNG");
        let (w, h, back) = decode_png(&bytes).unwrap();
        assert_eq!((w, h), (5, 3));
        assert_eq!(back, px);
    }

    #[test]
    fn centre_square_keeps_the_middle() {
        // 4 x 2, each pixel its x in red.
        let px: Vec<u8> = (0..2)
            .flat_map(|_| (0..4u8).flat_map(|x| [x, 0, 0, 255]))
            .collect();
        let (side, sq) = centre_square(4, 2, &px);
        assert_eq!(side, 2);
        assert_eq!(sq.chunks(4).map(|p| p[0]).collect::<Vec<_>>(), [1, 2, 1, 2]);
        // Tall: the middle rows.
        let px: Vec<u8> = (0..4u8).flat_map(|y| [y, 0, 0, 255]).collect();
        let (side, sq) = centre_square(1, 4, &px);
        assert_eq!((side, sq[0]), (1, 1));
    }

    #[test]
    fn jpeg_is_rgb_and_decodes() {
        use zune_jpeg::JpegDecoder;
        let px: Vec<u8> = (0..6 * 4)
            .flat_map(|i| [i as u8 * 9, 80, 200, 255])
            .collect();
        let bytes = encode_jpeg(6, 4, &px);
        assert_eq!(&bytes[..3], [0xFF, 0xD8, 0xFF]);
        let mut dec = JpegDecoder::new(&bytes);
        dec.decode_headers().unwrap();
        let info = dec.info().unwrap();
        assert_eq!((info.width, info.height, info.components), (6, 4, 3));
        assert_eq!(dec.decode().unwrap().len(), 6 * 4 * 3);
    }

    #[test]
    fn picture_format_by_extension_then_filter() {
        use PictureFormat::{Jpeg, Png};
        let f = |p: &str, fl| picture_format_for(Path::new(p), fl);
        let jpg = Some("JPEG picture (*.jpg, *.jpeg)");
        let png = Some("PNG picture (*.png)");
        // The extension wins, in any case.
        assert_eq!(f("a.png", None), (Png, "a.png".into()));
        assert_eq!(f("a.jpg", None), (Jpeg, "a.jpg".into()));
        assert_eq!(f("a.JPEG", None), (Jpeg, "a.JPEG".into()));
        assert_eq!(f("a.jpg", png), (Jpeg, "a.jpg".into()));
        assert_eq!(f("a.jpeg", jpg), (Jpeg, "a.jpeg".into()));
        // None: the filter decides, else PNG.
        assert_eq!(f("a", None), (Png, "a.png".into()));
        assert_eq!(f("a", png), (Png, "a.png".into()));
        assert_eq!(f("a", jpg), (Jpeg, "a.jpg".into()));
        // As R33: the JPEG filter, chosen, turns the suggested `.png`
        // into `.jpg`.
        assert_eq!(f("Scene.png", jpg), (Jpeg, "Scene.jpg".into()));
        assert_eq!(f("Scene.PNG", jpg), (Jpeg, "Scene.jpg".into()));
        // Any other extension stays PNG, as named.
        assert_eq!(f("a.xyz", None), (Png, "a.xyz".into()));
        assert_eq!(f("a.xyz", jpg), (Png, "a.xyz".into()));
    }
}
