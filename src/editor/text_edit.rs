//! Text, logo and picture objects: typing a text in (shown live, one undo
//! step when done), the font list (Safyre Image's), the text pill's
//! settings, and adding logos and pictures from the owner's files.

use std::collections::HashSet;
use std::path::Path;

use glam::Vec3;

use super::{
    Control, Editor, Key, Mods, NAME_MAX, Side, TextureTarget, terrain_edit, world_bounds,
};
use crate::{
    geom::{
        Geom, Picture, geom_of, missing_assets,
        model::{ModelProblem, parse_model},
        outline::{self, SvgProblem},
        remember_model,
    },
    io::assets,
    scene::{
        Bevel, BevelStyle, LogoSpec, Mapping, Material, ModelSpec, ObjectKind, PictureSpec, Scene,
        TextSpec, Texture, Transform, presets,
    },
};

/// Fonts shown in the font list at once.
pub const FONT_ROWS: usize = 10;
/// The longest text, in characters (line breaks count).
pub const TEXT_MAX: usize = 1000;
/// SVGs and pictures bigger than this aren't opened.
pub const FILE_MAX: usize = 32 << 20;

pub const EMPTY_TEXT: &str = "Text can't be empty.";
pub const CANT_OPEN: &str = "Saf3D can't open that picture.";
pub const CANT_OPEN_SVG: &str = "Saf3D can't open that SVG.";
pub const NOTHING_FILLED: &str = "That SVG has no filled shapes to make solid.";
pub const LINES_LEFT_OUT: &str =
    "Lines in the SVG are left out; only filled shapes are made solid.";
pub const CANT_OPEN_MODEL: &str = "Saf3D can't open that model.";
pub const MODEL_TOO_BIG: &str = "That model is too big (largest is 2 million triangles).";
pub const MISSING: &str = "A picture, logo or model this scene uses is missing.";

/// The font list: what's searched for, and the first match shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontSearch {
    pub query: String,
    pub first: usize,
}

/// A text being typed into.
pub(super) struct Typing {
    id: u64,
    /// The scene when typing started: the undo step.
    before: Scene,
    /// Nothing typed yet: the first key replaces the whole text.
    fresh: bool,
}

/// Object-space bounds of a text, logo or picture; `None` for shapes,
/// lights, and a logo or picture whose file is missing.
pub(super) fn local_bounds(kind: &ObjectKind) -> Option<(Vec3, Vec3)> {
    match geom_of(kind)? {
        Geom::Mesh(m) => Some(m.bounds()),
        Geom::Picture(p) => Some((-p.half.extend(0.0), p.half.extend(0.0))),
        Geom::Prim(_) | Geom::Blobs(_) => None,
    }
}

/// A text or logo's depth and its front and back bevels.
pub fn solid(kind: &ObjectKind) -> Option<(f32, Bevel, Bevel)> {
    match kind {
        ObjectKind::Text(t) => Some((t.depth, t.front, t.back)),
        ObjectKind::Logo(l) => Some((l.depth, l.front, l.back)),
        _ => None,
    }
}

pub(super) fn solid_mut(kind: &mut ObjectKind) -> Option<(&mut f32, &mut Bevel, &mut Bevel)> {
    match kind {
        ObjectKind::Text(t) => Some((&mut t.depth, &mut t.front, &mut t.back)),
        ObjectKind::Logo(l) => Some((&mut l.depth, &mut l.front, &mut l.back)),
        _ => None,
    }
}

/// The font a text is set in, by name ("" is the sans-serif family).
pub fn font_name(t: &TextSpec) -> String {
    if t.font.is_empty() {
        outline::resolve_family("").0
    } else {
        t.font.clone()
    }
}

fn text_mut(s: &mut Scene, id: u64) -> Option<&mut TextSpec> {
    match &mut s.get_mut(id)?.kind {
        ObjectKind::Text(t) => Some(t),
        _ => None,
    }
}

/// Picture file `bytes` (PNG, JPEG or SVG) decoded, scaled to at most
/// 2048 px a side and kept as a PNG asset: its name and aspect, or the
/// note to show. Slow for big files, so the app runs it on the picker's
/// thread and then calls [`Editor::add_kept_picture`].
pub fn keep_picture(bytes: &[u8]) -> Result<(String, f32), String> {
    if bytes.len() > FILE_MAX {
        return Err(CANT_OPEN.into());
    }
    let pic = Picture::decode(bytes).ok_or(CANT_OPEN)?;
    let asset = assets::put(&pic.encode_png(), "png")
        .map_err(|e| format!("That file couldn't be kept: {e}"))?;
    Ok((asset, pic.aspect()))
}

/// Model file `name` (`.obj`, `.glb` or `.gltf`; an OBJ already through
/// [`crate::geom::model::with_mtl`]) read, kept as an asset and its parts' meshes cached: the
/// asset and each part's name and material, or the note to show. Slow for
/// big files, so the app runs it on the picker's thread and then calls
/// [`Editor::add_model`].
pub fn keep_model(name: &str, bytes: &[u8]) -> Result<(String, Vec<(String, Material)>), String> {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let parts = parse_model(bytes, &ext).map_err(|e| match e {
        ModelProblem::Unreadable => CANT_OPEN_MODEL.to_string(),
        ModelProblem::TooBig => MODEL_TOO_BIG.to_string(),
    })?;
    let asset = assets::put(bytes, &ext).map_err(|e| format!("That file couldn't be kept: {e}"))?;
    let (meshes, rest): (Vec<_>, Vec<_>) = parts
        .into_iter()
        .map(|p| (p.mesh, (p.name, p.material)))
        .unzip();
    remember_model(&asset, meshes);
    Ok((asset, rest))
}

/// A file's name without its folder or extension, for an object's name.
fn stem(file: &str, or: &str) -> String {
    let stem = Path::new(file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    let name: String = stem.chars().take(NAME_MAX).collect();
    if name.trim().is_empty() {
        or.to_string()
    } else {
        name.trim_end().to_string()
    }
}

impl Editor {
    fn selected_text(&self) -> Option<&TextSpec> {
        match &self.selected_object()?.kind {
            ObjectKind::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Change the selected text with `f`, as one undo step.
    fn edit_text(&mut self, f: impl FnOnce(&mut TextSpec)) {
        let Some(id) = self.selected else { return };
        self.edit(|s| {
            if let Some(t) = text_mut(s, id) {
                f(t);
            }
        });
    }

    /// Change the selected text or logo's depth and bevels, as one undo step.
    fn edit_solid(&mut self, f: impl FnOnce(&mut f32, &mut Bevel, &mut Bevel)) {
        let Some(id) = self.selected else { return };
        self.edit(|s| {
            if let Some((d, front, back)) = s.get_mut(id).and_then(|o| solid_mut(&mut o.kind)) {
                f(d, front, back);
            }
        });
    }

    /// A click on one of the text pill's buttons or toggles.
    pub(super) fn text_control(&mut self, c: Control) {
        match c {
            Control::TextEdit => self.start_typing(),
            Control::Font => self.toggle_fonts(),
            Control::Bold => self.edit_text(|t| t.bold = !t.bold),
            Control::Italic => self.edit_text(|t| t.italic = !t.italic),
            Control::BevelStyle(side, style) => self.edit_solid(|_, front, back| {
                let b = if side == Side::Front { front } else { back };
                b.style = style;
            }),
            Control::Align(a) => self.edit_text(|t| t.align = a),
            _ => {}
        }
    }

    // ---- Typing -------------------------------------------------------------

    fn start_typing(&mut self) {
        if self.typing.is_some() {
            return;
        }
        let (Some(id), Some(text)) = (self.selected, self.selected_text()) else {
            return;
        };
        let text = text.text.clone();
        self.font_search = None;
        self.typing = Some(text);
        self.typing_of = Some(Typing {
            id,
            before: self.scene.clone().expect("a text means a scene"),
            fresh: true,
        });
    }

    /// Put `text` into text `id` with no undo step (the preview shows it).
    fn show_text(&mut self, id: u64, text: String) {
        if let Some(t) = self.scene.as_mut().and_then(|s| text_mut(s, id))
            && t.text != text
        {
            t.text = text;
            self.dirty();
        }
    }

    /// Change the typed text with `f` and show it. Before the first
    /// key, `replace` clears the whole text first.
    fn retype(&mut self, replace: bool, f: impl FnOnce(&mut String)) {
        let (Some(text), Some(t)) = (&mut self.typing, &mut self.typing_of) else {
            return;
        };
        if t.fresh && replace {
            text.clear();
        }
        t.fresh = false;
        f(text);
        let (id, text) = (t.id, text.clone());
        self.show_text(id, text);
    }

    /// Typed characters, up to [`TEXT_MAX`] in all.
    pub(super) fn type_text(&mut self, s: &str) {
        self.append(true, s);
    }

    /// Adds `s`, up to [`TEXT_MAX`] in all; see `retype` for `replace`.
    fn append(&mut self, replace: bool, s: &str) {
        if s.is_empty() {
            return;
        }
        self.retype(replace, |t| {
            let room = TEXT_MAX.saturating_sub(t.chars().count());
            t.extend(s.chars().take(room));
        });
    }

    /// A key while typing: Shift+Enter starts a line, Enter is done, Esc
    /// cancels, Backspace deletes the last character. Neither Shift+Enter
    /// nor Backspace as the first key clears the text (R28, R35).
    pub(super) fn typing_key(&mut self, key: &Key, mods: Mods) {
        match key {
            Key::Enter if mods.shift => self.append(false, "\n"),
            Key::Enter => self.finish_typing(),
            Key::Escape => self.cancel_typing(),
            Key::Backspace | Key::Delete => self.retype(false, |t| {
                t.pop();
            }),
            Key::Char(_) => {}
        }
    }

    /// Done typing: the new text is one undo step. An empty text is
    /// refused with a note, and the old one stays.
    pub(super) fn finish_typing(&mut self) {
        let (Some(text), Some(t)) = (self.typing.take(), self.typing_of.take()) else {
            return;
        };
        if text.trim().is_empty() {
            self.restore_text(&t);
            self.say(EMPTY_TEXT);
            return;
        }
        self.show_text(t.id, text);
        self.commit(t.before);
    }

    fn cancel_typing(&mut self) {
        self.typing = None;
        if let Some(t) = self.typing_of.take() {
            self.restore_text(&t);
        }
    }

    fn restore_text(&mut self, t: &Typing) {
        let old = match t.before.get(t.id).map(|o| &o.kind) {
            Some(ObjectKind::Text(s)) => s.text.clone(),
            _ => return,
        };
        self.show_text(t.id, old);
    }

    // ---- The font list ------------------------------------------------------

    fn load_families(&mut self) {
        if self.families.is_empty() {
            self.families = outline::families();
        }
    }

    /// The fonts the search matches (indices into the families).
    pub fn font_matches(&self) -> Vec<usize> {
        let q = self
            .font_search
            .as_ref()
            .map(|f| f.query.to_lowercase())
            .unwrap_or_default();
        self.families
            .iter()
            .enumerate()
            .filter(|(_, f)| f.to_lowercase().contains(q.trim()))
            .map(|(i, _)| i)
            .collect()
    }

    /// The font row: opens the list at the text's font, or closes it.
    fn toggle_fonts(&mut self) {
        if self.font_search.take().is_some() {
            return;
        }
        let Some(font) = self.selected_text().map(font_name) else {
            return;
        };
        self.picker = None;
        self.load_families();
        let at = self.families.iter().position(|f| *f == font).unwrap_or(0);
        let last = self.families.len().saturating_sub(FONT_ROWS);
        self.font_search = Some(FontSearch {
            query: String::new(),
            first: at.saturating_sub(FONT_ROWS / 2).min(last),
        });
    }

    pub(super) fn pick_font(&mut self, i: usize) {
        if let Some(f) = self.families.get(i).cloned() {
            self.font_search = None;
            self.edit_text(|t| t.font = f);
        }
    }

    pub(super) fn scroll_fonts(&mut self, d: i64) {
        let n = self.font_matches().len();
        if let Some(fs) = &mut self.font_search {
            let last = n.saturating_sub(FONT_ROWS) as i64;
            fs.first = (fs.first as i64 + d).clamp(0, last) as usize;
        }
    }

    /// A key while the font list is open: Enter picks the first match.
    pub(super) fn font_key(&mut self, key: &Key) {
        match key {
            Key::Escape => self.font_search = None,
            Key::Enter => {
                if let Some(&i) = self.font_matches().first() {
                    self.pick_font(i);
                }
            }
            Key::Backspace | Key::Delete => {
                if let Some(fs) = &mut self.font_search {
                    fs.query.pop();
                    fs.first = 0;
                }
            }
            Key::Char(_) => {}
        }
    }

    // ---- Logos and pictures -------------------------------------------------

    /// Add a logo from SVG file `name` (the app read it after
    /// `Effect::PickOpen(OpenFor::Logo)`), as one undo step, selected. A
    /// note says when lines were left out. `Err` is the note to show.
    pub fn add_logo(&mut self, name: &str, svg: &[u8]) -> Result<(), String> {
        if self.scene.is_none() {
            return Ok(());
        }
        if svg.len() > FILE_MAX {
            return Err(CANT_OPEN_SVG.into());
        }
        let out = outline::svg_outline(svg).map_err(|e| match e {
            SvgProblem::NothingFilled => NOTHING_FILLED.to_string(),
            SvgProblem::Unreadable => CANT_OPEN_SVG.to_string(),
        })?;
        let asset =
            assets::put(svg, "svg").map_err(|e| format!("That file couldn't be kept: {e}"))?;
        let kind = ObjectKind::Logo(LogoSpec {
            asset,
            depth: 0.3,
            front: Bevel {
                style: BevelStyle::Round,
                size: 0.04,
            },
            back: Bevel {
                style: BevelStyle::Flat,
                size: 0.0,
            },
        });
        let chrome = presets::preset("Chrome").expect("built-in preset");
        self.add_object(kind, chrome, Some(stem(name, "Logo")));
        if out.dropped_strokes {
            self.say(LINES_LEFT_OUT);
        }
        Ok(())
    }

    /// Add picture file `name` (PNG, JPEG or SVG; the app read it after
    /// `Effect::PickOpen(OpenFor::Picture)`), as one undo step, selected.
    /// It's kept as a PNG of at most 2048 px a side. `Err` is the note to show.
    pub fn add_picture(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if self.scene.is_none() {
            return Ok(());
        }
        let (asset, aspect) = keep_picture(bytes)?;
        self.add_kept_picture(name, asset, aspect);
        Ok(())
    }

    /// Add picture file `name`, already kept as PNG asset `asset` (see
    /// [`keep_picture`]), as one undo step, selected. Nothing without a scene.
    pub fn add_kept_picture(&mut self, name: &str, asset: String, aspect: f32) {
        if self.scene.is_none() {
            return;
        }
        let kind = ObjectKind::Picture(PictureSpec { asset, aspect });
        let matte = Material {
            gloss: 0.0,
            ..Material::default()
        };
        self.add_object(kind, matte, Some(stem(name, "Picture")));
    }

    /// Where a picture picked now goes: the open scene, the selected
    /// object and the material the pill edits (its own, or a terrain
    /// band). None while there's no such material.
    pub fn texture_target(&self) -> Option<TextureTarget> {
        self.edited_material()?;
        Some((self.id.clone()?, self.selected?, self.material_for))
    }

    /// Give the material the pill edits picture file `name`, already kept
    /// as picture asset `asset`; see [`Editor::set_texture_for`].
    pub fn set_texture(&mut self, name: &str, asset: String) {
        if let Some(at) = self.texture_target() {
            self.set_texture_for(&at, name, asset);
        }
    }

    /// Give material `at` (its [`Editor::texture_target`] when
    /// `Effect::PickOpen(OpenFor::Texture)` was asked) picture file `name`,
    /// already kept as picture asset `asset`, as one undo step. Dropped if
    /// another scene is open or the object is gone (like R44). A first
    /// picture wraps the object Box-wise at scale 1; a new one keeps the
    /// mapping and scale.
    pub fn set_texture_for(&mut self, at: &TextureTarget, name: &str, asset: String) {
        let (scene, id, which) = at;
        let here = self.id.as_ref() == Some(scene)
            && self
                .scene
                .as_ref()
                .and_then(|s| s.get(*id))
                .and_then(|o| terrain_edit::band(o, *which))
                .is_some();
        if !here {
            return;
        }
        let name = stem(name, "Picture");
        self.edit(|s| {
            let Some(m) = s
                .get_mut(*id)
                .and_then(|o| terrain_edit::band_mut(o, *which))
            else {
                return;
            };
            let (mapping, scale) = m
                .texture
                .as_ref()
                .map_or((Mapping::Box, 1.0), |t| (t.mapping, t.scale));
            m.texture = Some(Texture {
                asset,
                mapping,
                scale,
                name,
            });
        });
    }

    /// Add model file `name`, kept as `asset` with `parts` (see
    /// [`keep_model`]), as one undo step, selected: a group named for the
    /// file, with a thing per part. It's centred on the group, sized to 2
    /// units at its longest and rests on the ground where things are added.
    /// Nothing without a scene or parts.
    pub fn add_model(&mut self, name: &str, asset: String, parts: &[(String, Material)]) {
        if self.scene.is_none() || parts.is_empty() {
            return;
        }
        // Typing in progress is its own undo step, before this one.
        self.finish_typing();
        self.font_search = None;
        let (at, _) = self.placement();
        let cap = |s: &str| s.chars().take(NAME_MAX).collect::<String>();
        let mut group = None;
        self.edit(|s| {
            let g = s.add(ObjectKind::Group, Transform::default(), Material::default());
            // Its things follow it: `objects[at..]`. Each is set by index,
            // not looked up by id (a 2,000-part model).
            let first = s.objects.len();
            for (i, (n, m)) in parts.iter().enumerate() {
                let spec = ModelSpec {
                    asset: asset.clone(),
                    part: i as u32,
                };
                let material = Material {
                    name: cap(&m.name),
                    ..m.clone()
                };
                s.add(ObjectKind::Model(spec), Transform::default(), material);
                let o = s.objects.last_mut().expect("just added");
                o.name = cap(n);
                o.parent = Some(g);
            }
            // With the group where it is (at the origin, size 1), its world
            // box is the model's own.
            let (mid, half, k) = match world_bounds(s, g) {
                Some((lo, hi)) => {
                    let long = (hi - lo).max_element();
                    let k = if long > 1e-6 { 2.0 / long } else { 1.0 };
                    ((lo + hi) / 2.0, (hi.y - lo.y) / 2.0, k)
                }
                None => (Vec3::ZERO, 0.0, 1.0),
            };
            for o in &mut s.objects[first..] {
                o.at.pos = -mid;
            }
            let o = &mut s.objects[first - 1];
            o.name = stem(name, "Model");
            o.at.set_size(Vec3::splat(k));
            // At its size as kept (a huge model stops at the smallest size).
            o.at.pos = Vec3::new(at.x, half * o.at.size.y, at.z);
            group = Some(g);
        });
        self.select(group);
        self.say(match parts.len() {
            1 => "Imported 1 part.".to_string(),
            n => format!("Imported {n} parts."),
        });
    }

    /// After opening a kept scene: say if a logo, picture or model file is
    /// missing, and which fonts stand in for ones not installed.
    pub(super) fn note_missing(&mut self) {
        let Some(s) = &self.scene else { return };
        let mut notes = Vec::new();
        if crate::geom::missing_terrain(s) {
            notes.push(super::terrain_edit::MISSING_TERRAIN.to_string());
        } else if missing_assets(s) {
            notes.push(MISSING.to_string());
        }
        let mut seen = HashSet::new();
        for o in &s.objects {
            if let ObjectKind::Text(t) = &o.kind
                && !t.font.is_empty()
                && seen.insert(t.font.as_str())
            {
                let (fallback, found) = outline::resolve_family(&t.font);
                if !found {
                    notes.push(format!(
                        "The font \"{}\" isn't installed; using {fallback}.",
                        t.font
                    ));
                }
            }
        }
        // One note: a second `say` would hide the first.
        if !notes.is_empty() {
            self.say(notes.join(" "));
        }
    }
}
