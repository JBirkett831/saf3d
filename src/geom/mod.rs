//! 2D and 3D geometry built from text, logos and pictures.

pub mod blob_mesh;
pub mod bvh;
pub mod extrude;
pub mod model;
pub mod outline;
pub mod picture;
pub mod rock;
pub mod terrain_mesh;
pub mod tree;

pub use bvh::Bvh;
pub use picture::Picture;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Vec2, Vec3};

use crate::io::assets;
use crate::mesh::Mesh;
use crate::scene::{ModelSpec, ObjectKind, Scene, Shape};
use crate::trace::blob::Blobs;

/// What the tracer, the preview and export see of an object.
#[derive(Clone, Debug)]
pub enum Geom {
    Prim(Shape),
    Mesh(Arc<MeshGeom>),
    Picture(Arc<PictureGeom>),
    /// A fused set of blobs: a field, in its parent's space (see
    /// `trace::blob`). Built by the tracer per set, never by `geom_of`.
    Blobs(Arc<Blobs>),
}

/// An extruded text or logo, a terrain slab or a model's part, in object
/// space.
#[derive(Debug)]
pub struct MeshGeom {
    pub mesh: Mesh,
    /// Built on the first trace or pick: the preview never needs it, and
    /// it is most of a text's cost.
    bvh: OnceLock<Bvh>,
    /// The mesh's box (the same as the BVH's).
    bounds: (Vec3, Vec3),
    /// The cache key: FNV-1a of the kind's JSON.
    pub key: u64,
}

impl MeshGeom {
    pub fn new(mesh: Mesh, key: u64) -> MeshGeom {
        MeshGeom {
            bounds: bvh::mesh_bounds(&mesh),
            mesh,
            bvh: OnceLock::new(),
            key,
        }
    }

    /// The BVH, built on first use.
    pub fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| Bvh::new(&self.mesh))
    }

    /// The mesh's box, lowest corner first (zero for an empty mesh).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.bounds
    }
}

/// A picture quad in the XY plane at z = 0, `half` its half-size.
#[derive(Debug)]
pub struct PictureGeom {
    pub pic: Picture,
    pub half: Vec2,
    pub key: u64,
}

impl PictureGeom {
    /// Texture coordinates of object-space point `local`: u across, v down.
    pub fn uv(&self, local: Vec3) -> (f32, f32) {
        (
            (local.x / self.half.x + 1.0) * 0.5,
            (1.0 - local.y / self.half.y) * 0.5,
        )
    }

    /// Linear RGB and alpha of the picture at `local`.
    pub fn texel_at(&self, local: Vec3) -> [f32; 4] {
        let (u, v) = self.uv(local);
        self.pic.texel(u, v)
    }
}

/// The geometry cache holds at most this many texts, logos and pictures…
const CACHE_MAX: usize = 128;
/// …and at most this many triangles between them (a single bigger one is
/// still kept, alone).
const CACHE_TRIS: usize = 8_000_000;
/// A cached picture weighs 2 triangles plus one per this many texels.
const TEXELS_PER_TRI: usize = 4;

/// How much `g` counts against `CACHE_TRIS`.
fn weight(g: &Geom) -> usize {
    match g {
        Geom::Prim(_) | Geom::Blobs(_) => 0,
        Geom::Mesh(m) => m.mesh.tri.len(),
        Geom::Picture(p) => 2 + p.pic.w as usize * p.pic.h as usize / TEXELS_PER_TRI,
    }
}

/// Key → (last use, geometry), least recently used out first.
#[derive(Default)]
struct Cache {
    map: HashMap<u64, (u64, Geom)>,
    clock: u64,
    /// Total `weight` of the entries.
    tris: usize,
}

impl Cache {
    fn get(&mut self, key: u64) -> Option<Geom> {
        self.clock += 1;
        let now = self.clock;
        self.map.get_mut(&key).map(|e| {
            e.0 = now;
            e.1.clone()
        })
    }

    /// Keeps `g` under `key`, then drops the least recently used others
    /// while there are more than `max` entries or `max_tris` triangles.
    fn put(&mut self, key: u64, g: Geom, max: usize, max_tris: usize) {
        self.clock += 1;
        self.tris += weight(&g);
        if let Some((_, old)) = self.map.insert(key, (self.clock, g)) {
            self.tris -= weight(&old);
        }
        while self.map.len() > max || self.tris > max_tris {
            let oldest = self
                .map
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, e)| e.0)
                .map(|(k, _)| *k);
            let Some(k) = oldest else { break };
            if let Some((_, old)) = self.map.remove(&k) {
                self.tris -= weight(&old);
            }
        }
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Cache::default))
}

/// The geometry of `kind`: `None` for lights and groups, and for a logo,
/// picture, terrain or model whose asset is missing or can't be read.
/// Texts, logos, pictures and terrains are built once and cached by
/// `geom_key`; the cache keeps the most recently used, up to 128 of them
/// and 8M triangles. A model's parts are kept apart (see [`model_parts`]).
pub fn geom_of(kind: &ObjectKind) -> Option<Geom> {
    match kind {
        // A blob has no shape of its own: it fuses with its siblings
        // into a set (`trace::blob::sets`).
        ObjectKind::Shape(Shape::Blob { .. }) => return None,
        ObjectKind::Shape(s) => return Some(Geom::Prim(*s)),
        ObjectKind::Light(_) | ObjectKind::Group => return None,
        ObjectKind::Model(m) => {
            let parts = model_parts(&m.asset)?;
            return parts.get(m.part as usize).cloned().map(Geom::Mesh);
        }
        _ => {}
    }
    let key = geom_key(kind)?;
    if let Some(g) = with_cache(|c| c.get(key)) {
        return Some(g);
    }
    // Built outside the lock: a long text or logo mustn't hold up others.
    let g = build(kind, key)?;
    with_cache(|c| c.put(key, g.clone(), CACHE_MAX, CACHE_TRIS));
    Some(g)
}

/// The mesh of the fused blobs `b`, in their parent's space: marching
/// cubes over their box ([`blob_mesh::blob_mesh`]), cached by `b.key` with
/// the texts and logos (and against the same triangle budget). For export;
/// the preview builds its own (a drag would flood this cache).
pub fn blob_mesh_of(b: &Blobs) -> Arc<MeshGeom> {
    if let Some(Geom::Mesh(m)) = with_cache(|c| c.get(b.key)) {
        return m;
    }
    let m = Arc::new(MeshGeom::new(blob_mesh::blob_mesh(b), b.key));
    with_cache(|c| c.put(b.key, Geom::Mesh(m.clone()), CACHE_MAX, CACHE_TRIS));
    m
}

/// Whether `kind`'s geometry has been built and is in the cache.
#[cfg(test)]
pub fn is_cached(kind: &ObjectKind) -> bool {
    geom_key(kind).is_some_and(|k| with_cache(|c| c.map.contains_key(&k)))
}

/// The key `geom_of` caches `kind`'s geometry under: FNV-1a of its JSON,
/// or for a terrain of just its heights asset and resolution (its brush
/// and look don't change the mesh), and for a tree of its shape alone (its
/// leaves' material doesn't). Cheap next to building it; the preview keys
/// its GPU meshes by it.
pub fn geom_key(kind: &ObjectKind) -> Option<u64> {
    if let ObjectKind::Terrain(t) = kind {
        let mut id = format!("terrain\0{}\0{}", t.heights, t.res);
        if t.symmetric {
            id.push_str("\0lattice");
        }
        return Some(assets::fnv1a(id.as_bytes()));
    }
    if let ObjectKind::Tree(t) = kind {
        let id = format!(
            "tree\0{:?}\0{}\0{:08x}\0{:08x}\0{}\0{:08x}\0{:08x}",
            t.kind,
            t.seed,
            t.height.to_bits(),
            t.trunk.to_bits(),
            t.branches,
            t.leaf_size.to_bits(),
            t.leaf_density.to_bits()
        );
        return Some(assets::fnv1a(id.as_bytes()));
    }
    Some(assets::fnv1a(serde_json::to_string(kind).ok()?.as_bytes()))
}

fn build(kind: &ObjectKind, key: u64) -> Option<Geom> {
    let mesh = |mesh: Mesh| Geom::Mesh(Arc::new(MeshGeom::new(mesh, key)));
    let read = |name: &str| std::fs::read(assets::path(name)?).ok();
    Some(match kind {
        ObjectKind::Text(t) => mesh(extrude::extrude(
            &outline::text_outline(t),
            t.depth,
            t.front,
            t.back,
        )),
        ObjectKind::Logo(l) => {
            let svg = outline::svg_outline(&read(&l.asset)?).ok()?;
            mesh(extrude::extrude(&svg.outline, l.depth, l.front, l.back))
        }
        ObjectKind::Picture(p) => {
            let pic = Picture::decode(&read(&p.asset)?)?;
            let a = pic.aspect();
            let half = if a >= 1.0 {
                Vec2::new(1.0, 1.0 / a)
            } else {
                Vec2::new(a, 1.0)
            };
            Geom::Picture(Arc::new(PictureGeom { pic, half, key }))
        }
        ObjectKind::Terrain(t) => {
            let heights = crate::terrain::load(&t.heights)?;
            mesh(if t.symmetric {
                terrain_mesh::lattice_mesh(&heights)
            } else {
                terrain_mesh::terrain_mesh(&heights)
            })
        }
        ObjectKind::Rock(r) => mesh(rock::rock_mesh(r)),
        ObjectKind::Tree(t) => mesh(tree::tree_mesh(t)),
        ObjectKind::Shape(_) | ObjectKind::Light(_) | ObjectKind::Group | ObjectKind::Model(_) => {
            return None;
        }
    })
}

/// A model's parts, in order.
pub type Parts = Arc<[Arc<MeshGeom>]>;

/// Models read so far, by asset name, the most recently used last.
static MODELS: Mutex<Vec<(String, Parts)>> = Mutex::new(Vec::new());
/// The most models kept (with [`CACHE_TRIS`] between them; the newest
/// one is always kept).
const MODELS_MAX: usize = 32;

/// The parts of model asset `name`, each as its own mesh: the file is read
/// once for all of them, then kept with the most recently used 32 models
/// (up to 8M triangles). `None` if it's missing or can't be read.
pub fn model_parts(name: &str) -> Option<Parts> {
    {
        let mut kept = MODELS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = kept.iter().position(|(n, _)| n == name) {
            let e = kept.remove(i);
            let parts = e.1.clone();
            kept.push(e);
            return Some(parts);
        }
    }
    // Read outside the lock: a big model mustn't hold up the others.
    let ext = name.rsplit_once('.')?.1;
    let bytes = std::fs::read(assets::path(name)?).ok()?;
    let parts = model::parse_model(&bytes, ext).ok()?;
    Some(remember_model(name, parts.into_iter().map(|p| p.mesh)))
}

/// Keeps `meshes` as model asset `name`'s parts, in order: what an import
/// does with the parts it has just read, so they aren't read again.
pub fn remember_model(name: &str, meshes: impl IntoIterator<Item = Mesh>) -> Parts {
    let parts: Parts = meshes
        .into_iter()
        .enumerate()
        .map(|(i, mesh)| {
            let kind = ObjectKind::Model(ModelSpec {
                asset: name.to_string(),
                part: i as u32,
            });
            Arc::new(MeshGeom::new(mesh, geom_key(&kind).unwrap_or_default()))
        })
        .collect();
    let tris = |p: &[Arc<MeshGeom>]| p.iter().map(|g| g.mesh.tri.len()).sum::<usize>();
    let mut kept = MODELS.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(n, _)| n != name);
    kept.push((name.to_string(), parts.clone()));
    while kept.len() > 1
        && (kept.len() > MODELS_MAX
            || kept.iter().map(|(_, p)| tris(p)).sum::<usize>() > CACHE_TRIS)
    {
        kept.remove(0);
    }
    parts
}

/// Picture textures decoded so far, by asset name, the most recently used
/// last.
static TEXTURES: Mutex<Vec<(String, Arc<Picture>)>> = Mutex::new(Vec::new());
/// The most textures kept, and the most texels between them (the newest
/// one is always kept).
const TEXTURES_MAX: usize = 16;
const TEXTURE_TEXELS: usize = 16 << 20;

/// Picture texture asset `name`, decoded: read once, then kept with the
/// most recently used 16 (up to 16M texels). `None` if it's missing or
/// can't be read (and then tried afresh next time).
pub fn texture_of(name: &str) -> Option<Arc<Picture>> {
    {
        let mut kept = TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = kept.iter().position(|(n, _)| n == name) {
            let e = kept.remove(i);
            let pic = e.1.clone();
            kept.push(e);
            return Some(pic);
        }
    }
    // Read outside the lock: a big picture mustn't hold up the others.
    let path = assets::path(name)?;
    let pic = match std::fs::read(&path).map(|b| Picture::decode(&b)) {
        Ok(Some(p)) => Arc::new(p),
        Ok(None) => {
            eprintln!("saf3d: can't decode the picture texture {}", path.display());
            return None;
        }
        Err(e) => {
            eprintln!("saf3d: can't read {}: {e}", path.display());
            return None;
        }
    };
    let texels = |p: &Picture| p.w as usize * p.h as usize;
    let mut kept = TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(n, _)| n != name);
    kept.push((name.to_string(), pic.clone()));
    while kept.len() > 1
        && (kept.len() > TEXTURES_MAX
            || kept.iter().map(|(_, p)| texels(p)).sum::<usize>() > TEXTURE_TEXELS)
    {
        kept.remove(0);
    }
    Some(pic)
}

/// Whether a logo, picture, terrain, model or picture texture in `scene`
/// (shown or hidden) names an asset that isn't in the asset folder.
pub fn missing_assets(scene: &Scene) -> bool {
    scene.asset_names().any(|n| assets::path(n).is_none())
}

/// Whether a terrain in `scene` (shown or hidden) names heights that
/// aren't in the asset folder.
pub fn missing_terrain(scene: &Scene) -> bool {
    scene.objects.iter().any(|o| match &o.kind {
        ObjectKind::Terrain(t) => assets::path(&t.heights).is_none(),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::TextSpec;

    fn text(s: &str) -> ObjectKind {
        ObjectKind::Text(TextSpec {
            text: s.to_string(),
            ..TextSpec::default()
        })
    }

    #[test]
    fn same_kind_shares_one_geometry() {
        let (Some(Geom::Mesh(a)), Some(Geom::Mesh(b))) =
            (geom_of(&text("cache me")), geom_of(&text("cache me")))
        else {
            panic!("text is a mesh");
        };
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!a.mesh.tri.is_empty());
        let Some(Geom::Mesh(c)) = geom_of(&text("cache me too")) else {
            panic!()
        };
        assert_ne!(a.key, c.key);
        assert!(matches!(
            geom_of(&ObjectKind::Shape(Shape::Cube)),
            Some(Geom::Prim(Shape::Cube))
        ));
    }

    /// The preview never needs the BVH: `geom_of` leaves it to the first
    /// trace or pick, and the mesh's own box matches the BVH's.
    #[test]
    fn bvh_is_built_on_first_use() {
        let Some(Geom::Mesh(m)) = geom_of(&text("lazy BVH")) else {
            panic!("text is a mesh");
        };
        assert!(m.bvh.get().is_none(), "not built by geom_of");
        let (lo, hi) = m.bounds();
        assert!(hi.x > lo.x && hi.y > lo.y && hi.z > lo.z);
        assert_eq!(m.bvh().bounds(), (lo, hi));
        assert!(m.bvh.get().is_some(), "built once asked for");
        assert!(std::ptr::eq(m.bvh(), m.bvh()), "and kept");
    }

    /// A cached mesh of `n` (degenerate) triangles.
    fn mesh_of(n: usize, key: u64) -> Geom {
        let mesh = Mesh {
            pos: vec![Vec3::ZERO; 3],
            normal: Vec::new(),
            tri: vec![[0, 1, 2]; n],
            uv: Vec::new(),
            tag: Vec::new(),
        };
        Geom::Mesh(Arc::new(MeshGeom::new(mesh, key)))
    }

    #[test]
    fn cache_evicts_least_recent_past_the_triangle_budget() {
        let mut c = Cache::default();
        let (max, tris) = (10, 250);
        for k in 1..=3 {
            c.put(k, mesh_of(100, k), max, tris);
        }
        // 300 > 250: the oldest (1) went; 2 and 3 stay.
        assert!(c.get(1).is_none());
        assert!(c.get(2).is_some() && c.get(3).is_some());
        assert_eq!(c.tris, 200);
        // Using 2 makes 3 the least recent.
        c.get(2);
        c.put(4, mesh_of(100, 4), max, tris);
        assert!(c.get(3).is_none() && c.get(2).is_some() && c.get(4).is_some());
        // One mesh over the whole budget stays, alone.
        c.put(5, mesh_of(1000, 5), max, tris);
        assert!(c.get(5).is_some());
        assert_eq!((c.map.len(), c.tris), (1, 1000));
        // Pictures weigh in by their texels.
        let pic = Geom::Picture(Arc::new(PictureGeom {
            pic: Picture {
                w: 20,
                h: 20,
                rgba: vec![0; 1600],
            },
            half: Vec2::ONE,
            key: 6,
        }));
        assert_eq!(weight(&pic), 2 + 400 / TEXELS_PER_TRI);
        // The entry count bounds it too.
        let mut c = Cache::default();
        for k in 0..5 {
            c.put(k, mesh_of(1, k), 3, tris);
        }
        assert_eq!(c.map.len(), 3);
        assert!(c.get(0).is_none() && c.get(4).is_some());
    }

    /// What one edit of a long text costs the window thread: `geom_of`
    /// on a text not yet cached. `cargo test --release text_geom_edit_speed
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn text_geom_edit_speed() {
        for len in [20, 200, 1000] {
            let base: String = "The quick brown fox jumps over the lazy dog. "
                .chars()
                .cycle()
                .take(len - 2)
                .collect();
            let (mut ms, mut bvh) = (Vec::new(), Vec::new());
            for i in 0..5 {
                let kind = text(&format!("{base}{i:02}"));
                let t = std::time::Instant::now();
                let Some(Geom::Mesh(m)) = geom_of(&kind) else {
                    panic!("text is a mesh")
                };
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                // What the first trace or pick adds, off the edit path.
                let t = std::time::Instant::now();
                m.bvh();
                bvh.push(t.elapsed().as_secs_f64() * 1e3);
            }
            ms.sort_by(f64::total_cmp);
            bvh.sort_by(f64::total_cmp);
            eprintln!(
                "{len} chars: geom_of median {:.1} ms (all {ms:.1?}); first bvh() median {:.1} ms",
                ms[2], bvh[2]
            );
        }
    }

    /// A terrain's mesh follows its heights and resolution only: a brush or
    /// look change keeps the cached mesh.
    #[test]
    fn terrain_keyed_by_heights_and_res() {
        assets::test_dir();
        let h = crate::terrain::Heights::flat(16, 0.25);
        let asset = crate::terrain::keep(&h).unwrap();
        let spec = crate::scene::TerrainSpec::new(asset, 16);
        let mut other = spec.clone();
        other.strength = 0.9;
        other.look.snow_line = 0.2;
        let (Some(Geom::Mesh(a)), Some(Geom::Mesh(b))) = (
            geom_of(&ObjectKind::Terrain(spec.clone())),
            geom_of(&ObjectKind::Terrain(other)),
        ) else {
            panic!("a terrain is a mesh");
        };
        assert!(Arc::ptr_eq(&a, &b));
        let mut bigger = spec.clone();
        bigger.res = 32;
        assert_ne!(
            geom_key(&ObjectKind::Terrain(spec)),
            geom_key(&ObjectKind::Terrain(bigger))
        );
        let (lo, hi) = a.bounds();
        assert!(lo.distance(Vec3::new(-1.0, 0.0, -1.0)) < 1e-3, "{lo}");
        assert!(hi.distance(Vec3::new(1.0, 0.25, 1.0)) < 1e-3, "{hi}");
    }

    /// A tree's mesh follows its shape only: a leaves material change
    /// keeps the cached mesh; a shape change makes a new one.
    #[test]
    fn tree_keyed_by_shape_not_leaves() {
        let spec = crate::scene::TreeSpec::default();
        let mut green = spec.clone();
        green.leaves.colour = [0.0, 1.0, 0.0];
        green.leaves.gloss = 0.9;
        let (a, b) = (ObjectKind::Tree(spec.clone()), ObjectKind::Tree(green));
        assert_eq!(geom_key(&a), geom_key(&b));
        let (Some(Geom::Mesh(ma)), Some(Geom::Mesh(mb))) = (geom_of(&a), geom_of(&b)) else {
            panic!("a tree is a mesh");
        };
        assert!(Arc::ptr_eq(&ma, &mb));
        for change in [
            |t: &mut crate::scene::TreeSpec| t.seed += 1,
            |t: &mut crate::scene::TreeSpec| t.height += 0.5,
            |t: &mut crate::scene::TreeSpec| t.trunk += 0.1,
            |t: &mut crate::scene::TreeSpec| t.branches -= 1,
            |t: &mut crate::scene::TreeSpec| t.leaf_size += 0.1,
            |t: &mut crate::scene::TreeSpec| t.leaf_density -= 0.1,
            |t: &mut crate::scene::TreeSpec| t.kind = crate::scene::TreeKind::Palm,
        ] {
            let mut other = spec.clone();
            change(&mut other);
            assert_ne!(geom_key(&a), geom_key(&ObjectKind::Tree(other)));
        }
    }

    /// A model's file is read once for all its parts; each part is its
    /// own mesh, keyed like any other kind.
    #[test]
    fn model_parts_share_one_read() {
        assets::test_dir();
        let obj = b"v 0 0 0\nv 1 0 0\nv 0 2 0\nusemtl a\nf 1 2 3\nusemtl b\nf 3 2 1\n";
        let asset = assets::put(obj, "obj").unwrap();
        let part = |i| {
            ObjectKind::Model(crate::scene::ModelSpec {
                asset: asset.clone(),
                part: i,
            })
        };
        let (Some(Geom::Mesh(a)), Some(Geom::Mesh(b))) = (geom_of(&part(0)), geom_of(&part(1)))
        else {
            panic!("model parts are meshes");
        };
        assert!(!Arc::ptr_eq(&a, &b));
        assert_eq!(a.key, geom_key(&part(0)).unwrap());
        let (lo, hi) = a.bounds();
        assert!(lo.abs().max_element() < 1e-4, "{lo}");
        assert!(hi.distance(Vec3::new(1.0, 2.0, 0.0)) < 1e-4, "{hi}");
        let parts = model_parts(&asset).expect("cached");
        assert_eq!(parts.len(), 2);
        assert!(Arc::ptr_eq(&parts[0], &a) && Arc::ptr_eq(&parts[1], &b));
        assert!(Arc::ptr_eq(&parts, &model_parts(&asset).unwrap()));
        assert!(geom_of(&part(2)).is_none(), "no such part");
        let gone = ObjectKind::Model(crate::scene::ModelSpec {
            asset: format!("{:016x}-1.obj", 1),
            part: 0,
        });
        assert!(geom_of(&gone).is_none(), "a missing asset");
    }

    #[test]
    fn picture_quad_keeps_the_aspect() {
        assets::test_dir();
        let png = crate::io::png::encode_png(4, 2, &[200u8; 32]);
        let asset = assets::put(&png, "png").unwrap();
        let kind = ObjectKind::Picture(crate::scene::PictureSpec { asset, aspect: 2.0 });
        let Some(Geom::Picture(p)) = geom_of(&kind) else {
            panic!("a picture")
        };
        assert_eq!(p.half, Vec2::new(1.0, 0.5));
        assert_eq!(p.uv(Vec3::new(-1.0, 0.5, 0.0)), (0.0, 0.0));
        assert_eq!(p.uv(Vec3::new(1.0, -0.5, 0.0)), (1.0, 1.0));
    }
}
