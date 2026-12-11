//! Model export: Wavefront OBJ (with MTL and picture PNGs) and binary glTF.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use glam::{Mat3, Mat4, Vec3};
use serde_json::{Value, json};

use crate::geom::{Geom, blob_mesh_of, geom_of, tree};
use crate::io::png::write_atomic;
use crate::mesh::{Mesh, mesh_for};
use crate::render::preview::picture_quad;
use crate::scene::{Layout, Material, Object, ObjectKind, Scene, Shape};
use crate::trace::blob;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Obj,
    Glb,
}

/// The format and final path for a picked `path`: the extension wins; with
/// none, the picker's `filter` decides; the default is `.glb`. One
/// exception (R33): the OBJ filter, chosen, turns the suggested `.glb`
/// into `.obj`.
pub fn format_for(path: &Path, filter: Option<&str>) -> (Format, PathBuf) {
    let obj_filter = filter.is_some_and(|f| f.to_ascii_lowercase().contains("*.obj"));
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("obj") => (Format::Obj, path.to_path_buf()),
        Some(e) if obj_filter && e.eq_ignore_ascii_case("glb") => {
            (Format::Obj, path.with_extension("obj"))
        }
        Some(_) => (Format::Glb, path.to_path_buf()),
        None => {
            if obj_filter {
                (Format::Obj, path.with_extension("obj"))
            } else {
                (Format::Glb, path.with_extension("glb"))
            }
        }
    }
}

/// One object ready to write: object-space mesh, its world matrix and
/// material, and the picture's PNG if it has one.
struct Item<'a> {
    obj: &'a Object,
    world: Mat4,
    /// Its matrix within its group: `None`, the object's own; a fused set
    /// of blobs, whose mesh is in its group's space, has none.
    own: Option<Mat4>,
    mesh: Mesh,
    png: Option<Vec<u8>>,
    /// A tree's leaves: its leaf triangles (tag 1) go out in these, as
    /// their own part, after the bark.
    leaves: Option<&'a Material>,
}

impl Item<'_> {
    /// Its parts: (material name suffix, material, triangles), bark first.
    /// A part with no triangles is left out.
    fn parts(&self) -> Vec<(&'static str, &Material, Vec<[u32; 3]>)> {
        let Some(leaves) = self.leaves else {
            return vec![("", export_material(self.obj), self.mesh.tri.clone())];
        };
        let of = |tag: u8| -> Vec<[u32; 3]> {
            let m = &self.mesh;
            (m.tri.iter().enumerate())
                .filter(|(i, _)| m.tag.get(*i).copied().unwrap_or(0) == tag)
                .map(|(_, t)| *t)
                .collect()
        };
        [
            ("", export_material(self.obj), of(tree::BARK)),
            ("_leaves", leaves, of(tree::LEAF)),
        ]
        .into_iter()
        .filter(|p| !p.2.is_empty())
        .collect()
    }
}

/// What goes out: every shown object, or `only` and what's shown in it (a
/// group's things), in scene order.
fn chosen<'a>(scene: &'a Scene, lay: &Layout, only: Option<u64>) -> Vec<&'a Object> {
    let Some(top) = only else {
        return scene
            .objects
            .iter()
            .enumerate()
            .filter(|(i, _)| lay.shown[*i])
            .map(|(_, o)| o)
            .collect();
    };
    let inside: HashSet<u64> = scene.descendants(top).into_iter().collect();
    // Shown up to `top`: hidden things in it, or in a hidden group in it,
    // stay out. (Each is under `top`, so the climb ends there.)
    let shown_in = |o: &Object| {
        let mut at = Some(o);
        while let Some(x) = at.filter(|x| x.id != top) {
            if !x.visible {
                return false;
            }
            at = x
                .parent
                .and_then(|p| lay.index(p))
                .map(|i| &scene.objects[i]);
        }
        true
    };
    scene
        .objects
        .iter()
        .filter(|o| o.id == top || (inside.contains(&o.id) && shown_in(o)))
        .collect()
}

fn items<'a>(scene: &'a Scene, lay: &Layout, only: Option<u64>) -> Vec<Item<'a>> {
    let mut v = Vec::new();
    let picked = chosen(scene, lay, only);
    // Blobs go out fused (those going out), each set once, where its
    // first blob is, as that blob.
    let mut sets: HashMap<usize, blob::Set> = HashMap::new();
    if picked.iter().any(|o| is_blob(&o.kind)) {
        let going: HashSet<usize> = picked.iter().filter_map(|o| lay.index(o.id)).collect();
        sets = blob::sets(scene, lay, |i| going.contains(&i))
            .into_iter()
            .map(|s| (s.members[0], s))
            .collect();
    }
    for obj in picked {
        if is_blob(&obj.kind) {
            let Some(set) = lay.index(obj.id).and_then(|i| sets.remove(&i)) else {
                continue;
            };
            let mesh = blob_mesh_of(&set.blobs).mesh.clone();
            if !mesh.tri.is_empty() {
                v.push(Item {
                    obj,
                    world: set.world,
                    own: Some(Mat4::IDENTITY),
                    mesh,
                    png: None,
                    leaves: None,
                });
            }
            continue;
        }
        if matches!(
            obj.kind,
            ObjectKind::Light(_)
                | ObjectKind::Shape(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane)
        ) {
            continue;
        }
        let Some(g) = geom_of(&obj.kind) else {
            continue;
        };
        let (mesh, png) = match g {
            Geom::Prim(s) => (mesh_for(&s), None),
            Geom::Mesh(m) => (m.mesh.clone(), None),
            Geom::Blobs(b) => (blob_mesh_of(&b).mesh.clone(), None),
            Geom::Picture(p) => (picture_quad(p.half), Some(p.pic.encode_png())),
        };
        if mesh.pos.is_empty() || mesh.tri.is_empty() {
            continue;
        }
        v.push(Item {
            obj,
            world: lay.index(obj.id).map_or(Mat4::IDENTITY, |i| lay.world[i]),
            own: None,
            mesh,
            png,
            leaves: match &obj.kind {
                ObjectKind::Tree(t) => Some(&t.leaves),
                _ => None,
            },
        });
    }
    v
}

fn is_blob(k: &ObjectKind) -> bool {
    matches!(k, ObjectKind::Shape(Shape::Blob { .. }))
}

/// The one flat material `o` is written with: a terrain's Flats (its own
/// material isn't used, R38), else its material.
fn export_material(o: &Object) -> &Material {
    match &o.kind {
        ObjectKind::Terrain(t) => &t.look.flats,
        _ => &o.material,
    }
}

fn clean(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() { "object".into() } else { s }
}

/// Writes the scene (or just object `only`) to `path` as `f`; returns
/// every file written.
pub fn export(
    scene: &Scene,
    only: Option<u64>,
    path: &Path,
    f: Format,
) -> io::Result<Vec<PathBuf>> {
    let lay = scene.layout();
    let items = items(scene, &lay, only);
    if items.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "there's nothing to export",
        ));
    }
    match f {
        Format::Obj => write_obj(&items, path),
        Format::Glb => {
            write_atomic(path, &glb(scene, &lay, only, &items))?;
            Ok(vec![path.to_path_buf()])
        }
    }
}

fn write_obj(items: &[Item], path: &Path) -> io::Result<Vec<PathBuf>> {
    let stem: String = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("model")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mtl_path = path.with_file_name(format!("{stem}.mtl"));
    let mtl_name = mtl_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let mut obj = format!("# Saf3D\nmtllib {mtl_name}\n");
    let mut mtl = String::new();
    let mut files = Vec::new();
    let (mut vo, mut to, mut no) = (1usize, 1usize, 1usize);
    let mut pics = 0;
    for it in items {
        let m = it.world;
        let nm = Mat3::from_mat4(m).inverse().transpose();
        let flip = m.determinant() < 0.0;
        let id = it.obj.id;
        let parts = it.parts();
        // The first part's material opens the object, as for any object;
        // a tree's leaves switch to theirs before their faces.
        let first = parts.first().map_or("", |p| p.0);
        let _ = writeln!(obj, "o {}\nusemtl m{id}{first}", clean(&it.obj.name));
        for p in &it.mesh.pos {
            let w = m.transform_point3(*p);
            let _ = writeln!(obj, "v {} {} {}", w.x, w.y, w.z);
        }
        let uv = it.mesh.uv.len() == it.mesh.pos.len();
        if uv {
            for t in &it.mesh.uv {
                let _ = writeln!(obj, "vt {} {}", t[0], 1.0 - t[1]);
            }
        }
        for n in &it.mesh.normal {
            let w = (nm * *n).normalize_or_zero();
            let _ = writeln!(obj, "vn {} {} {}", w.x, w.y, w.z);
        }
        for (k, (suffix, _, tris)) in parts.iter().enumerate() {
            if k > 0 {
                let _ = writeln!(obj, "usemtl m{id}{suffix}");
            }
            for t in tris {
                let t = if flip { [t[0], t[2], t[1]] } else { *t };
                let c = |i: u32| {
                    let i = i as usize;
                    if uv {
                        format!("{}/{}/{}", vo + i, to + i, no + i)
                    } else {
                        format!("{}//{}", vo + i, no + i)
                    }
                };
                let _ = writeln!(obj, "f {} {} {}", c(t[0]), c(t[1]), c(t[2]));
            }
        }
        vo += it.mesh.pos.len();
        no += it.mesh.normal.len();
        if uv {
            to += it.mesh.uv.len();
        }
        for (suffix, mat, _) in &parts {
            let _ = writeln!(mtl, "newmtl m{id}{suffix}");
            let k = if it.png.is_some() {
                [1.0; 3]
            } else {
                mat.colour
            };
            let _ = writeln!(mtl, "Kd {} {} {}", k[0], k[1], k[2]);
            let _ = writeln!(mtl, "Ks {0} {0} {0}", mat.gloss);
            let _ = writeln!(mtl, "d {}", 1.0 - mat.clear);
            if let Some(png) = &it.png {
                pics += 1;
                let name = format!("{stem}-{pics}.png");
                let p = path.with_file_name(&name);
                write_atomic(&p, png)?;
                files.push(p);
                let _ = writeln!(mtl, "map_Kd {name}\nmap_d {name}");
            }
            mtl.push('\n');
        }
    }
    write_atomic(path, obj.as_bytes())?;
    write_atomic(&mtl_path, mtl.as_bytes())?;
    files.insert(0, path.to_path_buf());
    files.insert(1, mtl_path);
    Ok(files)
}

/// Appends `data` to `bin` (4-aligned) and returns its bufferView index.
fn view(bin: &mut Vec<u8>, views: &mut Vec<Value>, data: &[u8], target: Option<u32>) -> usize {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut v = json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()});
    if let Some(t) = target {
        v["target"] = json!(t);
    }
    bin.extend_from_slice(data);
    views.push(v);
    views.len() - 1
}

fn f32s(it: impl Iterator<Item = f32>) -> Vec<u8> {
    it.flat_map(f32::to_le_bytes).collect()
}

fn pbr(mat: &Material, picture: bool) -> Value {
    let c = mat.colour;
    let alpha = 1.0 - mat.clear;
    let mut pb = json!({
        "baseColorFactor": [c[0], c[1], c[2], alpha],
        "metallicFactor": if mat.metal { 1.0 } else { 0.0 },
        "roughnessFactor": 1.0 - mat.gloss,
    });
    if picture {
        pb["baseColorFactor"] = json!([1.0, 1.0, 1.0, alpha]);
    }
    json!({"pbrMetallicRoughness": pb})
}

/// Binary glTF: a node per item, then a node per group going out, each
/// group the parent of its things' nodes. A node whose group isn't going
/// out sits at the top with its world matrix; the rest carry their own.
fn glb(scene: &Scene, lay: &Layout, only: Option<u64>, items: &[Item]) -> Vec<u8> {
    let mut bin = Vec::new();
    let (mut views, mut accs) = (Vec::new(), Vec::new());
    let (mut meshes, mut nodes, mut mats) = (Vec::new(), Vec::new(), Vec::new());
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    for (i, it) in items.iter().enumerate() {
        let mesh = &it.mesh;
        let parts = it.parts();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &mesh.pos {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let mut attrs = serde_json::Map::new();
        let mut acc = |bin: &mut Vec<u8>,
                       views: &mut Vec<Value>,
                       data: Vec<u8>,
                       target: u32,
                       mut a: Value| {
            let bv = view(bin, views, &data, Some(target));
            a["bufferView"] = json!(bv);
            accs.push(a);
            accs.len() - 1
        };
        let n = mesh.pos.len();
        let a = acc(
            &mut bin,
            &mut views,
            f32s(mesh.pos.iter().flat_map(|p| p.to_array())),
            34962,
            json!({"componentType": 5126, "count": n, "type": "VEC3",
                   "min": lo.to_array(), "max": hi.to_array()}),
        );
        attrs.insert("POSITION".into(), json!(a));
        if mesh.normal.len() == n {
            let a = acc(
                &mut bin,
                &mut views,
                f32s(mesh.normal.iter().flat_map(|p| p.to_array())),
                34962,
                json!({"componentType": 5126, "count": n, "type": "VEC3"}),
            );
            attrs.insert("NORMAL".into(), json!(a));
        }
        if it.png.is_some() && mesh.uv.len() == n {
            let a = acc(
                &mut bin,
                &mut views,
                f32s(mesh.uv.iter().flat_map(|t| *t)),
                34962,
                json!({"componentType": 5126, "count": n, "type": "VEC2"}),
            );
            attrs.insert("TEXCOORD_0".into(), json!(a));
        }
        // A primitive per part (a tree's bark, then its leaves), sharing
        // the vertices.
        let mut prims = Vec::new();
        for (suffix, mat, tris) in &parts {
            let idx: Vec<u8> = tris
                .iter()
                .flatten()
                .flat_map(|i| i.to_le_bytes())
                .collect();
            let ia = acc(
                &mut bin,
                &mut views,
                idx,
                34963,
                json!({"componentType": 5125, "count": tris.len() * 3, "type": "SCALAR"}),
            );
            let mut m = pbr(mat, it.png.is_some());
            m["name"] = json!(format!("m{}{suffix}", it.obj.id));
            let mut pb = m["pbrMetallicRoughness"].clone();
            if let Some(png) = &it.png {
                let bv = view(&mut bin, &mut views, png, None);
                images.push(json!({"bufferView": bv, "mimeType": "image/png"}));
                textures.push(json!({"source": images.len() - 1, "sampler": 0}));
                pb["baseColorTexture"] = json!({"index": textures.len() - 1});
                m["alphaMode"] = json!("MASK");
                m["alphaCutoff"] = json!(0.5);
                m["doubleSided"] = json!(true);
            } else {
                if mat.clear > 0.0 {
                    m["alphaMode"] = json!("BLEND");
                }
                if matches!(it.obj.kind, ObjectKind::Shape(Shape::Disc | Shape::Square)) {
                    m["doubleSided"] = json!(true);
                }
            }
            m["pbrMetallicRoughness"] = pb;
            mats.push(m);
            prims.push(json!({"attributes": attrs.clone(), "indices": ia,
                              "material": mats.len() - 1, "mode": 4}));
        }
        meshes.push(json!({"name": clean(&it.obj.name), "primitives": prims}));
        nodes.push(json!({"name": clean(&it.obj.name), "mesh": i}));
    }
    // Node per object id: the items', then the groups'.
    let mut ids: Vec<u64> = items.iter().map(|it| it.obj.id).collect();
    for o in chosen(scene, lay, only) {
        if o.kind == ObjectKind::Group {
            ids.push(o.id);
            nodes.push(json!({"name": clean(&o.name)}));
        }
    }
    let node_of: HashMap<u64, usize> = ids.iter().enumerate().map(|(n, id)| (*id, n)).collect();
    let mut roots = Vec::new();
    for (n, id) in ids.iter().enumerate() {
        let i = lay.index(*id).expect("going out, so in the scene");
        let o = &scene.objects[i];
        // Its group, if that's going out. A top (which a damaged, looping
        // chain's members are) has none, so the nodes can't loop.
        let up = o
            .parent
            .filter(|_| lay.top[i] != *id)
            .and_then(|p| node_of.get(&p).copied());
        let (own, world) = match items.get(n) {
            Some(it) => (it.own.unwrap_or_else(|| o.at.matrix()), it.world),
            None => (o.at.matrix(), lay.world[i]),
        };
        let mat = match up {
            Some(_) => own,
            None => world,
        };
        nodes[n]["matrix"] = json!(mat.to_cols_array());
        match up {
            Some(p) => {
                let kids = nodes[p]
                    .as_object_mut()
                    .expect("a node")
                    .entry("children")
                    .or_insert_with(|| json!([]));
                kids.as_array_mut().expect("a list").push(json!(n));
            }
            None => roots.push(n),
        }
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "Saf3D"},
        "scene": 0,
        "scenes": [{"nodes": roots}],
        "nodes": nodes, "meshes": meshes, "materials": mats,
        "accessors": accs, "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    if !images.is_empty() {
        root["images"] = json!(images);
        root["textures"] = json!(textures);
        root["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987,
                                   "wrapS": 33071, "wrapT": 33071}]);
    }
    let mut j = serde_json::to_vec(&root).expect("json");
    while !j.len().is_multiple_of(4) {
        j.push(b' ');
    }
    let total = 12 + 8 + j.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(j.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&j);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::assets;
    use crate::scene::{PictureSpec, TextSpec, Transform, new_scene};

    /// Ground + Chrome sphere + Text + Picture; returns the ids of the
    /// sphere and the picture too.
    fn scene() -> (Scene, u64, u64) {
        assets::test_dir();
        let mut s = new_scene();
        let sphere = s.objects[1].id;
        let at = Transform {
            pos: Vec3::new(2.0, 1.0, 0.0),
            turn: Vec3::new(0.0, 30.0, 0.0),
            size: Vec3::new(1.0, 2.0, 1.0),
        };
        s.add(
            ObjectKind::Text(TextSpec::default()),
            at,
            Material::default(),
        );
        let png = crate::io::png::encode_png(4, 2, &[200u8; 32]);
        let asset = assets::put(&png, "png").unwrap();
        let pic = s.add(
            ObjectKind::Picture(PictureSpec { asset, aspect: 2.0 }),
            Transform::default(),
            Material {
                clear: 0.25,
                ..Material::default()
            },
        );
        (s, sphere, pic)
    }

    #[test]
    fn glb_is_valid_gltf() {
        let (s, sphere, pic) = scene();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.glb");
        export(&s, None, &p, Format::Glb).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let g = gltf::Gltf::from_slice(&bytes).unwrap();
        assert_eq!(g.nodes().count(), 3);
        for m in g.meshes() {
            for pr in m.primitives() {
                let a = pr.get(&gltf::Semantic::Positions).unwrap();
                assert!(a.min().is_some() && a.max().is_some());
            }
        }
        let by = |name: String| g.materials().find(|m| m.name() == Some(&name)).unwrap();
        let pm = by(format!("m{pic}"));
        assert_eq!(pm.alpha_mode(), gltf::material::AlphaMode::Mask);
        assert!(pm.pbr_metallic_roughness().base_color_texture().is_some());
        assert_eq!(
            by(format!("m{sphere}"))
                .pbr_metallic_roughness()
                .metallic_factor(),
            1.0
        );
    }

    #[test]
    fn obj_indices_in_range() {
        let (s, _, _) = scene();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.obj");
        let files = export(&s, None, &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        let count = |k: &str| txt.lines().filter(|l| l.starts_with(k)).count();
        assert_eq!(count("o "), 3);
        let (nv, nt, nn) = (count("v "), count("vt "), count("vn "));
        for l in txt.lines().filter(|l| l.starts_with("f ")) {
            for c in l[2..].split(' ') {
                let mut it = c.split('/');
                let v: usize = it.next().unwrap().parse().unwrap();
                let t = it.next().unwrap();
                let n: usize = it.next().unwrap().parse().unwrap();
                assert!(v >= 1 && v <= nv && n >= 1 && n <= nn);
                if !t.is_empty() {
                    assert!(t.parse::<usize>().unwrap() <= nt);
                }
            }
        }
        let mtl = std::fs::read_to_string(p.with_extension("mtl")).unwrap();
        for l in txt.lines().filter(|l| l.starts_with("usemtl ")) {
            assert!(mtl.contains(&format!("newmtl {}\n", &l[7..])));
        }
        assert!(mtl.contains("d 0.75"));
        let png = d.path().join("a-1.png");
        assert!(png.exists() && files.contains(&png));
        assert!(mtl.contains("map_Kd a-1.png"));
    }

    #[test]
    fn only_one_object() {
        let (s, sphere, _) = scene();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.obj");
        export(&s, Some(sphere), &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        assert_eq!(txt.lines().filter(|l| l.starts_with("o ")).count(), 1);
    }

    #[test]
    fn format_by_extension() {
        let f = |p: &str, fl| format_for(Path::new(p), fl);
        assert_eq!(f("a.obj", None), (Format::Obj, "a.obj".into()));
        for e in ["a.glb", "a.gltf", "a.xyz"] {
            assert_eq!(f(e, None), (Format::Glb, e.into()));
        }
        assert_eq!(f("a", Some("OBJ (*.obj)")), (Format::Obj, "a.obj".into()));
        assert_eq!(f("a", None), (Format::Glb, "a.glb".into()));
        // R33: the OBJ filter, chosen, beats the suggested `.glb`.
        let obj = Some("OBJ (*.obj)");
        assert_eq!(f("a.glb", obj), (Format::Obj, "a.obj".into()));
        assert_eq!(f("a.GLB", obj), (Format::Obj, "a.obj".into()));
        assert_eq!(f("a.obj", obj), (Format::Obj, "a.obj".into()));
        // Any other extension keeps the rule.
        assert_eq!(f("a.xyz", obj), (Format::Glb, "a.xyz".into()));
        let glb = Some("glTF binary (*.glb)");
        assert_eq!(f("a.glb", glb), (Format::Glb, "a.glb".into()));
        assert_eq!(f("a.obj", glb), (Format::Obj, "a.obj".into()));
    }

    #[test]
    fn hidden_lights_planes_left_out() {
        let (mut s, sphere, pic) = scene();
        s.objects.iter_mut().find(|o| o.id == pic).unwrap().visible = false;
        s.add(
            ObjectKind::Shape(Shape::Water),
            Transform::default(),
            Material::default(),
        );
        s.add(
            ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 1.0, 5.0)),
            Transform::default(),
            Material::default(),
        );
        let ids: Vec<u64> = items(&s, &s.layout(), None)
            .iter()
            .map(|i| i.obj.id)
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&sphere) && !ids.contains(&pic));
    }

    /// A fused set of blobs goes out once, as its first blob (name and
    /// material), its mesh in its group's space; picked alone, a blob is
    /// its own set.
    #[test]
    fn blob_set_exports_once() {
        let mut s = new_scene();
        s.objects.clear();
        let blob = |s: &mut Scene, x: f32, name: &str| {
            let at = Transform {
                pos: Vec3::new(x, 0.0, 0.0),
                ..Transform::default()
            };
            let id = s.add(
                ObjectKind::Shape(Shape::Blob { strength: 1.0 }),
                at,
                Material::default(),
            );
            s.get_mut(id).unwrap().name = name.into();
            id
        };
        blob(&mut s, 0.0, "a");
        blob(&mut s, 1.2, "b");
        let g = s.add(
            ObjectKind::Group,
            Transform {
                pos: Vec3::new(0.0, 3.0, 0.0),
                ..Transform::default()
            },
            Material::default(),
        );
        let (c, d) = (blob(&mut s, 0.0, "c"), blob(&mut s, 1.2, "d"));
        for k in [c, d] {
            s.get_mut(k).unwrap().parent = Some(g);
        }
        let lay = s.layout();
        let all = items(&s, &lay, None);
        let names: Vec<&str> = all.iter().map(|i| i.obj.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        // In the group's space, placed by it.
        assert_eq!(all[1].world, s.world_matrix(g));
        let (lo, hi) = crate::geom::bvh::mesh_bounds(&all[1].mesh);
        assert!(lo.y < -0.6 && hi.y > 0.6 && hi.y < 1.0, "{lo} {hi}");
        assert!(lo.x < -0.6 && hi.x > 1.8, "both fused: {lo} {hi}");
        // A group going out carries its set's node, unmoved.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.glb");
        export(&s, None, &p, Format::Glb).unwrap();
        let gl = gltf::Gltf::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(gl.meshes().count(), 2);
        let node = |n: &str| gl.nodes().find(|x| x.name() == Some(n)).unwrap();
        let ident = Mat4::IDENTITY.to_cols_array_2d();
        assert_eq!(node("c").transform().matrix(), ident);
        assert!(node("Group").children().any(|k| k.name() == Some("c")));
        assert_eq!(node("a").transform().matrix(), ident);
        // OBJ: in the world.
        let p = dir.path().join("b.obj");
        export(&s, None, &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        assert_eq!(txt.lines().filter(|l| l.starts_with("o ")).count(), 2);
        // One blob alone: its own set; the group: its set.
        let one = items(&s, &lay, Some(d));
        assert_eq!(one.len(), 1);
        let (lo, hi) = crate::geom::bvh::mesh_bounds(&one[0].mesh);
        assert!(hi.x - lo.x < 1.6, "d alone: {lo} {hi}");
        let grp = items(&s, &lay, Some(g));
        assert_eq!(grp.len(), 1);
        assert_eq!(grp[0].obj.id, c);
    }

    #[test]
    fn export_skips_slab_and_clouds() {
        let (mut s, sphere, pic) = scene();
        let all = items(&s, &s.layout(), None).len();
        let layers: Vec<u64> = [Shape::Slab, Shape::CloudPlane]
            .into_iter()
            .map(|shape| {
                s.add(
                    ObjectKind::Shape(shape),
                    Transform::default(),
                    Material::default(),
                )
            })
            .collect();
        let ids: Vec<u64> = items(&s, &s.layout(), None)
            .iter()
            .map(|i| i.obj.id)
            .collect();
        assert_eq!(ids.len(), all, "{ids:?}");
        assert!(ids.contains(&sphere) && ids.contains(&pic));
        assert!(!layers.iter().any(|l| ids.contains(l)));
    }

    fn text(t: &str) -> ObjectKind {
        ObjectKind::Text(TextSpec {
            text: t.into(),
            ..TextSpec::default()
        })
    }

    #[test]
    fn empty_text_is_skipped() {
        assets::test_dir();
        let mut s = new_scene();
        s.add(text("  "), Transform::default(), Material::default());
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.glb");
        export(&s, None, &p, Format::Glb).unwrap();
        let g = gltf::Gltf::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(g.nodes().count(), 1);
        let mut e = new_scene();
        e.objects.truncate(1);
        e.add(text(" "), Transform::default(), Material::default());
        assert!(export(&e, None, &p, Format::Glb).is_err());
    }

    #[test]
    fn spaces_in_the_name_are_kept_out_of_sidecars() {
        let (s, _, _) = scene();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("My Scene.obj");
        export(&s, None, &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        assert!(txt.contains("mtllib My_Scene.mtl\n"));
        assert!(d.path().join("My_Scene.mtl").exists());
        let mtl = std::fs::read_to_string(d.path().join("My_Scene.mtl")).unwrap();
        assert!(mtl.contains("map_Kd My_Scene-1.png\n"));
        assert!(d.path().join("My_Scene-1.png").exists());
    }

    #[test]
    fn mirrored_object_flips_winding_and_offsets_run_on() {
        assets::test_dir();
        let mut s = new_scene();
        s.objects.clear();
        let a = s.add(
            ObjectKind::Shape(Shape::Cube),
            Transform::default(),
            Material::default(),
        );
        let b = s.add(
            ObjectKind::Shape(Shape::Cube),
            Transform {
                size: Vec3::new(-1.0, 2.0, 1.0),
                ..Transform::default()
            },
            Material::default(),
        );
        let n = mesh_for(&Shape::Cube).pos.len();
        let tri = mesh_for(&Shape::Cube).tri[0];
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.obj");
        export(&s, None, &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        let faces: Vec<Vec<usize>> = txt
            .lines()
            .filter(|l| l.starts_with("f "))
            .map(|l| {
                l[2..]
                    .split(' ')
                    .map(|c| c.split('/').next().unwrap().parse().unwrap())
                    .collect()
            })
            .collect();
        let per = mesh_for(&Shape::Cube).tri.len();
        assert_eq!(faces.len(), per * 2);
        let t = |i: u32| i as usize + 1;
        assert_eq!(faces[0], vec![t(tri[0]), t(tri[1]), t(tri[2])]);
        // Second object: offset by the first's vertex count, winding flipped.
        let o = n;
        assert_eq!(
            faces[per],
            vec![o + t(tri[0]), o + t(tri[2]), o + t(tri[1])]
        );
        // The mirrored object's normals stay outward: the +x face of the
        // cube lands on -x, so the normal for a vertex at x=-1 points -x.
        let vs: Vec<Vec<f32>> = txt
            .lines()
            .filter(|l| l.starts_with("v "))
            .map(|l| l[2..].split(' ').map(|x| x.parse().unwrap()).collect())
            .collect();
        let ns: Vec<Vec<f32>> = txt
            .lines()
            .filter(|l| l.starts_with("vn "))
            .map(|l| l[3..].split(' ').map(|x| x.parse().unwrap()).collect())
            .collect();
        let m = mesh_for(&Shape::Cube);
        let _ = (a, b);
        for i in 0..n {
            let (v, nn) = (&vs[n + i], &ns[n + i]);
            let expect = Vec3::new(-m.normal[i].x, m.normal[i].y, m.normal[i].z);
            assert!((Vec3::new(nn[0], nn[1], nn[2]) - expect).length() < 1e-4);
            assert!((v[0] + m.pos[i].x).abs() < 1e-4);
        }
    }
    #[test]
    fn terrain_exports_its_flats_colour() {
        assets::test_dir();
        let mut s = new_scene();
        s.objects.clear();
        let h = crate::terrain::generate::generate(crate::scene::Style::Hills, 128, 0.5, 1);
        let mut spec = crate::scene::TerrainSpec::new(crate::terrain::keep(&h).unwrap(), 128);
        spec.look.flats.colour = [0.1, 0.6, 0.2];
        let own = Material {
            colour: [0.9, 0.0, 0.9],
            ..Material::default()
        };
        let id = s.add(ObjectKind::Terrain(spec), Transform::default(), own);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.glb");
        export(&s, None, &p, Format::Glb).unwrap();
        let g = gltf::Gltf::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        let m = g.materials().find(|m| m.name() == Some(&format!("m{id}")));
        assert_eq!(
            m.unwrap().pbr_metallic_roughness().base_color_factor(),
            [0.1, 0.6, 0.2, 1.0]
        );
        let p = d.path().join("t.obj");
        export(&s, None, &p, Format::Obj).unwrap();
        let mtl = std::fs::read_to_string(p.with_extension("mtl")).unwrap();
        assert!(mtl.contains("Kd 0.1 0.6 0.2\n"), "{mtl}");
    }

    /// A tree goes out as one mesh in two parts: its bark in its own
    /// material, its leaves in theirs (two glTF primitives; two OBJ
    /// `usemtl` groups).
    #[test]
    fn tree_exports_bark_and_leaves() {
        assets::test_dir();
        let mut s = new_scene();
        s.objects.clear();
        let mut spec = crate::scene::TreeSpec::default();
        spec.leaves.colour = [0.1, 0.6, 0.2];
        let bark = Material {
            colour: [0.5, 0.3, 0.1],
            ..Material::default()
        };
        let id = s.add(ObjectKind::Tree(spec.clone()), Transform::default(), bark);
        let m = crate::geom::tree::tree_mesh(&spec);
        let leaf_tris = m.tag.iter().filter(|t| **t == 1).count();
        let bark_tris = m.tri.len() - leaf_tris;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.glb");
        export(&s, None, &p, Format::Glb).unwrap();
        let g = gltf::Gltf::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!((g.meshes().count(), g.nodes().count()), (1, 1));
        let mesh = g.meshes().next().unwrap();
        let parts: Vec<_> = mesh
            .primitives()
            .map(|pr| {
                let mat = pr.material();
                (
                    mat.name().unwrap().to_string(),
                    mat.pbr_metallic_roughness().base_color_factor(),
                    pr.indices().unwrap().count(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                (format!("m{id}"), [0.5, 0.3, 0.1, 1.0], bark_tris * 3),
                (format!("m{id}_leaves"), [0.1, 0.6, 0.2, 1.0], leaf_tris * 3),
            ]
        );
        let p = d.path().join("t.obj");
        export(&s, None, &p, Format::Obj).unwrap();
        let txt = std::fs::read_to_string(&p).unwrap();
        let mtl = std::fs::read_to_string(p.with_extension("mtl")).unwrap();
        // Faces under each usemtl.
        let mut faces: Vec<(String, usize)> = Vec::new();
        for l in txt.lines() {
            if let Some(name) = l.strip_prefix("usemtl ") {
                faces.push((name.to_string(), 0));
            } else if l.starts_with("f ") {
                faces.last_mut().unwrap().1 += 1;
            }
        }
        assert_eq!(
            faces,
            [
                (format!("m{id}"), bark_tris),
                (format!("m{id}_leaves"), leaf_tris)
            ]
        );
        assert!(
            mtl.contains(&format!("newmtl m{id}\nKd 0.5 0.3 0.1\n")),
            "{mtl}"
        );
        assert!(
            mtl.contains(&format!("newmtl m{id}_leaves\nKd 0.1 0.6 0.2\n")),
            "{mtl}"
        );
    }
}
