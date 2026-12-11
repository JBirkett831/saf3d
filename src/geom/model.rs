//! Models from files: Wavefront OBJ and glTF 2.0 (`.glb`, and `.gltf` with
//! its buffers inside), read as one mesh and material per part.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use glam::{Mat3, Mat4, Vec3};
use gltf::accessor::{DataType, Dimensions};

use crate::mesh::Mesh;
use crate::scene::Material;

/// The most triangles a model has, all parts together.
pub const TRI_MAX: usize = 2_000_000;
/// Model files bigger than this aren't opened.
pub const FILE_MAX: usize = 64 << 20;
/// The most parts a model has.
pub const PART_MAX: usize = 2_000;
/// The most glTF vertices read, all parts together.
const VERT_MAX: usize = 3 * TRI_MAX;
/// The most JSON objects (`{`) in a glTF: a few MB of `{}` costs the glTF
/// crate hundreds of MB.
const JSON_OBJECTS_MAX: usize = 1_000_000;
/// The most `.mtl` files read for one OBJ.
const MTL_FILES: usize = 64;
/// A `.mtl` bigger than this is left out.
const MTL_MAX: u64 = 8 << 20;
/// The most glTF nodes walked (counting each time a node is reused): a
/// loop, or nodes reused in nodes reused…, stop here.
const NODE_VISITS: usize = 100_000;
/// The colour of a part with no material of its own.
const GREY: [f32; 3] = [0.7; 3];
/// How a part's comment line carries its `.mtl` colour.
const KD_TAG: &str = "# saf3d-kd ";

/// One part of a model: its mesh (with a normal per vertex), material and name.
#[derive(Clone, Debug)]
pub struct Part {
    pub mesh: Mesh,
    pub material: Material,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelProblem {
    Unreadable,
    /// Over [`TRI_MAX`] triangles, or over [`PART_MAX`] parts that can't
    /// be joined.
    TooBig,
}

use ModelProblem::{TooBig, Unreadable};

/// Model file `bytes`, by its extension (`obj`, `glb` or `gltf`), as its
/// parts in file order. A file with no triangles, or over [`FILE_MAX`]
/// bytes (R59), is `Unreadable`.
pub fn parse_model(bytes: &[u8], ext: &str) -> Result<Vec<Part>, ModelProblem> {
    if bytes.len() > FILE_MAX {
        return Err(Unreadable);
    }
    let parts = match ext.to_ascii_lowercase().as_str() {
        "obj" => obj(bytes)?,
        // The glTF crate on a hostile file mustn't take the window down.
        "glb" | "gltf" => {
            std::panic::catch_unwind(|| gltf_parts(bytes)).unwrap_or(Err(Unreadable))?
        }
        _ => return Err(Unreadable),
    };
    if parts.is_empty() {
        return Err(Unreadable);
    }
    cap_parts(parts)
}

/// `parts`, or past [`PART_MAX`] of them, with the ones whose materials
/// match but for the name joined into the first of them; still past it,
/// `TooBig`.
fn cap_parts(parts: Vec<Part>) -> Result<Vec<Part>, ModelProblem> {
    if parts.len() <= PART_MAX {
        return Ok(parts);
    }
    let mut out: Vec<Part> = Vec::new();
    let mut by_look: HashMap<String, usize> = HashMap::new();
    for p in parts {
        let look = format!(
            "{:?}",
            Material {
                name: String::new(),
                ..p.material.clone()
            }
        );
        match by_look.get(&look) {
            Some(&i) => {
                let m = &mut out[i].mesh;
                let at = m.pos.len() as u32;
                m.pos.extend(p.mesh.pos);
                m.normal.extend(p.mesh.normal);
                m.tri.extend(p.mesh.tri.iter().map(|t| t.map(|i| i + at)));
            }
            None => {
                by_look.insert(look, out.len());
                out.push(p);
            }
        }
    }
    if out.len() > PART_MAX {
        return Err(TooBig);
    }
    Ok(out)
}

/// Grey and named `Part n`: a part with no material of its own.
fn plain(n: usize) -> Material {
    Material {
        name: format!("Part {n}"),
        colour: GREY,
        ..Material::default()
    }
}

/// Triangles `tri` over `pos`, each with its own three corners and its
/// flat normal: for a part with no normals.
fn flat(pos: &[Vec3], tri: impl Iterator<Item = [u32; 3]>) -> Mesh {
    let mut m = Mesh::default();
    for t in tri {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let at = m.pos.len() as u32;
        m.pos.extend([a, b, c]);
        m.normal.extend([n; 3]);
        m.tri.push([at, at + 1, at + 2]);
    }
    m
}

// ---- OBJ --------------------------------------------------------------------

/// The words after a line's keyword, joined by single spaces: a material
/// name as `usemtl`, `newmtl` and the Kd lines all spell it.
fn rest<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.collect::<Vec<_>>().join(" ")
}

/// Three finite numbers (more are ignored).
fn vec3<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<Vec3, ModelProblem> {
    let mut c = [0.0f32; 3];
    for v in &mut c {
        *v = words
            .next()
            .and_then(|w| w.parse::<f32>().ok())
            .filter(|f| f.is_finite())
            .ok_or(Unreadable)?;
    }
    Ok(Vec3::from(c))
}

/// An OBJ index (1-based, or negative counting back from the `count` so
/// far) as 0-based. It may name a vertex further on; that's checked at the end.
fn index(word: &str, count: usize) -> Result<u32, ModelProblem> {
    let i: i64 = word.parse().map_err(|_| Unreadable)?;
    let i = match i {
        0 => return Err(Unreadable),
        i if i < 0 => count as i64 + i,
        i => i - 1,
    };
    u32::try_from(i).map_err(|_| Unreadable)
}

/// A `newmtl` name and its `Kd` from `.mtl` text, in file order.
fn mtl_colours(mtl: &str) -> Vec<(String, [f32; 3])> {
    let mut out = Vec::new();
    let mut name = None;
    for line in mtl.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("newmtl") => name = Some(rest(w)),
            Some("Kd") => {
                if let (Some(n), Ok(c)) = (&name, vec3(w)) {
                    out.push((n.clone(), c.to_array()));
                }
            }
            _ => {}
        }
    }
    out
}

/// OBJ `bytes` with the `Kd` colours of each `mtllib` beside it in `dir`
/// put in as `# saf3d-kd <name> r g b` lines at the top, so the OBJ alone
/// carries them. Only the `.mtl`'s file name is used: it's read from `dir`,
/// nowhere else. A missing or unreadable one adds nothing. Each is read
/// once, at most 64 of them, and the lines stop before the whole would
/// pass [`FILE_MAX`].
pub fn with_mtl(bytes: &[u8], dir: &Path) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    let room = FILE_MAX.saturating_sub(bytes.len());
    let mut head = String::new();
    let mut seen = HashSet::new();
    'all: for line in text.lines() {
        let mut w = line.split_whitespace();
        if w.next() != Some("mtllib") {
            continue;
        }
        for file in w {
            let Some(name) = Path::new(file).file_name() else {
                continue;
            };
            if seen.len() == MTL_FILES {
                break 'all;
            }
            if !seen.insert(name.to_owned()) {
                continue;
            }
            let mut mtl = Vec::new();
            let read = std::fs::File::open(dir.join(name))
                .and_then(|f| f.take(MTL_MAX).read_to_end(&mut mtl));
            if read.is_err() {
                continue;
            }
            for (n, [r, g, b]) in mtl_colours(&String::from_utf8_lossy(&mtl)) {
                let l = format!("{KD_TAG}{n} {r} {g} {b}\n");
                if head.len() + l.len() > room {
                    break 'all;
                }
                head.push_str(&l);
            }
        }
    }
    let mut out = head.into_bytes();
    out.extend_from_slice(bytes);
    out
}

/// One OBJ part as it's read: corners (position, normal) of its triangles.
struct ObjPart {
    name: Option<String>,
    tri: Vec<[(u32, Option<u32>); 3]>,
}

fn obj(bytes: &[u8]) -> Result<Vec<Part>, ModelProblem> {
    let text = String::from_utf8_lossy(bytes);
    let (mut v, mut vn) = (Vec::new(), Vec::new());
    let mut kd: HashMap<String, [f32; 3]> = HashMap::new();
    let mut parts: Vec<ObjPart> = Vec::new();
    let mut by_name: HashMap<Option<String>, usize> = HashMap::new();
    let mut name: Option<String> = None;
    let mut tris = 0usize;
    let mut corners = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(k) = line.strip_prefix(KD_TAG) {
            let w: Vec<&str> = k.split_whitespace().collect();
            if let [n @ .., r, g, b] = w.as_slice()
                && let Ok(c) = vec3([*r, *g, *b].into_iter())
            {
                let c = c.to_array().map(|x| x.clamp(0.0, 1.0));
                kd.entry(n.join(" ")).or_insert(c);
            }
            continue;
        }
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => v.push(vec3(w)?),
            Some("vn") => vn.push(vec3(w)?),
            Some("usemtl") => name = Some(rest(w)),
            Some("f") => {
                corners.clear();
                for c in w {
                    let mut ix = c.split('/');
                    let p = index(ix.next().unwrap_or(""), v.len())?;
                    let n = match ix.nth(1) {
                        Some(n) if !n.is_empty() => Some(index(n, vn.len())?),
                        _ => None,
                    };
                    corners.push((p, n));
                    // A face's triangles count as it's read: one long face
                    // mustn't fill memory first.
                    if tris + corners.len() > TRI_MAX + 2 {
                        return Err(TooBig);
                    }
                }
                // A face of fewer than 3 corners is left out.
                if corners.len() < 3 {
                    continue;
                }
                tris += corners.len() - 2;
                if tris > TRI_MAX {
                    return Err(TooBig);
                }
                let at = *by_name.entry(name.clone()).or_insert_with(|| {
                    parts.push(ObjPart {
                        name: name.clone(),
                        tri: Vec::new(),
                    });
                    parts.len() - 1
                });
                let tri = &mut parts[at].tri;
                for k in 1..corners.len() - 1 {
                    tri.push([corners[0], corners[k], corners[k + 1]]);
                }
            }
            _ => {}
        }
    }
    parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| obj_part(i + 1, p, &v, &vn, &kd))
        .collect()
}

/// Part `n` (1-based): its corners made vertices, shared where position
/// and normal both are. Without a normal at every corner, flat normals.
fn obj_part(
    n: usize,
    p: ObjPart,
    v: &[Vec3],
    vn: &[Vec3],
    kd: &HashMap<String, [f32; 3]>,
) -> Result<Part, ModelProblem> {
    let ok = |(a, b): (u32, Option<u32>)| {
        (a as usize) < v.len() && b.is_none_or(|b| (b as usize) < vn.len())
    };
    if !p.tri.iter().flatten().all(|c| ok(*c)) {
        return Err(Unreadable);
    }
    let smooth = p.tri.iter().flatten().all(|c| c.1.is_some());
    let mesh = if smooth {
        let mut at: HashMap<(u32, u32), u32> = HashMap::new();
        let (mut pos, mut normal) = (Vec::new(), Vec::new());
        let tri = p
            .tri
            .iter()
            .map(|t| {
                t.map(|(a, b)| {
                    let b = b.expect("smooth: every corner has one");
                    *at.entry((a, b)).or_insert_with(|| {
                        pos.push(v[a as usize]);
                        normal.push(vn[b as usize].normalize_or(Vec3::Y));
                        pos.len() as u32 - 1
                    })
                })
            })
            .collect();
        Mesh {
            pos,
            normal,
            tri,
            uv: Vec::new(),
            tag: Vec::new(),
        }
    } else {
        flat(v, p.tri.iter().map(|t| t.map(|c| c.0)))
    };
    let material = match &p.name {
        Some(name) if !name.is_empty() => Material {
            name: name.clone(),
            colour: kd.get(name).copied().unwrap_or(GREY),
            ..Material::default()
        },
        _ => plain(n),
    };
    Ok(Part {
        mesh,
        name: material.name.clone(),
        material,
    })
}

// ---- glTF -------------------------------------------------------------------

/// Standard or URL-safe base64, padding optional; `None` if anything else
/// is in it.
fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// An accessor's bytes and stride, all in its buffer; `None` for one with
/// no view, a sparse one, or one that doesn't fit.
fn span<'a>(acc: &gltf::Accessor, bufs: &'a [Option<Cow<[u8]>>]) -> Option<(&'a [u8], usize)> {
    if acc.sparse().is_some() || acc.count() == 0 {
        return None;
    }
    let view = acc.view()?;
    let buf = bufs.get(view.buffer().index())?.as_deref()?;
    let size = acc.size();
    let stride = view.stride().unwrap_or(size);
    if stride < size {
        return None;
    }
    let view_end = view.offset().checked_add(view.length())?;
    let start = view.offset().checked_add(acc.offset())?;
    let end = start.checked_add(stride.checked_mul(acc.count() - 1)?.checked_add(size)?)?;
    if end > view_end || view_end > buf.len() {
        return None;
    }
    Some((&buf[start..end], stride))
}

/// An accessor of float VEC3s, every one finite.
fn vec3s(acc: &gltf::Accessor, bufs: &[Option<Cow<[u8]>>]) -> Option<Vec<Vec3>> {
    if acc.data_type() != DataType::F32 || acc.dimensions() != Dimensions::Vec3 {
        return None;
    }
    let (data, stride) = span(acc, bufs)?;
    let f = |b: &[u8], i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    (0..acc.count())
        .map(|k| {
            let e = &data[k * stride..];
            Some(Vec3::new(f(e, 0), f(e, 4), f(e, 8))).filter(|p| p.is_finite())
        })
        .collect()
}

/// An accessor of unsigned SCALAR indices.
fn indices(acc: &gltf::Accessor, bufs: &[Option<Cow<[u8]>>]) -> Option<Vec<u32>> {
    if acc.dimensions() != Dimensions::Scalar {
        return None;
    }
    let (data, stride) = span(acc, bufs)?;
    let read: fn(&[u8]) -> u32 = match acc.data_type() {
        DataType::U8 => |b| u32::from(b[0]),
        DataType::U16 => |b| u32::from(u16::from_le_bytes([b[0], b[1]])),
        DataType::U32 => |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        _ => return None,
    };
    Some(
        (0..acc.count())
            .map(|k| read(&data[k * stride..]))
            .collect(),
    )
}

/// A glTF material as ours: base colour, metal (with a mirror), gloss
/// from roughness, and see-through from a blended alpha. No material: grey.
fn gltf_material(m: gltf::Material, n: usize) -> Material {
    if m.index().is_none() {
        return plain(n);
    }
    let pbr = m.pbr_metallic_roughness();
    let [r, g, b, a] = pbr.base_color_factor().map(|c| c.clamp(0.0, 1.0));
    let metal = pbr.metallic_factor() > 0.5;
    Material {
        name: m
            .name()
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("Part {n}"), str::to_string),
        colour: [r, g, b],
        gloss: (1.0 - pbr.roughness_factor()).clamp(0.0, 1.0),
        metal,
        mirror: if metal { 0.6 } else { 0.0 },
        clear: if m.alpha_mode() == gltf::material::AlphaMode::Blend {
            1.0 - a
        } else {
            0.0
        },
        ..Material::default()
    }
}

fn gltf_parts(bytes: &[u8]) -> Result<Vec<Part>, ModelProblem> {
    // The crate takes a GLB's length on trust (and subtracts from it).
    if bytes.starts_with(b"glTF") {
        let len = bytes
            .get(8..12)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if len.is_none_or(|l| l < 12) {
            return Err(Unreadable);
        }
    }
    let json = if bytes.starts_with(b"glTF") {
        let len = bytes
            .get(12..16)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        bytes.get(20..20 + len).ok_or(Unreadable)?
    } else {
        bytes
    };
    if json.iter().filter(|b| **b == b'{').count() > JSON_OBJECTS_MAX {
        return Err(Unreadable);
    }
    let g = gltf::Gltf::from_slice(bytes).map_err(|_| Unreadable)?;
    // Buffers in the GLB or as data URIs; one in another file is `None`.
    let bufs: Vec<Option<Cow<[u8]>>> = g
        .buffers()
        .map(|b| match b.source() {
            gltf::buffer::Source::Bin => g.blob.as_deref().map(Cow::Borrowed),
            gltf::buffer::Source::Uri(u) => u
                .strip_prefix("data:")
                .and_then(|d| d.split_once(";base64,"))
                .and_then(|(_, d)| base64(d))
                .map(Cow::Owned),
        })
        .collect();
    let scene = g
        .default_scene()
        .or_else(|| g.scenes().next())
        .ok_or(Unreadable)?;
    let mut parts = Vec::new();
    let (mut tris, mut verts) = (0usize, 0usize);
    // Depth first, in file order. Nodes count as they're put on the
    // stack, so a node that is its own child many times can't fill it.
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    stack.reverse();
    let mut visits = stack.len();
    if visits > NODE_VISITS {
        return Err(Unreadable);
    }
    while let Some((node, up)) = stack.pop() {
        let m = up * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let n = parts.len() + 1;
                let pa = prim.get(&gltf::Semantic::Positions).ok_or(Unreadable)?;
                let ia = prim.indices();
                tris = tris.saturating_add(ia.as_ref().map_or(pa.count(), |a| a.count()) / 3);
                // Vertices too: each part reads (and keeps) all of its
                // accessor's, and parts can share a big one.
                verts = verts.saturating_add(pa.count());
                if tris > TRI_MAX || verts > VERT_MAX {
                    return Err(TooBig);
                }
                let pos = vec3s(&pa, &bufs).ok_or(Unreadable)?;
                let idx = match &ia {
                    Some(a) => indices(a, &bufs).ok_or(Unreadable)?,
                    None => (0..pos.len() as u32).collect(),
                };
                if idx.iter().any(|i| *i as usize >= pos.len()) {
                    return Err(Unreadable);
                }
                let normal = prim
                    .get(&gltf::Semantic::Normals)
                    .and_then(|a| vec3s(&a, &bufs))
                    .filter(|n| n.len() == pos.len());
                let flip = m.determinant() < 0.0;
                let tri = idx
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[a, b, c]| if flip { [a, c, b] } else { [a, b, c] });
                let pos: Vec<Vec3> = pos.iter().map(|p| m.transform_point3(*p)).collect();
                if !pos.iter().all(|p| p.is_finite()) {
                    return Err(Unreadable);
                }
                let nm = Mat3::from_mat4(m).inverse().transpose();
                let shape = match normal {
                    Some(ns) => Mesh {
                        normal: ns.iter().map(|v| (nm * *v).normalize_or(Vec3::Y)).collect(),
                        pos,
                        tri: tri.collect(),
                        uv: Vec::new(),
                        tag: Vec::new(),
                    },
                    None => flat(&pos, tri),
                };
                let name = mesh
                    .name()
                    .or(node.name())
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| format!("Part {n}"), str::to_string);
                parts.push(Part {
                    mesh: shape,
                    material: gltf_material(prim.material(), n),
                    name,
                });
            }
        }
        let kids: Vec<_> = node.children().collect();
        visits = visits.saturating_add(kids.len());
        if visits > NODE_VISITS {
            return Err(Unreadable);
        }
        stack.extend(kids.into_iter().rev().map(|c| (c, m)));
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::ModelProblem::{TooBig, Unreadable};
    use super::*;
    use glam::Vec3;

    fn parse(text: &str, ext: &str) -> Result<Vec<Part>, ModelProblem> {
        parse_model(text.as_bytes(), ext)
    }

    fn bounds(parts: &[Part]) -> (Vec3, Vec3) {
        parts
            .iter()
            .flat_map(|p| &p.mesh.pos)
            .fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)))
    }

    const SQUARE: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nvn 0 0 1\n";

    #[test]
    fn obj_parts_by_usemtl() {
        let obj = format!(
            "{SQUARE}# a quad and a triangle in red, with normals\n\
             usemtl red\nf 1//1 2//1 3//1 4//1\n\
             usemtl blue\nf 1/9 2/9 5/9\n\
             usemtl red\nf -5//-1 -4//-1 -1//-1\n\
             o other\ns off\ng g1\nvt 0 0\n"
        );
        let parts = parse(&obj, "obj").unwrap();
        assert_eq!(parts.len(), 2, "one part per material");
        let (red, blue) = (&parts[0], &parts[1]);
        assert_eq!((red.name.as_str(), blue.name.as_str()), ("red", "blue"));
        assert_eq!(red.material.name, "red");
        // The quad fans into 2 triangles, then one more.
        assert_eq!(red.mesh.tri.len(), 3);
        assert_eq!(blue.mesh.tri.len(), 1);
        for p in &parts {
            assert_eq!(p.mesh.normal.len(), p.mesh.pos.len());
            for t in &p.mesh.tri {
                assert!(t.iter().all(|i| (*i as usize) < p.mesh.pos.len()));
            }
        }
        // Red's corners share vertices (v, vn): 5 used, 5 kept.
        assert_eq!(red.mesh.pos.len(), 5);
        assert!(red.mesh.normal.iter().all(|n| *n == Vec3::Z));
        // Blue has no normals: flat ones, its triangle's own.
        assert_eq!(blue.mesh.pos.len(), 3);
        let want = (Vec3::X).cross(Vec3::Z).normalize();
        assert!(blue.mesh.normal.iter().all(|n| n.distance(want) < 1e-6));
        // Without a .mtl: grey.
        assert_eq!(red.material.colour, [0.7; 3]);
        // Triangles before any usemtl make a part of their own.
        let parts = parse("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", "obj").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "Part 1");
        assert_eq!(parts[0].material.name, "Part 1");
    }

    #[test]
    fn obj_kd_header_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let obj = "mtllib model.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\n\
                   usemtl Red paint\nf 1 2 3\nusemtl nothing\nf 3 2 1\n";
        std::fs::write(
            dir.path().join("model.mtl"),
            "# made by hand\nnewmtl Red paint\nKa 0 0 0\nKd 0.8 0.1 0.05\nnewmtl other\nKd 0 0 1\n\
             newmtl nothing\nKd 2 -1 0.5\n",
        )
        .unwrap();
        let kept = with_mtl(obj.as_bytes(), dir.path());
        let text = String::from_utf8(kept.clone()).unwrap();
        assert!(
            text.starts_with("# saf3d-kd Red paint 0.8 0.1 0.05\n"),
            "{text}"
        );
        assert!(text.ends_with(obj), "the OBJ itself is unchanged");
        // The .mtl isn't needed any more.
        drop(dir);
        let parts = parse_model(&kept, "obj").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].material.name, "Red paint");
        assert_eq!(parts[0].material.colour, [0.8, 0.1, 0.05]);
        // Colours are kept to 0..1.
        assert_eq!(parts[1].material.colour, [1.0, 0.0, 0.5]);
        assert_eq!(parts[1].material.name, "nothing");
        // A .mtl that isn't there: nothing put in; still opens, grey.
        let none = tempfile::tempdir().unwrap();
        assert_eq!(with_mtl(obj.as_bytes(), none.path()), obj.as_bytes());
        let parts = parse_model(&with_mtl(obj.as_bytes(), none.path()), "obj").unwrap();
        assert_eq!(parts[0].material.colour, [0.7; 3]);
    }

    /// A one-triangle `.gltf` with its buffer as a data URI (or `uri`), and
    /// `extra` JSON fields in the root.
    fn gltf_json(uri: &str, index_count: Option<usize>, extra: &str) -> String {
        let indices = match index_count {
            Some(n) => format!(
                r#","indices":1}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5125,"count":{n},"type":"SCALAR"}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":0,"byteLength":36}}]"#
            ),
            None => r#"}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36}]"#.to_string(),
        };
        format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"translation":[0,2,0]}}{extra}],"meshes":[{{"name":"Tri","primitives":[{{"attributes":{{"POSITION":0}}{indices},"buffers":[{{"byteLength":36,"uri":"{uri}"}}]}}"#
        )
    }

    const TRI_URI: &str =
        "data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAA";

    #[test]
    fn gltf_with_a_data_uri_buffer() {
        let parts = parse(&gltf_json(TRI_URI, None, ""), "gltf").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "Tri");
        assert_eq!(parts[0].mesh.tri.len(), 1);
        // The node's move is baked in.
        let (lo, hi) = bounds(&parts);
        assert_eq!(
            (lo, hi),
            (Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 3.0, 0.0))
        );
        // No material: grey, named for the part.
        assert_eq!(parts[0].material.colour, [0.7; 3]);
        assert_eq!(parts[0].material.name, "Part 1");
    }

    #[test]
    fn bad_models() {
        let tri = "v 0 0 0\nv 1 0 0\nv 0 1 0\n";
        let bad_obj = [
            format!("{tri}f 1 2 4\n"),
            format!("{tri}f 0 1 2\n"),
            format!("{tri}f -4 1 2\n"),
            format!("{tri}f 1 2 x\n"),
            format!("{tri}v nan 0 0\nf 1 2 3\n"),
            format!("{tri}v inf 0 0\nf 1 2 3\n"),
            format!("{tri}vn 0 0\nf 1 2 3\n"),
            format!("{tri}f 1 2\n"),
            String::new(),
            "\u{0}\u{1}garbage".into(),
        ];
        for b in &bad_obj {
            assert_eq!(parse(b, "obj").unwrap_err(), Unreadable, "{b:?}");
        }
        // A short face among good ones is left out.
        let parts = parse(&format!("{tri}f 1 2\nf 1 2 3\n"), "obj").unwrap();
        assert_eq!(parts[0].mesh.tri.len(), 1);
        // An .mtl named but missing: grey.
        let dir = tempfile::tempdir().unwrap();
        let obj = format!("mtllib gone.mtl\n{tri}usemtl shiny\nf 1 2 3\n");
        let parts = parse_model(&with_mtl(obj.as_bytes(), dir.path()), "obj").unwrap();
        assert_eq!(parts[0].material.colour, [0.7; 3]);

        // glTF: a buffer in another file, broken data URIs, bad accessors.
        let bad_gltf = [
            gltf_json("model.bin", None, ""),
            gltf_json("data:application/octet-stream;base64,AAAA", None, ""),
            gltf_json("data:application/octet-stream;base64,!!!!", None, ""),
            gltf_json("data:text/plain,hello", None, ""),
            // Indices past the vertices (they read 1.0f32's bits).
            gltf_json(TRI_URI, Some(3), "").replace(
                "\"byteOffset\":0,\"byteLength\":36}]",
                "\"byteOffset\":24,\"byteLength\":12}]",
            ),
            gltf_json(TRI_URI, Some(0), ""),
            gltf_json(TRI_URI, None, "").replace("\"count\":3", "\"count\":0"),
            gltf_json(TRI_URI, None, "").replace("\"count\":3", "\"count\":4"),
            gltf_json(TRI_URI, None, "").replace("\"VEC3\"", "\"VEC2\""),
            gltf_json(TRI_URI, None, "")
                .replace("\"byteOffset\":0", "\"byteOffset\":18446744073709551615"),
            // Nodes that loop.
            gltf_json(TRI_URI, None, r#",{"children":[2]},{"children":[1]}"#)
                .replace("\"nodes\":[0]", "\"nodes\":[0,1]"),
            "{}".into(),
            "not json".into(),
        ];
        for b in &bad_gltf {
            assert_eq!(parse(b, "gltf").unwrap_err(), Unreadable, "{b}");
        }
        // Indices that are fine.
        assert_eq!(
            parse(&gltf_json(TRI_URI, Some(3), ""), "gltf").unwrap()[0]
                .mesh
                .tri
                .len(),
            1
        );
        // Broken GLB headers.
        let mut glb = b"glTF".to_vec();
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&4u32.to_le_bytes());
        assert_eq!(parse_model(&glb, "glb").unwrap_err(), Unreadable);
        glb.truncate(10);
        assert_eq!(parse_model(&glb, "glb").unwrap_err(), Unreadable);
        assert_eq!(parse_model(b"glTF", "glb").unwrap_err(), Unreadable);
        // Not a model at all.
        assert_eq!(parse("v 0 0 0", "png").unwrap_err(), Unreadable);

        // Too many triangles, all parts together…
        let half = TRI_MAX / 2;
        let mut big = String::from(tri);
        big.push_str("usemtl a\nf");
        big.push_str(&" 1".repeat(half + 2));
        big.push_str("\nusemtl b\nf");
        big.push_str(&" 2".repeat(half + 3));
        assert_eq!(parse(&big, "obj").unwrap_err(), TooBig);
        // …at exactly the limit, fine.
        let mut ok = String::from(tri);
        ok.push('f');
        ok.push_str(&" 1".repeat(TRI_MAX + 2));
        assert_eq!(parse(&ok, "obj").unwrap()[0].mesh.tri.len(), TRI_MAX);
        // glTF: vertices count too, each time a part reads them: ten
        // nodes share a mesh of 700,000 vertices (and one triangle).
        let zeros = format!(
            "data:application/octet-stream;base64,{}",
            "A".repeat(8_400_000 / 3 * 4)
        );
        let many = gltf_json(&zeros, Some(3), &r#",{"mesh":0}"#.repeat(9))
            .replace("\"nodes\":[0]", "\"nodes\":[0,1,2,3,4,5,6,7,8,9]")
            .replace(
                "\"count\":3,\"type\":\"VEC3\"",
                "\"count\":700000,\"type\":\"VEC3\"",
            )
            .replace("byteLength\":36", "byteLength\":8400000");
        assert_eq!(parse(&many, "gltf").unwrap_err(), TooBig);
        // glTF: counted before reading.
        assert_eq!(
            parse(&gltf_json(TRI_URI, Some(3 * TRI_MAX + 3), ""), "gltf").unwrap_err(),
            TooBig
        );
        // A file over 64 MB can't be opened (R59).
        let huge = vec![b'\n'; FILE_MAX + 1];
        assert_eq!(parse_model(&huge, "obj").unwrap_err(), Unreadable);
    }

    /// A node that is its own child 10,000 times: each walk step would add
    /// 10,000 more to walk.
    #[test]
    fn gltf_node_fan_out_stops() {
        let kids = vec!["0"; 10_000].join(",");
        let fan = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"children":[{kids}]}}]}}"#
        );
        assert_eq!(parse(&fan, "gltf").unwrap_err(), Unreadable);
    }

    /// A GLB of `json` and `bin` chunks.
    fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut b = bin.to_vec();
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        let total = 12 + 8 + j.len() + 8 + b.len();
        let mut out = b"glTF".to_vec();
        for n in [2, total, j.len()] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&j);
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&b);
        out
    }

    /// Over a million JSON objects is refused before the glTF crate reads
    /// them (a few MB of `{}` costs it hundreds of MB); `{` bytes in a
    /// GLB's binary chunk don't count.
    #[test]
    fn gltf_json_object_count_is_capped() {
        let tri = gltf_json(TRI_URI, None, "");
        assert_eq!(parse(&tri, "gltf").unwrap().len(), 1);
        let extra = ",{}".repeat(1_000_000);
        let crowded = tri.replace(
            r#""translation":[0,2,0]}"#,
            &format!(r#""translation":[0,2,0]}}{extra}"#),
        );
        assert_eq!(parse(&crowded, "gltf").unwrap_err(), Unreadable);
        // The same triangle in a GLB whose binary chunk is full of `{`.
        let mut bin = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .flat_map(|f| f.to_le_bytes())
            .collect::<Vec<u8>>();
        bin.resize(36 + 1_100_000, b'{');
        let json = tri.replace(
            &format!(r#""byteLength":36,"uri":"{TRI_URI}""#),
            &format!(r#""byteLength":{}"#, bin.len()),
        );
        assert_eq!(parse_model(&glb(&json, &bin), "glb").unwrap().len(), 1);
    }

    /// A mirrored node turns its triangles round, so they still face the
    /// way their normals do.
    #[test]
    fn mirrored_node_keeps_faces_outward() {
        let uri = "data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/";
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"scale":[-1,1,1]}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}}}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},{{"bufferView":0,"byteOffset":36,"componentType":5126,"count":3,"type":"VEC3"}}],"bufferViews":[{{"buffer":0,"byteLength":72}}],"buffers":[{{"byteLength":72,"uri":"{uri}"}}]}}"#
        );
        let parts = parse(&json, "gltf").unwrap();
        let m = &parts[0].mesh;
        assert_eq!(m.pos[1], Vec3::new(-1.0, 0.0, 0.0), "mirrored");
        for t in &m.tri {
            let [a, b, c] = t.map(|i| m.pos[i as usize]);
            for i in t {
                assert!((b - a).cross(c - a).dot(m.normal[*i as usize]) > 0.0);
            }
        }
    }

    /// A `.mtl` named again and again is read once, and what's put in never
    /// takes the file past the model size limit.
    #[test]
    fn mtl_reads_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.mtl"), "newmtl a\nKd 1 0 0\n").unwrap();
        let obj = "mtllib m.mtl\n".repeat(100_000);
        let kept = with_mtl(obj.as_bytes(), dir.path());
        assert_eq!(kept.len(), obj.len() + "# saf3d-kd a 1 0 0\n".len());
        // Ten different 1 MB .mtl files beside an OBJ 3 MB short of the limit.
        let line = "newmtl a\nKd 1 0 0\n".repeat(1 << 20 >> 4);
        let mut obj = String::from("mtllib");
        for i in 0..10 {
            std::fs::write(dir.path().join(format!("{i}.mtl")), &line).unwrap();
            obj.push_str(&format!(" {i}.mtl"));
        }
        obj.push('\n');
        let mut bytes = obj.into_bytes();
        bytes.resize(FILE_MAX - (3 << 20), b'#');
        let kept = with_mtl(&bytes, dir.path());
        assert!(kept.len() <= FILE_MAX, "{}", kept.len());
        assert!(kept.len() > bytes.len(), "the first ones still go in");
        assert!(kept.ends_with(&bytes));
    }

    /// Past 2,000 parts, parts that look the same join; still past it,
    /// the model is too big.
    #[test]
    fn parts_are_capped() {
        let mut obj = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\n");
        for i in 0..5000 {
            obj.push_str(&format!("usemtl m{i}\nf 1 2 3\n"));
        }
        let parts = parse(&obj, "obj").unwrap();
        assert!(parts.len() <= PART_MAX, "{}", parts.len());
        assert_eq!(parts.iter().map(|p| p.mesh.tri.len()).sum::<usize>(), 5000);
        // Every part its own colour: nothing to join.
        let mut kd = String::new();
        for i in 0..5000 {
            kd.push_str(&format!("{KD_TAG}m{i} {} 0 0\n", i as f32 / 5000.0));
        }
        assert_eq!(parse(&(kd + &obj), "obj").unwrap_err(), TooBig);
    }

    #[test]
    fn glb_from_our_own_export_round_trips() {
        use crate::io::export::{Format, export};
        use crate::scene::{ObjectKind, Shape, TextSpec, Transform, new_scene, presets};
        crate::io::assets::test_dir();
        let mut s = new_scene();
        s.objects.clear();
        let gold = presets::preset("Gold").unwrap();
        let glass = Material {
            clear: 0.6,
            gloss: 0.25,
            colour: [0.2, 0.4, 0.6],
            ..Material::default()
        };
        let g = s.add(
            ObjectKind::Group,
            Transform {
                pos: Vec3::new(1.0, 0.5, -2.0),
                turn: Vec3::new(0.0, 30.0, 0.0),
                size: Vec3::splat(2.0),
            },
            Material::default(),
        );
        let cube = s.add(
            ObjectKind::Shape(Shape::Cube),
            Transform {
                pos: Vec3::new(1.0, 0.0, 0.0),
                turn: Vec3::new(10.0, 0.0, 20.0),
                size: Vec3::new(0.5, 1.0, 0.25),
            },
            gold.clone(),
        );
        s.get_mut(cube).unwrap().parent = Some(g);
        s.add(
            ObjectKind::Text(TextSpec::default()),
            Transform {
                pos: Vec3::new(-3.0, 0.0, 1.0),
                size: Vec3::new(1.0, 2.0, 1.0),
                ..Transform::default()
            },
            glass.clone(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("round.glb");
        export(&s, None, &path, Format::Glb).unwrap();
        let parts = parse_model(&std::fs::read(&path).unwrap(), "glb").unwrap();
        assert_eq!(parts.len(), 2, "the cube and the text");
        let want = s
            .objects
            .iter()
            .filter(|o| o.kind != ObjectKind::Group)
            .map(|o| crate::editor::world_bounds(&s, o.id).unwrap())
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .unwrap();
        let got = bounds(&parts);
        assert!(got.0.distance(want.0) < 1e-3, "{:?} vs {want:?}", got);
        assert!(got.1.distance(want.1) < 1e-3, "{:?} vs {want:?}", got);
        // Materials come back (the group's cube after the top-level text).
        let names: Vec<_> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Text", "Cube"]);
        let (t, c) = (&parts[0].material, &parts[1].material);
        assert_eq!(c.colour, gold.colour);
        assert!(c.metal && c.mirror > 0.5, "gold is a metal");
        assert!((c.gloss - gold.gloss).abs() < 1e-6);
        assert_eq!(t.colour, glass.colour);
        assert!((t.clear - 0.6).abs() < 1e-6 && (t.gloss - 0.25).abs() < 1e-6);
        assert!(!t.metal);
        // Normals stay unit length through the scaled, turned nodes.
        for p in &parts {
            assert_eq!(p.mesh.normal.len(), p.mesh.pos.len());
            assert!(
                p.mesh
                    .normal
                    .iter()
                    .all(|n| (n.length() - 1.0).abs() < 1e-4)
            );
        }
    }
}
