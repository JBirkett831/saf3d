//! Extrusion: closed, bevelled solids built from 2D outlines.
//!
//! Each contour becomes a stack of rings, from the back face through the
//! back bevel, along the wall and through the front bevel to the front face.
//! Rings are joined by quad strips; the two faces are filled with lyon.

use glam::{Vec2, Vec3};
use lyon_tessellation::math::point;
use lyon_tessellation::path::Path;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers, VertexSource,
};

use super::outline::{Contour, Outline, contains, signed_area};
use crate::mesh::Mesh;
use crate::scene::text::{Bevel, BevelStyle};

const MIN_DEPTH: f32 = 0.01;
const MAX_DEPTH: f32 = 5.0;
const MAX_BEVEL: f32 = 0.2;
/// The two bevels together use at most this share of the depth.
const BEVEL_SHARE: f32 = 0.9;
const MAX_MITER: f32 = 2.0;
/// A vertex moves at most this share of its distance to the nearest edge
/// it could run into, so thin strokes never turn inside out.
const ROOM: f32 = 0.45;
/// Inset ring edges closer than this count as touching.
const NEAR: f32 = 1e-4;
/// Smaller insets than this are dropped.
const MIN_ROOM: f32 = 1e-4;
/// Edges whose inward normal is within 60° of a vertex's are ones it moves
/// along with rather than toward (cos 60°).
const FACING: f32 = 0.5;
/// Contour corners turning more than 30° are shaded sharp (cos 30°).
const SMOOTH: f32 = 0.866_025_4;

/// The outline as a closed solid filling z ∈ [−depth/2, depth/2], front
/// facing +z, with a bevel on each face. Triangles wind counter-clockwise
/// seen from outside and normals point out. Depth is clamped to 0.01..5 and
/// each bevel to 0..0.2, and the bevels shrink together to fit 0.9 × depth.
/// Where the outline is too thin or too tightly curved for the bevel, the
/// bevel narrows there rather than turning the solid inside out.
pub fn extrude(outline: &Outline, depth: f32, front: Bevel, back: Bevel) -> Mesh {
    let mut mesh = Mesh::default();
    let contours: Vec<&Contour> = outline.contours.iter().filter(|c| c.len() >= 3).collect();
    if contours.is_empty() {
        return mesh;
    }
    let depth = clamp(depth, MIN_DEPTH, MAX_DEPTH);
    let (mut fs, mut bs) = (bevel_size(front), bevel_size(back));
    if fs + bs > BEVEL_SHARE * depth {
        let k = BEVEL_SHARE * depth / (fs + bs);
        fs *= k;
        bs *= k;
    }
    let h = depth * 0.5;
    let round = |b: Bevel, size: f32| b.style == BevelStyle::Round && size > 0.0;
    let rings: Vec<Ring> = profile(back.style, bs)
        .into_iter()
        .rev()
        .map(|(inset, from_face)| Ring {
            inset,
            z: -h + from_face,
            smooth: round(back, bs),
        })
        .chain(
            profile(front.style, fs)
                .into_iter()
                .map(|(inset, from_face)| Ring {
                    inset,
                    z: h - from_face,
                    smooth: round(front, fs),
                }),
        )
        .collect();

    let solids = solids(&contours);
    let insets: Vec<f32> = rings.iter().map(|r| r.inset).collect();
    let corners = rooms(&contours, &solids, &insets);
    let mut front_faces = Vec::with_capacity(contours.len());
    let mut back_faces = Vec::with_capacity(contours.len());
    for (contour, corners) in contours.iter().zip(&corners) {
        let xy: Vec<Vec<Vec2>> = rings
            .iter()
            .map(|r| {
                contour
                    .iter()
                    .zip(corners)
                    .map(|(p, k)| *p + k.miter * r.inset.min(k.room))
                    .collect()
            })
            .collect();
        walls(&mut mesh, &rings, &xy, corners);
        back_faces.push(xy[0].clone());
        front_faces.push(xy[rings.len() - 1].clone());
    }
    for solid in &solids {
        face(
            &mut mesh,
            solid.iter().map(|&c| &front_faces[c][..]),
            h,
            true,
        );
        face(
            &mut mesh,
            solid.iter().map(|&c| &back_faces[c][..]),
            -h,
            false,
        );
    }
    mesh
}

struct Ring {
    inset: f32,
    z: f32,
    /// Shaded smooth across this ring (inside a round bevel).
    smooth: bool,
}

struct Corner {
    /// Inward offset for an inset of 1.
    miter: Vec2,
    /// The most inset this corner takes.
    room: f32,
    /// Shaded smooth across this corner.
    smooth: bool,
    /// Outward, flat: the fallback normal.
    out: Vec2,
}

fn bevel_size(b: Bevel) -> f32 {
    match b.style {
        BevelStyle::Flat => 0.0,
        _ => clamp(b.size, 0.0, MAX_BEVEL),
    }
}

/// As `f32::clamp`, with NaN taken as `lo`.
fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_nan() { lo } else { x.clamp(lo, hi) }
}

/// (inset, z from the face) points from the wall to the face.
fn profile(style: BevelStyle, b: f32) -> Vec<(f32, f32)> {
    if b <= 0.0 {
        return vec![(0.0, 0.0)];
    }
    match style {
        BevelStyle::Flat => vec![(0.0, 0.0)],
        BevelStyle::Chisel => vec![(0.0, b), (b, 0.0)],
        BevelStyle::Round => (0..=6)
            .map(|k| match k {
                0 => (0.0, b),
                6 => (b, 0.0),
                _ => {
                    let t = (k as f32 * 15.0).to_radians();
                    (b * (1.0 - t.cos()), b * (1.0 - t.sin()))
                }
            })
            .collect(),
        BevelStyle::Step => vec![
            (0.0, b),
            (b * 0.5, b),
            (b * 0.5, b * 0.5),
            (b, b * 0.5),
            (b, 0.0),
        ],
    }
}

struct Edge {
    a: Vec2,
    b: Vec2,
    /// Unit left normal: into the solid.
    inward: Vec2,
    lo: Vec2,
    hi: Vec2,
    /// Global vertex numbers of the ends.
    ends: [usize; 2],
}

/// Miter, room and shading for every vertex of every contour, with rooms
/// that keep every ring at the given insets from crossing itself.
fn rooms(contours: &[&Contour], solids: &[Vec<usize>], insets: &[f32]) -> Vec<Vec<Corner>> {
    let mut insets: Vec<f32> = insets.iter().copied().filter(|&i| i > 0.0).collect();
    insets.sort_by(f32::total_cmp);
    insets.dedup();
    let mut corners = corners(contours, insets.last().copied().unwrap_or(0.0));
    untangle(contours, &mut corners, solids, &insets);
    corners
}

/// Miter, room and shading for every vertex of every contour.
fn corners(contours: &[&Contour], max_bevel: f32) -> Vec<Vec<Corner>> {
    let mut all: Vec<Corner> = Vec::new();
    let mut edges: Vec<Edge> = Vec::new();
    for pts in contours {
        let (n, first) = (pts.len(), all.len());
        for i in 0..n {
            let p = pts[i];
            let (e0, e1) = (p - pts[(i + n - 1) % n], pts[(i + 1) % n] - p);
            let (d0, d1) = (e0.normalize_or_zero(), e1.normalize_or_zero());
            let (n0, n1) = (d0.perp(), d1.perp());
            // A hairpin has no bisector: back along the spike.
            let dir = (n0 + n1).try_normalize().unwrap_or(-d0);
            let miter = dir / dir.dot(n0).max(1.0 / MAX_MITER);
            // The neighbouring edges mustn't shrink past zero length.
            let mut room = f32::INFINITY;
            for (len, along) in [(e0.length(), -d0), (e1.length(), d1)] {
                let s = miter.dot(along);
                if s > 0.0 {
                    room = room.min(ROOM * len / s);
                }
            }
            all.push(Corner {
                miter,
                room,
                smooth: d0.dot(d1) >= SMOOTH,
                out: -dir,
            });
            let b = pts[(i + 1) % n];
            edges.push(Edge {
                a: p,
                b,
                inward: e1.perp().normalize_or_zero(),
                lo: p.min(b),
                hi: p.max(b),
                ends: [first + i, first + (i + 1) % n],
            });
        }
    }

    // Nor may a vertex and an edge it faces close more than ROOM of the gap
    // each: the vertex moving, or the edge's ends moving (which carry the
    // whole edge along). Pairs that only move apart don't count.
    let reach = max_bevel * MAX_MITER / ROOM;
    if reach > 0.0 {
        edges.sort_by(|e, f| e.lo.x.total_cmp(&f.lo.x));
        let wide = edges.iter().map(|e| e.hi.x - e.lo.x).fold(0.0, f32::max);
        let points: Vec<Vec2> = contours.iter().flat_map(|c| c.iter().copied()).collect();
        for (v, &p) in points.iter().enumerate() {
            let dir = -all[v].out;
            let from = edges.partition_point(|e| e.lo.x < p.x - reach - wide);
            for e in &edges[from..] {
                if e.lo.x > p.x + reach {
                    break;
                }
                if e.hi.x < p.x - reach
                    || e.lo.y > p.y + reach
                    || e.hi.y < p.y - reach
                    || e.ends.contains(&v)
                    || e.inward.dot(dir) >= FACING
                {
                    continue;
                }
                // Back to back across open air: neither moves toward the other.
                let c = closest_point(p, e.a, e.b);
                if (c - p).dot(dir) <= 0.0 && (p - c).dot(e.inward) <= 0.0 {
                    continue;
                }
                let gap = ROOM * p.distance(c);
                for w in [v, e.ends[0], e.ends[1]] {
                    let k = &mut all[w];
                    k.room = k.room.min(gap / k.miter.length());
                }
            }
        }
    }

    for k in &mut all {
        k.room = visible(k.room);
    }
    let mut all = all.into_iter();
    contours
        .iter()
        .map(|c| all.by_ref().take(c.len()).collect())
        .collect()
}

/// Last resort where the room rules fall short (tight curves that turn
/// gradually): wherever two edges of one solid's inset ring cross, their
/// ends take half the inset, until no ring of the solid crosses.
fn untangle(
    contours: &[&Contour],
    corners: &mut [Vec<Corner>],
    solids: &[Vec<usize>],
    insets: &[f32],
) {
    const PASSES: usize = 16;
    for solid in solids {
        for _ in 0..PASSES {
            let mut crossed: Vec<(usize, usize, f32)> = Vec::new();
            for &inset in insets {
                let at = |c: usize, i: usize| {
                    let k = &corners[c][i];
                    contours[c][i] + k.miter * inset.min(k.room)
                };
                let edges = crossings(solid, contours, at);
                crossed.extend(edges.into_iter().map(|(c, i)| (c, i, inset)));
            }
            if crossed.is_empty() {
                break;
            }
            for (c, i, inset) in crossed {
                let n = contours[c].len();
                for v in [i, (i + 1) % n] {
                    let k = &mut corners[c][v];
                    k.room = visible(k.room.min(inset) * 0.5);
                }
            }
        }
    }
}

/// Edges (contour, start vertex) of one solid's ring, placed by `at`, that
/// cross another of its edges.
fn crossings(
    solid: &[usize],
    contours: &[&Contour],
    at: impl Fn(usize, usize) -> Vec2,
) -> Vec<(usize, usize)> {
    struct Seg {
        c: usize,
        i: usize,
        a: Vec2,
        b: Vec2,
        lo: Vec2,
        hi: Vec2,
    }
    let mut segs: Vec<Seg> = Vec::new();
    for &c in solid {
        let n = contours[c].len();
        let ring: Vec<Vec2> = (0..n).map(|i| at(c, i)).collect();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            segs.push(Seg {
                c,
                i,
                a,
                b,
                lo: a.min(b),
                hi: a.max(b),
            });
        }
    }
    segs.sort_by(|s, t| s.lo.x.total_cmp(&t.lo.x));
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    let mut out = Vec::new();
    for (k, s) in segs.iter().enumerate() {
        for t in &segs[k + 1..] {
            if t.lo.x > s.hi.x + NEAR {
                break;
            }
            let n = contours[s.c].len();
            let adjacent = s.c == t.c && ((s.i + 1) % n == t.i || (t.i + 1) % n == s.i);
            if t.lo.y > s.hi.y + NEAR || t.hi.y < s.lo.y - NEAR || adjacent {
                continue;
            }
            let cross = side(s.a, s.b, t.a) * side(s.a, s.b, t.b) < 0.0
                && side(t.a, t.b, s.a) * side(t.a, t.b, s.b) < 0.0;
            let near = segment_distance(s.a, t.a, t.b)
                .min(segment_distance(s.b, t.a, t.b))
                .min(segment_distance(t.a, s.a, s.b))
                .min(segment_distance(t.b, s.a, s.b))
                < NEAR;
            if cross || near {
                out.push((s.c, s.i));
                out.push((t.c, t.i));
            }
        }
    }
    out
}

/// Rooms too small to see are none, rather than vertices a hair apart.
fn visible(room: f32) -> f32 {
    if room < MIN_ROOM { 0.0 } else { room }
}

fn closest_point(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    a + ab * t
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    p.distance(closest_point(p, a, b))
}

/// Quad strips joining each ring of one contour to the next.
fn walls(mesh: &mut Mesh, rings: &[Ring], xy: &[Vec<Vec2>], corners: &[Corner]) {
    let (nr, n) = (rings.len(), corners.len());
    let at = |r: usize, i: usize| xy[r][i].extend(rings[r].z);
    // Strip s joins ring s to ring s + 1; quad (s, e) spans edge e → e + 1.
    let flat: Vec<Vec3> = (0..nr - 1)
        .flat_map(|s| {
            (0..n).map(move |e| {
                let j = (e + 1) % n;
                (at(s + 1, j) - at(s, e))
                    .cross(at(s + 1, e) - at(s, j))
                    .normalize_or_zero()
            })
        })
        .collect();

    // A vertex per ring, contour vertex, strip side (below or above) and
    // edge side (before or after), shared where shading is smooth.
    let slot = |r: usize, i: usize, below: bool, after: bool| {
        ((r * n + i) * 2 + below as usize) * 2 + after as usize
    };
    let mut table = vec![0u32; nr * n * 4];
    for (r, ring) in rings.iter().enumerate() {
        for (i, corner) in corners.iter().enumerate() {
            let prev = (i + n - 1) % n;
            // (strips first..=last, edges either side) averaged, and the vertex.
            let mut made: Vec<([usize; 4], u32)> = Vec::with_capacity(4);
            for (below, after) in [(true, false), (true, true), (false, false), (false, true)] {
                let Some(strip) = (if below {
                    r.checked_sub(1)
                } else {
                    (r + 1 < nr).then_some(r)
                }) else {
                    continue;
                };
                let strips = if ring.smooth {
                    (r.saturating_sub(1), r.min(nr - 2))
                } else {
                    (strip, strip)
                };
                let edges = match (corner.smooth, after) {
                    (true, _) => (prev, i),
                    (false, true) => (i, i),
                    (false, false) => (prev, prev),
                };
                let key = [strips.0, strips.1, edges.0, edges.1];
                let v = match made.iter().find(|m| m.0 == key) {
                    Some(m) => m.1,
                    None => {
                        let mut sum = Vec3::ZERO;
                        for s in strips.0..=strips.1 {
                            sum += flat[s * n + edges.0] + flat[s * n + edges.1];
                        }
                        let mut normal = sum.normalize_or(corner.out.extend(0.0));
                        if ring.smooth && (r == 0 || r == nr - 1) {
                            // Round bevels meet the face tangentially.
                            let face = if r == 0 { Vec3::NEG_Z } else { Vec3::Z };
                            normal = (normal + face).normalize_or(face);
                        }
                        mesh.pos.push(at(r, i));
                        mesh.normal.push(normal);
                        let v = (mesh.pos.len() - 1) as u32;
                        made.push((key, v));
                        v
                    }
                };
                table[slot(r, i, below, after)] = v;
            }
        }
    }

    for s in 0..nr - 1 {
        for e in 0..n {
            let j = (e + 1) % n;
            let a_lo = table[slot(s, e, false, true)];
            let b_lo = table[slot(s, j, false, false)];
            let b_hi = table[slot(s + 1, j, true, false)];
            let a_hi = table[slot(s + 1, e, true, true)];
            quad(mesh, [a_lo, b_lo, b_hi, a_hi]);
        }
    }
}

/// Splits the quad along whichever diagonal lies inside it: where unequal
/// insets leave a quad non-convex, the other one would fold a triangle over.
fn quad(mesh: &mut Mesh, [a, b, c, d]: [u32; 4]) {
    let p = |i: u32| mesh.pos[i as usize];
    let n = (p(c) - p(a)).cross(p(d) - p(b));
    let worst = |t: [[u32; 3]; 2]| {
        t.map(|[i, j, k]| (p(j) - p(i)).cross(p(k) - p(i)).dot(n))
            .into_iter()
            .fold(f32::INFINITY, f32::min)
    };
    let (ac, bd) = ([[a, b, c], [a, c, d]], [[a, b, d], [b, c, d]]);
    let split = if worst(ac) < 0.0 && worst(bd) > worst(ac) {
        bd
    } else {
        ac
    };
    for t in split {
        triangle(mesh, t);
    }
}

/// Adds the triangle unless two of its corners coincide (a collapsed quad).
/// Where squeezed bevels leave a sliver whose smooth normals face away from
/// it, it gets its own flat-shaded corners instead.
fn triangle(mesh: &mut Mesh, mut t: [u32; 3]) {
    let [a, b, c] = t.map(|i| mesh.pos[i as usize]);
    if a == b || b == c || c == a {
        return;
    }
    let g = (b - a).cross(c - a).normalize_or_zero();
    if g != Vec3::ZERO && t.iter().any(|&i| mesh.normal[i as usize].dot(g) <= 0.0) {
        t = t.map(|i| {
            mesh.pos.push(mesh.pos[i as usize]);
            mesh.normal.push(g);
            (mesh.pos.len() - 1) as u32
        });
    }
    mesh.tri.push(t);
}

/// Groups contours into solids: each outer with the holes it holds. Faces
/// are filled solid by solid so overlapping glyphs stay separately closed.
fn solids(contours: &[&Contour]) -> Vec<Vec<usize>> {
    let area: Vec<f32> = contours.iter().map(|c| signed_area(c)).collect();
    let boxes: Vec<(Vec2, Vec2)> = contours
        .iter()
        .map(|c| {
            c.iter().fold(
                (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
                |(lo, hi), p| (lo.min(*p), hi.max(*p)),
            )
        })
        .collect();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_of = vec![usize::MAX; contours.len()];
    for (i, &a) in area.iter().enumerate() {
        if a > 0.0 {
            group_of[i] = groups.len();
            groups.push(vec![i]);
        }
    }
    for (i, &a) in area.iter().enumerate() {
        if a > 0.0 {
            continue;
        }
        let p = contours[i][0];
        let owner = (0..contours.len())
            .filter(|&j| {
                let (lo, hi) = boxes[j];
                area[j] > 0.0 && p.cmpge(lo).all() && p.cmple(hi).all() && contains(contours[j], p)
            })
            .min_by(|&j, &k| area[j].total_cmp(&area[k]));
        match owner {
            Some(j) => groups[group_of[j]].push(i),
            None => groups.push(vec![i]),
        }
    }
    groups
}

/// lyon works to fixed epsilons sized for pixels, so faces are filled
/// scaled up; positions come back exact through the endpoint ids.
const LYON_SCALE: f32 = 1000.0;

fn to_lyon(p: Vec2) -> lyon_tessellation::math::Point {
    point(p.x * LYON_SCALE, p.y * LYON_SCALE)
}

/// Fills one solid's face at height `z`, facing +z (`front`) or −z.
fn face<'a>(mesh: &mut Mesh, rings: impl Iterator<Item = &'a [Vec2]>, z: f32, front: bool) {
    let mut path = Path::builder();
    // Exact positions by endpoint id, so the face meets its ring exactly.
    let mut exact: Vec<Vec2> = Vec::new();
    let mut note = |id: lyon_tessellation::path::EndpointId, p: Vec2| {
        let i = id.to_usize();
        if exact.len() <= i {
            exact.resize(i + 1, p);
        }
        exact[i] = p;
    };
    for ring in rings {
        note(path.begin(to_lyon(ring[0])), ring[0]);
        for p in &ring[1..] {
            note(path.line_to(to_lyon(*p)), *p);
        }
        path.end(true);
    }
    let path = path.build();
    let mut out: VertexBuffers<Vec2, u32> = VertexBuffers::new();
    let filled = FillTessellator::new().tessellate_with_ids(
        path.id_iter(),
        &path,
        None,
        &FillOptions::non_zero(),
        &mut BuffersBuilder::new(&mut out, |v: FillVertex| {
            v.sources()
                .find_map(|s| match s {
                    VertexSource::Endpoint { id } => Some(exact[id.to_usize()]),
                    VertexSource::Edge { .. } => None,
                })
                .unwrap_or_else(|| Vec2::new(v.position().x, v.position().y) / LYON_SCALE)
        }),
    );
    if let Err(e) = filled {
        eprintln!("saf3d: couldn't fill a face: {e:?}");
        return;
    }
    let tris: Vec<[u32; 3]> = out.indices.as_chunks::<3>().0.to_vec();
    // Wind counter-clockwise seen from the side the face looks toward.
    let area: f32 = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| out.vertices[i as usize]);
            (b - a).perp_dot(c - a)
        })
        .sum();
    let flip = (area < 0.0) == front;
    let (normal, base) = (
        if front { Vec3::Z } else { Vec3::NEG_Z },
        mesh.pos.len() as u32,
    );
    for v in &out.vertices {
        mesh.pos.push(v.extend(z));
        mesh.normal.push(normal);
    }
    for [a, b, c] in tris {
        let t = if flip { [a, c, b] } else { [a, b, c] };
        triangle(mesh, t.map(|i| base + i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::outline::{resolve_family, text_outline};
    use crate::scene::text::{BEVEL_STYLES, BevelStyle, TextSpec};
    use glam::{Vec2, Vec3};
    use std::collections::{HashMap, HashSet};

    fn bevel(style: BevelStyle, size: f32) -> Bevel {
        Bevel { style, size }
    }

    const FLAT: Bevel = Bevel {
        style: BevelStyle::Flat,
        size: 0.0,
    };

    fn text(text: &str, font: &str, bold: bool) -> Outline {
        text_outline(&TextSpec {
            text: text.into(),
            font: font.into(),
            bold,
            ..Default::default()
        })
    }

    fn o() -> Outline {
        text("O", "Inter", true)
    }

    /// Every edge, after welding, is used once in each direction.
    fn assert_closed(m: &Mesh, what: &str) {
        assert!(!m.tri.is_empty(), "{what}: no triangles");
        let w: Vec<[i64; 3]> = m
            .pos
            .iter()
            .map(|p| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64))
            .collect();
        let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (w[t[k] as usize], w[t[(k + 1) % 3] as usize]);
                assert_ne!(a, b, "{what}: degenerate triangle {t:?}");
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "{what}: edge {a:?}->{b:?} used {n} times");
            assert_eq!(edges.get(&(b, a)), Some(&1), "{what}: open edge {a:?}");
        }
    }

    fn volume(m: &Mesh) -> f32 {
        m.tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// Area vector of a triangle (twice its area, along its normal).
    fn area(m: &Mesh, t: &[u32; 3]) -> Vec3 {
        let [a, b, c] = t.map(|i| m.pos[i as usize]);
        (b - a).cross(c - a)
    }

    /// Collinear to within the weld precision: its facing is noise.
    fn sliver(m: &Mesh, t: &[u32; 3]) -> bool {
        let [a, b, c] = t.map(|i| m.pos[i as usize]);
        let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
        area(m, t).length() <= 1e-5 * longest
    }

    fn assert_normals_agree(m: &Mesh, what: &str) {
        assert_eq!(m.normal.len(), m.pos.len());
        assert!(m.normal.iter().all(|n| (n.length() - 1.0).abs() < 1e-4));
        for t in &m.tri {
            let g = area(m, t);
            if sliver(m, t) {
                continue;
            }
            for &i in t {
                assert!(
                    m.normal[i as usize].dot(g) > 0.0,
                    "{what}: normal {:?} vs face {g:?} at {:?}",
                    m.normal[i as usize],
                    m.pos[i as usize]
                );
            }
        }
    }

    fn z_range(m: &Mesh) -> (f32, f32) {
        m.pos
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p.z), hi.max(p.z))
            })
    }

    /// Triangles lying in the front face plane.
    fn front_cap(m: &Mesh) -> Vec<[u32; 3]> {
        let top = z_range(m).1;
        m.tri
            .iter()
            .filter(|t| t.iter().all(|&i| (m.pos[i as usize].z - top).abs() < 1e-6))
            .copied()
            .collect()
    }

    fn xy_bounds<'a>(points: impl Iterator<Item = &'a Vec2>) -> (Vec2, Vec2) {
        points.fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
        )
    }

    #[test]
    fn extruded_mesh_is_closed_and_outward() {
        let m = extrude(
            &o(),
            0.3,
            bevel(BevelStyle::Round, 0.04),
            bevel(BevelStyle::Chisel, 0.03),
        );
        assert_closed(&m, "O");
        assert!(volume(&m) > 0.0, "inside out: {}", volume(&m));
        assert_normals_agree(&m, "O");
        assert!(m.tri.iter().flatten().all(|&i| (i as usize) < m.pos.len()));
        assert!(m.uv.is_empty());
    }

    #[test]
    fn depth_and_bevel_extent() {
        let outline = o();
        let m = extrude(&outline, 0.3, bevel(BevelStyle::Chisel, 0.04), FLAT);
        let (lo, hi) = z_range(&m);
        assert!(
            (lo + 0.15).abs() < 1e-5 && (hi - 0.15).abs() < 1e-5,
            "{lo}..{hi}"
        );
        let (olo, ohi) = xy_bounds(outline.contours.iter().flatten());
        let cap: Vec<Vec2> = front_cap(&m)
            .iter()
            .flatten()
            .map(|&i| m.pos[i as usize].truncate())
            .collect();
        assert!(!cap.is_empty());
        let (clo, chi) = xy_bounds(cap.iter());
        let inset = (clo - olo).min(ohi - chi);
        assert!(inset.min_element() >= 0.03, "front cap inset {inset:?}");
    }

    #[test]
    fn styles_differ() {
        let outline = o();
        let counts: HashSet<usize> = BEVEL_STYLES
            .iter()
            .map(|&s| extrude(&outline, 0.3, bevel(s, 0.04), FLAT).pos.len())
            .collect();
        assert_eq!(counts.len(), 4, "{counts:?}");
    }

    #[test]
    fn bevels_scale_to_fit_depth() {
        let round = bevel(BevelStyle::Round, 0.2);
        let m = extrude(&o(), 0.05, round, round);
        let (lo, hi) = z_range(&m);
        assert!(
            (lo + 0.025).abs() < 1e-6 && (hi - 0.025).abs() < 1e-6,
            "{lo}..{hi}"
        );
        assert_closed(&m, "thin O");
        assert!(volume(&m) > 0.0);
    }

    #[test]
    fn bevel_never_inverts_thin_strokes() {
        let (family, found) = resolve_family("Noto Serif");
        let font = if found { family } else { "Inter".into() };
        let m = extrude(
            &text("il|", &font, false),
            0.3,
            bevel(BevelStyle::Round, 0.2),
            FLAT,
        );
        assert_closed(&m, "il|");
        assert!(volume(&m) > 0.0);
        let cap = front_cap(&m);
        assert!(!cap.is_empty());
        for t in cap.iter().filter(|t| !sliver(&m, t)) {
            assert!(area(&m, t).z >= 0.0, "front cap triangle faces back");
            assert!(t.iter().all(|&i| m.normal[i as usize].z > 0.0));
        }
    }

    /// The room rules narrow bevels only where something is in the way: the
    /// stem of a bold "n" keeps most of a default bevel at all four corners,
    /// beside the notch where the arch leaves it.
    #[test]
    fn bevel_keeps_its_width_at_open_corners() {
        let o = text("n", "Inter", true);
        let contours: Vec<&Contour> = o.contours.iter().collect();
        let b = 0.04;
        let rooms = rooms(&contours, &solids(&contours), &[b]);
        let mut stem = Vec::new();
        for (c, ks) in contours.iter().zip(&rooms) {
            let n = c.len();
            for i in 0..n {
                let (d0, d1) = (c[i] - c[(i + n - 1) % n], c[(i + 1) % n] - c[i]);
                let convex_right_angle = d0.normalize().perp_dot(d1.normalize()) > 0.99;
                if convex_right_angle && c[i].x < 0.0 {
                    stem.push((c[i], ks[i].room));
                }
            }
        }
        assert_eq!(stem.len(), 4, "stem corners {stem:?}");
        for (p, room) in stem {
            assert!(room >= 0.5 * b, "corner {p:?} keeps only {room}");
        }
    }

    #[test]
    fn empty_outline_empty_mesh() {
        let round = bevel(BevelStyle::Round, 0.04);
        let m = extrude(&Outline::default(), 0.3, round, round);
        assert!(m.pos.is_empty() && m.normal.is_empty() && m.tri.is_empty());
    }

    /// Every printable ASCII glyph with deep bevels on both faces, in a
    /// few faces: closed, outward and with agreeing normals.
    #[test]
    fn every_glyph_survives_deep_bevels() {
        let all: String = (33u8..127).map(char::from).collect();
        let (serif, found) = resolve_family("Noto Serif");
        let serif = if found { serif } else { "Inter".into() };
        for (font, bold, front, back) in [
            ("Inter", true, BevelStyle::Round, BevelStyle::Step),
            ("Inter", false, BevelStyle::Chisel, BevelStyle::Round),
            (serif.as_str(), false, BevelStyle::Round, BevelStyle::Chisel),
        ] {
            let what = format!("{font} bold {bold} {front:?}/{back:?}");
            let m = extrude(
                &text(&all, font, bold),
                0.5,
                bevel(front, 0.2),
                bevel(back, 0.2),
            );
            assert_closed(&m, &what);
            assert!(volume(&m) > 0.0, "{what}");
            assert_normals_agree(&m, &what);
            assert!(
                front_cap(&m)
                    .iter()
                    .all(|t| sliver(&m, t) || area(&m, t).z >= 0.0),
                "{what}"
            );
        }
    }
}
