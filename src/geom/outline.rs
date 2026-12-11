//! 2D outlines from text and SVG files, normalised for extrusion.

use std::process::Command;
use std::sync::{Arc, OnceLock};

use glam::Vec2;
use resvg::usvg;
use usvg::tiny_skia_path::{self, PathSegment};

use crate::scene::text::{Align, TextSpec};

/// A closed contour; the last point is not repeated.
pub type Contour = Vec<Vec2>;

/// Contours ready to extrude. After [`normalise`], outer contours run
/// counter-clockwise and holes clockwise, by nesting depth (even = outer).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub contours: Vec<Contour>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgProblem {
    NothingFilled,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SvgOutline {
    pub outline: Outline,
    /// Some paths had strokes, which are left out.
    pub dropped_strokes: bool,
}

const SAME_POINT: f32 = 1e-5;
const MIN_AREA: f32 = 1e-7;
/// Text curve flatness, em.
const TEXT_TOLERANCE: f32 = 0.002;
/// SVG curve flatness, as a share of the larger bounding side.
const SVG_TOLERANCE: f32 = 0.001;
/// Logos are fitted so their longer side is this long.
const LOGO_SIZE: f32 = 2.0;

/// Drops repeated points and degenerate contours, then orients each contour
/// by how deeply it nests: outers counter-clockwise, holes clockwise.
pub fn normalise(contours: Vec<Contour>) -> Outline {
    let mut contours: Vec<Contour> = contours.into_iter().filter_map(clean).collect();
    let boxes: Vec<(Vec2, Vec2)> = contours.iter().map(|c| bounds(c.iter())).collect();
    let depths: Vec<usize> = (0..contours.len())
        .map(|i| {
            let p = contours[i][0];
            (0..contours.len())
                .filter(|&j| {
                    let (lo, hi) = boxes[j];
                    j != i && p.cmpge(lo).all() && p.cmple(hi).all() && contains(&contours[j], p)
                })
                .count()
        })
        .collect();
    for (c, depth) in contours.iter_mut().zip(depths) {
        if (signed_area(c) > 0.0) != (depth % 2 == 0) {
            c.reverse();
        }
    }
    Outline { contours }
}

fn clean(contour: Contour) -> Option<Contour> {
    let mut out: Contour = Vec::with_capacity(contour.len());
    for p in contour {
        if out.last().is_none_or(|q| q.distance(p) >= SAME_POINT) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].distance(out[out.len() - 1]) < SAME_POINT {
        out.pop();
    }
    (out.len() >= 3 && signed_area(&out).abs() >= MIN_AREA).then_some(out)
}

fn signed_area(c: &[Vec2]) -> f32 {
    let n = c.len();
    (0..n).map(|i| c[i].perp_dot(c[(i + 1) % n])).sum::<f32>() * 0.5
}

/// Even-odd point-in-polygon test.
fn contains(c: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    let mut j = c.len() - 1;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn bounds<'a>(points: impl Iterator<Item = &'a Vec2>) -> (Vec2, Vec2) {
    points.fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    )
}

/// Turns curves into straight runs, no further than `tol` from the curve.
struct Flattener {
    tol: f32,
    start: Vec2,
    last: Vec2,
    cur: Contour,
    out: Vec<Contour>,
}

impl Flattener {
    fn new(tol: f32) -> Self {
        Flattener {
            tol,
            start: Vec2::ZERO,
            last: Vec2::ZERO,
            cur: Vec::new(),
            out: Vec::new(),
        }
    }

    fn move_to(&mut self, p: Vec2) {
        self.close();
        self.start = p;
        self.last = p;
    }

    fn push(&mut self, p: Vec2) {
        if self.cur.is_empty() {
            self.cur.push(self.last);
        }
        self.cur.push(p);
        self.last = p;
    }

    /// Uniform subdivision: n = ceil(sqrt(len / tol)), 1..=64, where len is
    /// the control polygon's length (never shorter than the chord).
    fn steps(&self, len: f32) -> usize {
        ((len / self.tol).sqrt().ceil() as usize).clamp(1, 64)
    }

    fn quad_to(&mut self, c: Vec2, p: Vec2) {
        let a = self.last;
        let n = self.steps(a.distance(c) + c.distance(p));
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.push(a * (u * u) + c * (2.0 * u * t) + p * (t * t));
        }
    }

    fn cubic_to(&mut self, c1: Vec2, c2: Vec2, p: Vec2) {
        let a = self.last;
        let n = self.steps(a.distance(c1) + c1.distance(c2) + c2.distance(p));
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.push(
                a * (u * u * u) + c1 * (3.0 * u * u * t) + c2 * (3.0 * u * t * t) + p * (t * t * t),
            );
        }
    }

    fn close(&mut self) {
        if !self.cur.is_empty() {
            self.out.push(std::mem::take(&mut self.cur));
        }
        self.last = self.start;
    }

    fn finish(mut self) -> Vec<Contour> {
        self.close();
        self.out
    }
}

/// Collects one glyph's outline, placed at `at` (font units).
struct GlyphPen {
    at: Vec2,
    flat: Flattener,
}

impl ttf_parser::OutlineBuilder for GlyphPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flat.move_to(self.at + Vec2::new(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.flat.push(self.at + Vec2::new(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let at = self.at;
        self.flat
            .quad_to(at + Vec2::new(x1, y1), at + Vec2::new(x, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let at = self.at;
        self.flat.cubic_to(
            at + Vec2::new(x1, y1),
            at + Vec2::new(x2, y2),
            at + Vec2::new(x, y),
        );
    }
    fn close(&mut self) {
        self.flat.close();
    }
}

fn shared_fonts() -> &'static Arc<fontdb::Database> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
}

/// The system fonts, loaded once.
pub fn fonts() -> &'static fontdb::Database {
    shared_fonts()
}

/// Installed font families, sorted, without repeats.
pub fn families() -> Vec<String> {
    let mut names: Vec<String> = fonts()
        .faces()
        .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The installed family named `family`, ignoring case.
fn installed(family: &str) -> Option<String> {
    fonts()
        .faces()
        .flat_map(|f| f.families.iter())
        .find(|(name, _)| name.eq_ignore_ascii_case(family))
        .map(|(name, _)| name.clone())
}

/// The family fontconfig calls `sans-serif`, asked once. fontdb's own
/// reading of the fontconfig aliases can name a family that isn't installed.
fn sans_serif() -> &'static str {
    static SANS: OnceLock<String> = OnceLock::new();
    SANS.get_or_init(|| {
        Command::new("fc-match")
            .args(["-f", "%{family[0]}", "sans-serif"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|name| installed(&name))
            .or_else(|| installed(fonts().family_name(&fontdb::Family::SansSerif)))
            .or_else(|| families().into_iter().next())
            .unwrap_or_default()
    })
}

/// The family actually used for `family`, and whether it was the one asked
/// for. `""` means the sans-serif family and counts as found.
pub fn resolve_family(family: &str) -> (String, bool) {
    if family.is_empty() {
        return (sans_serif().to_string(), true);
    }
    match installed(family) {
        Some(name) => (name, true),
        None => (sans_serif().to_string(), false),
    }
}

/// The text's outline in em, centred on its bounding box.
pub fn text_outline(spec: &TextSpec) -> Outline {
    let (family, _) = resolve_family(&spec.font);
    let db = fonts();
    let query = fontdb::Query {
        families: &[fontdb::Family::Name(&family)],
        weight: if spec.bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        stretch: fontdb::Stretch::Normal,
        style: if spec.italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
    };
    let contours = db
        .query(&query)
        .and_then(|id| db.with_face_data(id, |data, index| lay_out(data, index, spec)))
        .flatten()
        .unwrap_or_default();
    let (lo, hi) = bounds(contours.iter().flatten());
    let mid = (lo + hi) * 0.5;
    Outline {
        contours: contours
            .into_iter()
            .map(|c| c.into_iter().map(|p| p - mid).collect())
            .collect(),
    }
}

/// Shapes and places every line; contours come out in em, not yet centred.
fn lay_out(data: &[u8], index: u32, spec: &TextSpec) -> Option<Vec<Contour>> {
    let face = rustybuzz::Face::from_slice(data, index)?;
    let upem = face.units_per_em() as f32;
    let line_height = (face.ascender() as f32 - face.descender() as f32 + face.line_gap() as f32)
        * spec.line_spacing;
    let gap = spec.spacing * upem;
    let mut out = Vec::new();
    for (row, line) in spec.text.split('\n').enumerate() {
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(line.trim_end_matches('\r'));
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&face, &[], buffer);
        let mut pen = 0.0;
        let mut placed = Vec::new();
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            if info.glyph_id == 0 {
                continue; // .notdef: the font has no such glyph
            }
            let at = Vec2::new(pen + pos.x_offset as f32, pos.y_offset as f32);
            placed.push((ttf_parser::GlyphId(info.glyph_id as u16), at));
            pen += pos.x_advance as f32 + gap;
        }
        if placed.is_empty() {
            continue;
        }
        let width = pen - gap; // spacing after the last glyph isn't geometry
        let shift = Vec2::new(
            match spec.align {
                Align::Left => 0.0,
                Align::Center => -width * 0.5,
                Align::Right => -width,
            },
            -(row as f32) * line_height,
        );
        for (glyph, at) in placed {
            let mut pen = GlyphPen {
                at: at + shift,
                flat: Flattener::new(TEXT_TOLERANCE * upem),
            };
            if face.outline_glyph(glyph, &mut pen).is_none() {
                continue;
            }
            let em: Vec<Contour> = pen
                .flat
                .finish()
                .into_iter()
                .map(|c| c.into_iter().map(|p| p / upem).collect())
                .collect();
            out.extend(normalise(em).contours);
        }
    }
    Some(out)
}

/// Every filled path of an SVG, y flipped, fitted so the longer side is 2
/// and centred.
pub fn svg_outline(bytes: &[u8]) -> Result<SvgOutline, SvgProblem> {
    let opt = usvg::Options {
        fontdb: shared_fonts().clone(),
        // Pictures inside the SVG are ignored; never read files for them.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(bytes, &opt).map_err(|_| SvgProblem::Unreadable)?;
    let mut paths = Vec::new();
    let mut dropped_strokes = false;
    filled_paths(tree.root(), &mut paths, &mut dropped_strokes);

    // Pre-fit by the control-point bounds so the tolerance and the
    // clean-up thresholds work in logo units; refit exactly afterwards.
    let (lo, hi) = paths.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| {
            let b = p.bounds();
            (
                lo.min(Vec2::new(b.left(), b.top())),
                hi.max(Vec2::new(b.right(), b.bottom())),
            )
        },
    );
    let side = (hi - lo).max_element();
    if !(side.is_finite() && side > 0.0) {
        return Err(SvgProblem::NothingFilled);
    }
    let mid = (lo + hi) * 0.5;
    let scale = LOGO_SIZE / side;
    let map = |p: tiny_skia_path::Point| Vec2::new(p.x - mid.x, mid.y - p.y) * scale;

    let mut contours = Vec::new();
    for path in &paths {
        let mut flat = Flattener::new(SVG_TOLERANCE * LOGO_SIZE);
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(p) => flat.move_to(map(p)),
                PathSegment::LineTo(p) => flat.push(map(p)),
                PathSegment::QuadTo(c, p) => flat.quad_to(map(c), map(p)),
                PathSegment::CubicTo(c1, c2, p) => flat.cubic_to(map(c1), map(c2), map(p)),
                PathSegment::Close => flat.close(),
            }
        }
        contours.extend(normalise(flat.finish()).contours);
    }

    let (lo, hi) = bounds(contours.iter().flatten());
    let side = (hi - lo).max_element();
    if contours.is_empty() || side <= 0.0 {
        return Err(SvgProblem::NothingFilled);
    }
    let mid = (lo + hi) * 0.5;
    let scale = LOGO_SIZE / side;
    let contours = contours
        .into_iter()
        .map(|c| c.into_iter().map(|p| (p - mid) * scale).collect())
        .collect();
    Ok(SvgOutline {
        outline: Outline { contours },
        dropped_strokes,
    })
}

/// Every visible filled path under `group`, in absolute coordinates.
fn filled_paths(group: &usvg::Group, out: &mut Vec<tiny_skia_path::Path>, strokes: &mut bool) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => filled_paths(g, out, strokes),
            usvg::Node::Text(t) => filled_paths(t.flattened(), out, strokes),
            usvg::Node::Path(p) if p.is_visible() => {
                *strokes |= p.stroke().is_some();
                if p.fill().is_some() {
                    out.extend(p.data().clone().transform(p.abs_transform()));
                }
            }
            usvg::Node::Path(_) | usvg::Node::Image(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(c: &Contour) -> f32 {
        let mut a = 0.0;
        for i in 0..c.len() {
            let p = c[i];
            let q = c[(i + 1) % c.len()];
            a += p.x * q.y - q.x * p.y;
        }
        a * 0.5
    }

    fn bounds(o: &Outline) -> (Vec2, Vec2) {
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = Vec2::splat(f32::NEG_INFINITY);
        for p in o.contours.iter().flatten() {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        (lo, hi)
    }

    fn inter(text: &str) -> TextSpec {
        TextSpec {
            text: text.to_string(),
            font: "Inter".to_string(),
            bold: true,
            ..TextSpec::default()
        }
    }

    fn square(lo: f32, hi: f32) -> Contour {
        vec![
            Vec2::new(lo, lo),
            Vec2::new(hi, lo),
            Vec2::new(hi, hi),
            Vec2::new(lo, hi),
        ]
    }

    #[test]
    fn normalise_orients_by_nesting() {
        let mut outer = square(-1.0, 1.0);
        outer.reverse(); // clockwise
        let inner = square(-0.5, 0.5); // counter-clockwise
        let o = normalise(vec![outer, inner]);
        assert_eq!(o.contours.len(), 2);
        let big = o
            .contours
            .iter()
            .find(|c| c.iter().any(|p| p.x < -0.9))
            .unwrap();
        let small = o
            .contours
            .iter()
            .find(|c| c.iter().all(|p| p.x > -0.9))
            .unwrap();
        assert!(area(big) > 0.0);
        assert!(area(small) < 0.0);
    }

    #[test]
    fn normalise_drops_duplicates_and_slivers() {
        let mut dup = square(0.0, 1.0);
        dup.insert(1, Vec2::new(0.0, 0.0));
        dup.push(Vec2::new(0.0, 0.0)); // repeated first point
        let sliver = vec![Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)];
        let two = vec![Vec2::ZERO, Vec2::X];
        let o = normalise(vec![dup, sliver, two]);
        assert_eq!(o.contours.len(), 1);
        assert_eq!(o.contours[0].len(), 4);
    }

    #[test]
    fn text_o_has_hole() {
        let o = text_outline(&inter("O"));
        assert_eq!(o.contours.len(), 2);
        let pos = o.contours.iter().filter(|c| area(c) > 0.0).count();
        let neg = o.contours.iter().filter(|c| area(c) < 0.0).count();
        assert_eq!((pos, neg), (1, 1));
    }

    #[test]
    fn text_is_centred_em_units() {
        let (lo, hi) = bounds(&text_outline(&inter("Hi")));
        let c = (lo + hi) * 0.5;
        assert!(c.length() < 1e-3, "centre {c}");
        let h = hi.y - lo.y;
        assert!((0.6..0.8).contains(&h), "height {h}");
    }

    #[test]
    fn two_lines_align() {
        let mut spec = inter("I\nIIII");
        let split = |o: &Outline| {
            let (lo, hi) = bounds(o);
            let mid = (lo.y + hi.y) * 0.5;
            let top: Vec<&Contour> = o.contours.iter().filter(|c| c[0].y > mid).collect();
            let bot: Vec<&Contour> = o.contours.iter().filter(|c| c[0].y < mid).collect();
            let ext = |cs: &[&Contour]| {
                let xs = cs.iter().flat_map(|c| c.iter().map(|p| p.x));
                xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| {
                    (a.min(x), b.max(x))
                })
            };
            assert_eq!((top.len(), bot.len()), (1, 4));
            (ext(&top), ext(&bot))
        };
        spec.align = Align::Left;
        let (top, bot) = split(&text_outline(&spec));
        assert!((top.0 - bot.0).abs() < 1e-4, "{top:?} {bot:?}");
        spec.align = Align::Right;
        let (top, bot) = split(&text_outline(&spec));
        assert!((top.1 - bot.1).abs() < 1e-4, "{top:?} {bot:?}");
    }

    #[test]
    fn spacing_widens() {
        let mut spec = inter("AB");
        let w = |s: &TextSpec| {
            let (lo, hi) = bounds(&text_outline(s));
            hi.x - lo.x
        };
        let plain = w(&spec);
        spec.spacing = 0.5;
        let wide = w(&spec);
        assert!((wide - plain - 0.5).abs() < 0.01, "{plain} {wide}");
    }

    #[test]
    fn missing_glyphs_are_skipped() {
        let a = text_outline(&inter("A")).contours.len();
        assert!(a > 0);
        assert_eq!(text_outline(&inter("A😀")).contours.len(), a);
    }

    #[test]
    fn blank_text_is_empty_mesh() {
        assert!(text_outline(&inter("  \n ")).contours.is_empty());
    }

    #[test]
    fn unknown_family_falls_back() {
        let (used, found) = resolve_family("No Such Font 123");
        assert!(!found);
        assert!(!used.is_empty());
        assert!(resolve_family("").1);
        assert_eq!(resolve_family("inter"), ("Inter".to_string(), true));
        let fams = families();
        assert!(fams.contains(&"Inter".to_string()));
        assert!(fams.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn svg_transform_and_holes() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <g transform="translate(50 0)">
              <path fill="black" fill-rule="evenodd"
                d="M0 0 H40 V20 H0 Z M10 5 H30 V15 H10 Z"/>
            </g>
        </svg>"#;
        let s = svg_outline(svg).unwrap();
        assert!(!s.dropped_strokes);
        let o = &s.outline;
        assert_eq!(o.contours.len(), 2);
        let signs: Vec<bool> = o.contours.iter().map(|c| area(c) > 0.0).collect();
        assert_ne!(signs[0], signs[1]);
        let (lo, hi) = bounds(o);
        let size = hi - lo;
        assert!((size.max_element() - 2.0).abs() < 1e-4, "{size}");
        assert!((size.y - 1.0).abs() < 1e-4, "{size}");
        assert!(((lo + hi) * 0.5).length() < 1e-4);
        // Net area is the 2×1 outer less the hole, a quarter of it.
        let total: f32 = o.contours.iter().map(area).sum();
        assert!((total - 2.0 * 1.0 * 0.75).abs() < 1e-3, "{total}");
    }

    #[test]
    fn svg_group_transform_is_applied() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <g transform="translate(50 0) scale(1 4)">
              <rect width="10" height="10" fill="black"/>
            </g>
        </svg>"#;
        let (lo, hi) = bounds(&svg_outline(svg).unwrap().outline);
        let size = hi - lo;
        assert!((size - Vec2::new(0.5, 2.0)).length() < 1e-4, "{size}");
    }

    #[test]
    fn sans_serif_follows_fontconfig() {
        let (used, found) = resolve_family("");
        assert!(found);
        assert!(families().contains(&used), "{used}");
        let fc = std::process::Command::new("fc-match")
            .args(["-f", "%{family[0]}", "sans-serif"])
            .output()
            .unwrap();
        assert_eq!(used, String::from_utf8(fc.stdout).unwrap());
    }

    #[test]
    fn svg_stroke_only_is_reported() {
        let line = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <line x1="0" y1="0" x2="10" y2="10" stroke="black"/>
        </svg>"#;
        assert_eq!(svg_outline(line), Err(SvgProblem::NothingFilled));
        let both = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <rect x="1" y="1" width="4" height="4" fill="red"/>
            <line x1="0" y1="0" x2="10" y2="10" stroke="black"/>
        </svg>"#;
        let s = svg_outline(both).unwrap();
        assert!(s.dropped_strokes);
        assert_eq!(s.outline.contours.len(), 1);
    }

    #[test]
    fn svg_garbage_is_unreadable() {
        assert_eq!(svg_outline(b"not svg"), Err(SvgProblem::Unreadable));
    }
}
