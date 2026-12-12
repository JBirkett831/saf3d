//! Terrains in the editor: adding one, sculpting it with brush strokes
//! (shown live, one undo step and one kept asset each), making it anew,
//! changing its resolution, erosion and heightmaps (run by the app), and
//! which material a terrain's Look rows edit.

use std::sync::Arc;
use std::time::Instant;

use glam::{Mat4, Vec2, Vec3};

use super::{Control, Editor, Effect, Gesture, Id, OpenFor, gizmo};
use crate::{
    scene::{Material, Object, ObjectKind, Scene, TerrainSpec},
    terrain::{self, Heights, brush, generate::generate},
    trace::Ray,
};

/// Said while an erosion runs (by the app).
pub const ERODING: &str = "Eroding…";
/// Said when a heightmap can't be read (by the app).
pub const CANT_OPEN_HEIGHTMAP: &str = "Saf3D can't open that heightmap.";
/// Said on opening a scene whose terrain's heights are missing.
pub const MISSING_TERRAIN: &str = "A terrain this scene uses is missing.";

/// A new terrain's resolution and size.
const NEW_RES: u32 = 256;
const NEW_SIZE: Vec3 = Vec3::new(10.0, 2.5, 10.0);
/// A new terrain rests this far above y = 0, so its lowest cells don't
/// fight the Ground plane for the same pixels (R39).
pub(super) const TERRAIN_LIFT: f32 = 0.01;
/// The longest a stroke step may be, in seconds.
const MAX_STEP: f32 = 0.1;
/// The press's own dab, in seconds.
const DAB: f32 = 1.0 / 60.0;
/// The resolutions in the Terrain pill.
pub const RESOLUTIONS: [u32; 4] = [128, 256, 512, 1024];
/// Points round the brush circle.
const CIRCLE_PTS: usize = 48;

/// Which material the material pill edits: the object's own, one band
/// of a terrain's Look, or a part of a tree (its bark is its own
/// material).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialFor {
    #[default]
    Object,
    Flats,
    Cliffs,
    Peaks,
    Bark,
    Leaves,
}

impl MaterialFor {
    /// A terrain's Look rows, in order.
    pub const LOOK: [(MaterialFor, &'static str); 3] = [
        (MaterialFor::Flats, "Flats"),
        (MaterialFor::Cliffs, "Cliffs"),
        (MaterialFor::Peaks, "Peaks"),
    ];
    /// A tree's swatch rows, in order.
    pub const TREE: [(MaterialFor, &'static str); 2] =
        [(MaterialFor::Bark, "Bark"), (MaterialFor::Leaves, "Leaves")];
}

/// The erosions a terrain can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErodeKind {
    Water,
    Thermal,
}

/// The material `which` names on `o`: a terrain's own material isn't used,
/// so for a terrain `Object` is its Flats; a tree's `Leaves` are its
/// leaves (its bark is its own material); anything else has only its own.
/// `None` for a light.
pub fn band(o: &Object, which: MaterialFor) -> Option<&Material> {
    if !o.kind.is_body() {
        return None;
    }
    Some(match (&o.kind, which) {
        (ObjectKind::Terrain(t), MaterialFor::Cliffs) => &t.look.cliffs,
        (ObjectKind::Terrain(t), MaterialFor::Peaks) => &t.look.peaks,
        (ObjectKind::Terrain(t), _) => &t.look.flats,
        (ObjectKind::Tree(t), MaterialFor::Leaves) => &t.leaves,
        _ => &o.material,
    })
}

pub fn band_mut(o: &mut Object, which: MaterialFor) -> Option<&mut Material> {
    if !o.kind.is_body() {
        return None;
    }
    Some(match (&mut o.kind, which) {
        (ObjectKind::Terrain(t), MaterialFor::Cliffs) => &mut t.look.cliffs,
        (ObjectKind::Terrain(t), MaterialFor::Peaks) => &mut t.look.peaks,
        (ObjectKind::Terrain(t), _) => &mut t.look.flats,
        (ObjectKind::Tree(t), MaterialFor::Leaves) => &mut t.leaves,
        _ => &mut o.material,
    })
}

/// The material an object's bead shows (a terrain's Flats).
pub fn surface(o: &Object) -> &Material {
    band(o, MaterialFor::Object).unwrap_or(&o.material)
}

fn terrain_mut(s: &mut Scene, id: u64) -> Option<&mut TerrainSpec> {
    match &mut s.get_mut(id)?.kind {
        ObjectKind::Terrain(t) => Some(t),
        _ => None,
    }
}

/// A brush stroke under way: the terrain's heights as stroked so far,
/// which the preview draws live until the stroke is kept.
pub(super) struct TerrainStroke {
    pub(super) id: u64,
    pub(super) heights: Heights,
    /// When the last step was (pointer time).
    pub(super) last: Instant,
    /// Steps so far, and this stroke's number: Roughen's seed.
    pub(super) steps: u32,
    pub(super) number: u32,
    /// Flatten's height: where the stroke started (NaN until the first step).
    pub(super) flatten_to: f32,
    pub(super) changed: bool,
}

/// Where world ray `ray` first meets a terrain over `h` placed by world
/// matrix `world`: the object-space (x, z) and the ray's t. A ray entering
/// through a side or the bottom meets it there. A `lattice` is marched on
/// |y|, so either half meets the same cell.
pub(super) fn ray_terrain(
    h: &Heights,
    world: &Mat4,
    ray: &Ray,
    lattice: bool,
) -> Option<(Vec2, f32)> {
    let inv = world.inverse();
    let o = inv.transform_point3(ray.o);
    let d = inv.transform_vector3(ray.d);
    // The slab [-1, 1] x [0, 1] x [-1, 1] (y from -1 for a lattice).
    let floor = if lattice { -1.0 } else { 0.0 };
    let (mut t0, mut t1) = (0.0f32, f32::INFINITY);
    for (oc, dc, lo, hi) in [
        (o.x, d.x, -1.0, 1.0),
        (o.y, d.y, floor, 1.0),
        (o.z, d.z, -1.0, 1.0),
    ] {
        if dc.abs() < 1e-12 {
            if oc < lo || oc > hi {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - oc) / dc, (hi - oc) / dc);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    if t0 > t1 {
        return None;
    }
    let above = |t: f32| {
        let p = o + d * t;
        let y = if lattice { p.y.abs() } else { p.y };
        y - h.sample(p.x, p.z)
    };
    let at_t = |t: f32| {
        let p = o + d * t;
        (Vec2::new(p.x, p.z), t)
    };
    if above(t0) <= 0.0 {
        return Some(at_t(t0));
    }
    // March by half a cell across the grid, then halve down to the crossing.
    let cell = 2.0 / (h.res.max(2) - 1) as f32;
    let span = Vec2::new(d.x, d.z).length() * (t1 - t0);
    let n = ((span / (cell * 0.5)).ceil() as usize).clamp(8, 8 * h.res as usize);
    let mut prev = t0;
    for k in 1..=n {
        let t = t0 + (t1 - t0) * k as f32 / n as f32;
        if above(t) <= 0.0 {
            let (mut a, mut b) = (prev, t);
            for _ in 0..24 {
                let m = (a + b) / 2.0;
                if above(m) <= 0.0 {
                    b = m;
                } else {
                    a = m;
                }
            }
            return Some(at_t(b));
        }
        prev = t;
    }
    None
}

/// A terrain's object-space box, lowest corner first, without building its
/// mesh: x, z in [-1, 1] and y from 0 to its highest cell (a lattice's
/// from minus that). `None` if
/// `kind` isn't a terrain or its heights can't be read.
pub(super) fn terrain_bounds(kind: &ObjectKind) -> Option<(Vec3, Vec3)> {
    let ObjectKind::Terrain(t) = kind else {
        return None;
    };
    let top = terrain::load(&t.heights)?
        .h
        .iter()
        .fold(0.0f32, |a, b| a.max(*b));
    let floor = if t.symmetric { -top } else { 0.0 };
    Some((Vec3::new(-1.0, floor, -1.0), Vec3::new(1.0, top, 1.0)))
}

impl Editor {
    /// The selected object, if it's a terrain: its id and settings.
    pub fn selected_terrain(&self) -> Option<(u64, &TerrainSpec)> {
        let o = self.selected_object()?;
        match &o.kind {
            ObjectKind::Terrain(t) => Some((o.id, t)),
            _ => None,
        }
    }

    /// The terrain being stroked and its grid so far, while a stroke is
    /// under way.
    pub fn live_terrain(&self) -> Option<(u64, &Heights)> {
        match &self.gesture {
            Gesture::Stroke(s) => Some((s.id, &s.heights)),
            _ => None,
        }
    }

    /// Terrain `id`'s kept heights.
    fn heights_of(&self, id: u64) -> Option<Arc<Heights>> {
        let o = self.scene.as_ref()?.get(id)?;
        let ObjectKind::Terrain(t) = &o.kind else {
            return None;
        };
        terrain::load(&t.heights)
    }

    /// The nearest visible terrain under `at` (only terrain `only`, if
    /// given), and where on it (object x, z). Naming one keeps the other
    /// terrains' heights out of the load cache on every pointer move.
    fn terrain_under(&self, at: (f32, f32), only: Option<u64>) -> Option<(u64, Vec2)> {
        let scene = self.scene.as_ref()?;
        let ray = self.view.ray_at(at, self.win);
        let mut best: Option<(f32, u64, Vec2)> = None;
        for o in &scene.objects {
            if !matches!(o.kind, ObjectKind::Terrain(_))
                || only.is_some_and(|id| id != o.id)
                || !scene.shown(o.id)
            {
                continue;
            }
            let world = scene.world_matrix(o.id);
            let lattice = matches!(&o.kind, ObjectKind::Terrain(t) if t.symmetric);
            let hit = match self.live_terrain() {
                Some((id, h)) if id == o.id => ray_terrain(h, &world, &ray, lattice),
                _ => self
                    .heights_of(o.id)
                    .and_then(|h| ray_terrain(&h, &world, &ray, lattice)),
            };
            if let Some((c, t)) = hit
                && best.is_none_or(|b| t < b.0)
            {
                best = Some((t, o.id, c));
            }
        }
        best.map(|(_, id, c)| (id, c))
    }

    /// Keep `h` as terrain `id`'s heights, as one undo step.
    fn set_heights(&mut self, id: u64, h: Heights) {
        let res = h.res;
        match terrain::keep_and_remember(h) {
            Ok((name, _)) => self.edit(|s| {
                if let Some(t) = terrain_mut(s, id) {
                    (t.heights, t.res) = (name, res);
                }
            }),
            Err(e) => self.say(format!("That terrain couldn't be kept: {e}")),
        }
    }

    /// Change the selected terrain's settings with `f`, as one undo step.
    fn edit_terrain(&mut self, f: impl FnOnce(&mut TerrainSpec)) {
        let Some((id, _)) = self.selected_terrain() else {
            return;
        };
        self.edit(|s| {
            if let Some(t) = terrain_mut(s, id) {
                f(t);
            }
        });
    }

    /// The Terrain pill's buttons and chips (and the Look rows).
    pub(super) fn terrain_control(&mut self, c: Control) {
        if let Control::Look(which) = c {
            // A terrain's bands; a tree's bark and leaves.
            let part = match self.selected_object().map(|o| &o.kind) {
                Some(ObjectKind::Terrain(_)) => true,
                Some(ObjectKind::Tree(_)) => MaterialFor::TREE.iter().any(|(f, _)| *f == which),
                _ => false,
            };
            if part {
                self.material_for = which;
                self.material_open = true;
                self.material_sub = None;
                self.tool_open = true;
                self.picker = None;
            }
            return;
        }
        let Some((id, t)) = self.selected_terrain() else {
            return;
        };
        let t = t.clone();
        match c {
            Control::TerrainBrush(b) => self.edit_terrain(|t| t.brush = b),
            Control::TerrainStyle(st) => self.edit_terrain(|t| t.style = st),
            Control::MakeNew => {
                let h = generate(t.style, t.res, t.roughness, t.seed);
                self.set_heights(id, h);
            }
            Control::Lattice(on) if on != t.symmetric => self.edit_terrain(|t| t.symmetric = on),
            Control::TerrainRes(r) if r != t.res => {
                if let Some(h) = terrain::load(&t.heights) {
                    self.set_heights(id, h.resample(r));
                }
            }
            // One erosion at a time a terrain: a press while one runs is
            // ignored (its note shows again).
            Control::WaterErode | Control::ThermalErode if self.eroding.contains(&id) => {
                self.say(ERODING);
            }
            Control::WaterErode | Control::ThermalErode => {
                let Some(scene) = self.id.clone() else {
                    return;
                };
                self.eroding.insert(id);
                self.out.push(Effect::Erode {
                    scene,
                    id,
                    from: t.heights,
                    kind: if c == Control::WaterErode {
                        ErodeKind::Water
                    } else {
                        ErodeKind::Thermal
                    },
                    amount: t.erosion,
                    seed: t.seed,
                });
            }
            Control::ImportHeightmap => self.out.push(Effect::PickOpen(OpenFor::Heightmap)),
            _ => {}
        }
    }

    /// Add a terrain: Mountains, 256 a side, 10 × 2.5 × 10, as one undo step.
    pub(super) fn add_terrain(&mut self) {
        let spec = TerrainSpec::new(String::new(), NEW_RES);
        let h = generate(spec.style, spec.res, spec.roughness, spec.seed);
        match terrain::keep_and_remember(h) {
            Ok((name, _)) => {
                let flats = spec.look.flats.clone();
                let kind = ObjectKind::Terrain(TerrainSpec {
                    heights: name,
                    ..spec
                });
                self.add_object_sized(kind, flats, None, NEW_SIZE);
            }
            Err(e) => self.say(format!("That terrain couldn't be kept: {e}")),
        }
    }

    /// A stroke is under way on terrain `id`: its end will write heights
    /// made from the ones before, so nothing else may land meanwhile.
    fn stroking(&self, id: u64) -> bool {
        self.live_terrain().is_some_and(|(s, _)| s == id)
    }

    /// An erosion of scene `scene`'s terrain `id`'s heights `from` is
    /// done, kept as `result` (or its note): it replaces them as one undo
    /// step. It's dropped if another scene is open, the heights have
    /// changed since or a stroke is under way on it (R44).
    pub fn apply_erosion(
        &mut self,
        scene: &Id,
        id: u64,
        from: &str,
        result: Result<String, String>,
    ) {
        if self.id.as_ref() != Some(scene) {
            return;
        }
        self.eroding.remove(&id);
        let result = match result {
            Ok(r) => r,
            Err(note) => return self.say(note),
        };
        if self.stroking(id) {
            return;
        }
        let now = match self.scene.as_ref().and_then(|s| s.get(id)).map(|o| &o.kind) {
            Some(ObjectKind::Terrain(t)) => t.heights.clone(),
            _ => return,
        };
        if now == from {
            self.edit(|s| {
                if let Some(t) = terrain_mut(s, id) {
                    t.heights = result;
                }
            });
        }
    }

    /// A heightmap picked after `Effect::PickOpen(OpenFor::Heightmap)` for
    /// scene `scene`'s terrain `id` (the selected one when it was asked),
    /// kept as `asset`: it becomes the terrain's heights, as one undo step.
    /// Dropped if another scene is open or a stroke is under way on it (R44).
    pub fn add_heightmap(&mut self, scene: &Id, id: u64, asset: String) {
        if self.id.as_ref() != Some(scene) || self.stroking(id) {
            return;
        }
        let res = terrain::load(&asset).map(|h| h.res);
        self.edit(|s| {
            if let Some(t) = terrain_mut(s, id) {
                t.res = res.unwrap_or(t.res);
                t.heights = asset;
            }
        });
    }

    // ---- Strokes ------------------------------------------------------------

    /// Start a stroke on terrain `id` (nothing is changed until a step).
    /// False if it isn't a terrain or its heights can't be read.
    pub fn begin_stroke(&mut self, id: u64) -> bool {
        let Some(h) = self.heights_of(id) else {
            return false;
        };
        self.strokes = self.strokes.wrapping_add(1);
        self.gesture = Gesture::Stroke(TerrainStroke {
            id,
            heights: (*h).clone(),
            last: Instant::now(),
            steps: 0,
            number: self.strokes,
            flatten_to: f32::NAN,
            changed: false,
        });
        true
    }

    /// One step of the stroke under way at object `centre`, `dt` seconds
    /// after the last.
    pub fn stroke_at(&mut self, centre: Vec2, dt: f32) {
        let (Some(s), Gesture::Stroke(st)) = (&self.scene, &mut self.gesture) else {
            return;
        };
        let Some(ObjectKind::Terrain(t)) = s.get(st.id).map(|o| &o.kind) else {
            return;
        };
        if st.flatten_to.is_nan() {
            st.flatten_to = st.heights.sample(centre.x, centre.y);
        }
        st.steps = st.steps.wrapping_add(1);
        // A new seed each step, or Roughen piles up the same pattern.
        let seed = t
            .seed
            .wrapping_add(st.number.wrapping_mul(0x9e37_79b9))
            .wrapping_add(st.steps.wrapping_mul(0x85eb_ca6b));
        brush::stroke(
            &mut st.heights,
            t.brush,
            centre,
            t.brush_size,
            t.strength,
            dt.min(MAX_STEP),
            seed,
            st.flatten_to,
        );
        st.changed = true;
    }

    /// End the stroke under way: its heights are kept, as one undo step.
    pub fn end_stroke(&mut self) {
        if let Gesture::Stroke(st) = std::mem::replace(&mut self.gesture, Gesture::None) {
            self.keep_stroke(st);
        }
    }

    pub(super) fn keep_stroke(&mut self, st: TerrainStroke) {
        if st.changed {
            self.set_heights(st.id, st.heights);
        }
    }

    /// Drop the stroke under way: the heights stay as they were. True if
    /// there was one.
    pub fn cancel_stroke(&mut self) -> bool {
        if matches!(self.gesture, Gesture::Stroke(_)) {
            self.gesture = Gesture::None;
            return true;
        }
        false
    }

    /// A press in the view with the Terrain tool: on the selected terrain it
    /// starts a stroke (with a first dab); on another terrain it selects
    /// it. True if it did either; else the press orbits.
    pub(super) fn press_terrain(&mut self, at: (f32, f32)) -> bool {
        let Some((id, centre)) = self.terrain_under(at, None) else {
            return false;
        };
        if self.selected != Some(id) {
            self.select(Some(id));
            return false;
        }
        if !self.begin_stroke(id) {
            return false;
        }
        self.stroke_at(centre, DAB);
        true
    }

    /// The pointer moved to `at` mid-stroke.
    pub(super) fn drag_stroke(&mut self, at: (f32, f32)) {
        let now = Instant::now();
        let Gesture::Stroke(st) = &mut self.gesture else {
            return;
        };
        let dt = now.saturating_duration_since(st.last).as_secs_f32();
        st.last = now;
        let id = st.id;
        if let Some((_, centre)) = self.terrain_under(at, Some(id)) {
            self.stroke_at(centre, dt);
        }
    }

    /// A frame while a stroke is held: the brush keeps working where the
    /// pointer is, moving or not (its strength is a rate, per second held),
    /// so a press held still keeps raising. True while a stroke is under
    /// way: the app then keeps drawing frames.
    pub fn hold_stroke(&mut self) -> bool {
        if !matches!(self.gesture, Gesture::Stroke(_)) {
            return false;
        }
        self.drag_stroke(self.pointer);
        true
    }

    /// The brush circle under the pointer, while the Terrain tool is over
    /// the selected terrain.
    pub(super) fn brush_circle(&self) -> Vec<(gizmo::Handle, Vec<(f32, f32)>)> {
        self.brush_pts()
            .map_or_else(Vec::new, |p| vec![(gizmo::Handle::Brush, p)])
    }

    fn brush_pts(&self) -> Option<Vec<(f32, f32)>> {
        let (id, t) = self.selected_terrain()?;
        let (_, centre) = self.terrain_under(self.pointer, Some(id))?;
        let world = self.scene.as_ref()?.world_matrix(id);
        let kept;
        let h = match self.live_terrain() {
            Some((_, h)) => h,
            None => {
                kept = self.heights_of(id)?;
                &*kept
            }
        };
        self.circle(h, &world, centre, t.brush_size * 2.0)
    }

    /// The screen outline of a circle of radius `r` round object `centre`,
    /// lying on `h`; `None` if any of it is behind the view.
    fn circle(&self, h: &Heights, m: &Mat4, centre: Vec2, r: f32) -> Option<Vec<(f32, f32)>> {
        (0..=CIRCLE_PTS)
            .map(|k| {
                let a = std::f32::consts::TAU * k as f32 / CIRCLE_PTS as f32;
                let p = (centre + Vec2::new(a.cos(), a.sin()) * r)
                    .clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
                let w = m.transform_point3(Vec3::new(p.x, h.sample(p.x, p.y), p.y));
                self.view.to_screen(w, self.win)
            })
            .collect()
    }
}
