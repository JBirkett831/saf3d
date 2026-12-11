//! The editor: what the owner is doing to the scene, driven by input and
//! answering with effects the app carries out (renders, pickers, new
//! drops). No window or GPU here, so it can be tested. The input model,
//! pills, number rows and colour wheel are Safyre Image's.

pub mod colour;
pub mod gizmo;
pub mod numbers;
pub mod render_job;
pub mod scene_tools;
mod selection;
pub mod terrain_edit;
pub mod text_edit;

use std::{
    collections::{HashMap, HashSet},
    io,
    time::{Duration, Instant},
};

use crate::{
    geom::{Geom, geom_of},
    io::{
        saver::Job,
        store::{Claim, Id, Recent, Store},
    },
    scene::{
        Align, BevelStyle, Combine, Drive, Gel, Lamp, LampShape, Layer, Layout, MAX_LAYERS,
        Mapping, Material, ObjectKind, Pattern, Quality, Rgb, RockSpec, Scene, Shape, TextSpec,
        Transform, TreeKind, TreeSpec, Volume, presets,
    },
    terrain,
    trace::{Frame, Prepared, blob, bound, csg, first_hit, shapes::stretch},
    view::{Quick, View},
};
use glam::{Mat4, Vec3};
use render_job::RenderState;
pub use scene_tools::{Edge, SceneTool};
use terrain_edit::TerrainStroke;
pub use terrain_edit::{ErodeKind, MaterialFor};
use text_edit::Typing;
pub use text_edit::{FONT_ROWS, FontSearch};

/// Kept scenes are saved this long after the last change.
pub const SAVE_AFTER: Duration = Duration::from_secs(2);
/// How long a note shows.
pub const NOTE_FOR: Duration = Duration::from_secs(3);
/// Undo steps kept.
pub const UNDO_STEPS: usize = 200;
/// The largest render, each way.
pub const MAX_RENDER: u32 = 8192;
/// The smallest render, each way.
pub const MIN_RENDER: u32 = 16;
/// Said when a render size is over the cap.
pub const TOO_BIG: &str = "That's too big to render (largest is 8192 × 8192).";
/// The render size presets, in pill order.
pub const RENDER_SIZES: [(u32, u32); 4] = [(1920, 1080), (1280, 720), (1080, 1080), (3840, 2160)];
/// The colour wheel's radius (logical px).
pub const WHEEL_R: f32 = 56.0;
/// The dark-to-bright strip's width (logical px).
pub const SHADE_W: f32 = 112.0;
/// How near (screen px) a press must be to a light to pick it.
const LIGHT_PICK: f32 = 12.0;
/// Where an added thing goes when the view's centre misses the ground.
const ADD_AHEAD: f32 = 6.0;
/// A new gel's scale: a checker shows about four cells across a 45° spot.
const GEL_SCALE: f32 = 0.2;
/// The size framed around an endless plane.
const PLANE_FRAME: f32 = 5.0;
/// A new cloud plane's bottom: this far above where it's added.
const CLOUD_LIFT: f32 = 20.0;
/// Degrees of orbit per pixel dragged or scrolled.
const ORBIT_PX: f32 = 0.4;
/// Distance kept per mouse-wheel notch (< 1 zooms in).
const ZOOM_NOTCH: f32 = 0.87;
/// Pixels dragged per step of a number.
const NUMBER_PX: f32 = 4.0;
/// Hue turned per step when scrolling a colour chip.
const HUE_STEP: f32 = 6.0 / 360.0;
/// Scrolls further apart than this start a new undo step.
const RUN_GAP: Duration = Duration::from_secs(1);

/// The endless shapes: they only move (a slab or cloud plane's Size Y is
/// its thickness), have no box and aren't exported.
fn is_plane(s: Shape) -> bool {
    matches!(
        s,
        Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane
    )
}

/// A primitive's object-space box; `None` for the endless planes.
fn prim_box(s: Shape) -> Option<(Vec3, Vec3)> {
    Some(match s {
        Shape::Torus { minor } => {
            let m = minor.abs();
            (
                Vec3::new(-1.0 - m, -m, -1.0 - m),
                Vec3::new(1.0 + m, m, 1.0 + m),
            )
        }
        Shape::Disc | Shape::Square => (Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 1.0)),
        Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane => return None,
        _ => (Vec3::splat(-1.0), Vec3::ONE),
    })
}

/// Object `id`'s world box (lowest corner first): its own box through its
/// world matrix, or for a group the union of everything in it. `None` for
/// a light, an endless plane, a missing asset or an empty group.
pub(crate) fn world_bounds(s: &Scene, id: u64) -> Option<(Vec3, Vec3)> {
    world_bounds_in(s, &s.layout(), id)
}

/// [`world_bounds`] with the scene's layout already made.
fn world_bounds_in(s: &Scene, lay: &Layout, id: u64) -> Option<(Vec3, Vec3)> {
    let i = lay.index(id)?;
    let o = &s.objects[i];
    if o.kind == ObjectKind::Group {
        return s
            .descendants(id)
            .into_iter()
            .filter(|d| {
                lay.index(*d)
                    .is_some_and(|i| s.objects[i].kind != ObjectKind::Group)
            })
            .filter_map(|d| world_bounds_in(s, lay, d))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    }
    let (lo, hi) = match &o.kind {
        ObjectKind::Shape(sh) => prim_box(*sh)?,
        k => terrain_edit::terrain_bounds(k).or_else(|| text_edit::local_bounds(k))?,
    };
    let m = lay.world[i];
    (0..8)
        .map(|i| {
            let pick = |b: usize, a: f32, z: f32| if i & b == 0 { a } else { z };
            m.transform_point3(Vec3::new(
                pick(1, lo.x, hi.x),
                pick(2, lo.y, hi.y),
                pick(4, lo.z, hi.z),
            ))
        })
        .fold(None, |acc: Option<(Vec3, Vec3)>, p| {
            Some(acc.map_or((p, p), |(a, b)| (a.min(p), b.max(p))))
        })
}

/// How high a new shape of size 1 sits to rest on y = 0.
fn rest_height(s: Shape) -> f32 {
    match s {
        Shape::Torus { minor } => minor.abs(),
        // Its surface alone: s(1 − r²)² = 0.25.
        Shape::Blob { strength } => (1.0 - (0.25 / strength.clamp(0.1, 2.0)).sqrt())
            .max(0.0)
            .sqrt(),
        Shape::Disc | Shape::Square | Shape::Ground | Shape::Water => 0.0,
        _ => 1.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Turn,
    Size,
    Add,
    Terrain,
    Camera,
    Sky,
}

impl Tool {
    /// Top to bottom.
    pub const ALL: [Tool; 7] = [
        Tool::Select,
        Tool::Turn,
        Tool::Size,
        Tool::Add,
        Tool::Terrain,
        Tool::Camera,
        Tool::Sky,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Turn => "Turn",
            Tool::Size => "Size",
            Tool::Add => "Add",
            Tool::Terrain => "Terrain",
            Tool::Camera => "Camera",
            Tool::Sky => "Sky",
        }
    }

    /// Its shortcut key (lower case).
    pub fn key(self) -> char {
        match self {
            Tool::Select => 'v',
            Tool::Turn => 'r',
            Tool::Size => 's',
            Tool::Add => 'a',
            Tool::Terrain => 't',
            Tool::Camera => 'c',
            Tool::Sky => 'k',
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable key, lower case.
    Char(char),
    Delete,
    Backspace,
    Enter,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Middle,
    Secondary,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Down {
        at: (f32, f32),
        button: Button,
        mods: Mods,
    },
    Move {
        at: (f32, f32),
    },
    Up {
        at: (f32, f32),
        button: Button,
    },
    /// `pixels`: a touchpad (fine) rather than wheel notches.
    Scroll {
        at: (f32, f32),
        delta: (f32, f32),
        pixels: bool,
        mods: Mods,
    },
    Key {
        key: Key,
        mods: Mods,
        down: bool,
    },
    /// Typed characters (for numbers and names).
    Text(String),
    Resize((f32, f32)),
}

/// Things the app does for the editor.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Start another Saf3D with these arguments (a new drop).
    Spawn(Vec<String>),
    /// Ask the Save picker for the last render's PNG.
    PickSave { name: String },
    /// Ask the Open picker for a file, then call [`Editor::add_logo`] or
    /// [`Editor::add_picture`] with it.
    PickOpen(OpenFor),
    /// Ask the Save picker where to export the scene (or only object
    /// `only`) as a 3D model; `name` is the suggested file name.
    PickExport { name: String, only: Option<u64> },
    /// Render this scene as render `generation` (stopping any other).
    StartRender(u64, Scene),
    /// Stop the running render; its last frame stays up.
    StopRender,
    /// Keep the scene now, then call [`Editor::close_scene`]: back to the
    /// gallery of kept scenes.
    ToGallery,
    /// A short message (also kept in [`Editor::note`] for drawing).
    Note(String),
    /// Erode terrain `id`'s heights `from` off the window thread, keep the
    /// result, then call [`Editor::apply_erosion`] with `scene` (the open
    /// scene's id, so a result for another scene is dropped).
    Erode {
        scene: Id,
        id: u64,
        from: String,
        kind: ErodeKind,
        amount: f32,
        seed: u32,
    },
}

/// A pill opened from the material pill, for the same material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialSub {
    /// The picture texture.
    Picture,
    /// The pattern layers.
    Layers,
    /// The volume (fog or smoke) filling the shape.
    Volume,
}

/// What an Open picker is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenFor {
    Logo,
    Picture,
    /// Then [`text_edit::keep_model`] and [`Editor::add_model`].
    Model,
    /// Then [`Editor::add_heightmap`] for the terrain selected when asked
    /// (see [`Editor::selected_terrain`]).
    Heightmap,
    /// A picture texture for the material the pill edits: kept as a
    /// picture (see [`text_edit::keep_picture`]), then
    /// [`Editor::set_texture_for`] its [`Editor::texture_target`] at the ask.
    Texture,
}

/// Where a picked texture goes: the scene, the object and the material
/// of it (see [`Editor::texture_target`]).
pub type TextureTarget = (Id, u64, MaterialFor);

/// The scene bead's pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneAction {
    Gallery,
    New,
    Rename,
    Render,
    RenderSize,
    Effects,
    SavePng,
    ExportModel,
    Undo,
    Redo,
}

impl SceneAction {
    pub const MENU: [SceneAction; 10] = [
        SceneAction::Gallery,
        SceneAction::New,
        SceneAction::Rename,
        SceneAction::Render,
        SceneAction::RenderSize,
        SceneAction::Effects,
        SceneAction::SavePng,
        SceneAction::ExportModel,
        SceneAction::Undo,
        SceneAction::Redo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SceneAction::Gallery => "Back to gallery",
            SceneAction::New => "New",
            SceneAction::Rename => "Rename",
            SceneAction::Render => "Render",
            SceneAction::RenderSize => "Render size…",
            SceneAction::Effects => "Effects…",
            SceneAction::SavePng => "Save PNG…",
            SceneAction::ExportModel => "Export model…",
            SceneAction::Undo => "Undo",
            SceneAction::Redo => "Redo",
        }
    }
}

/// What the typed name is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameOf {
    Object(u64),
    Scene,
}

/// The longest name an object or scene can have, in characters.
const NAME_MAX: usize = 60;

/// A name that is safe to suggest as a file name.
fn safe_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// An object bead's menu (right-click).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectAction {
    Duplicate,
    /// Shows with two or more selected.
    Group,
    /// Shows on a group.
    Ungroup,
    /// Opens the Replicate pill.
    Replicate,
    /// Opens the Randomize pill.
    Randomize,
    Rename,
    Hide,
    EditMaterial,
    Export,
    Delete,
}

impl ObjectAction {
    pub const MENU: [ObjectAction; 10] = [
        ObjectAction::Duplicate,
        ObjectAction::Group,
        ObjectAction::Ungroup,
        ObjectAction::Replicate,
        ObjectAction::Randomize,
        ObjectAction::Rename,
        ObjectAction::Hide,
        ObjectAction::EditMaterial,
        ObjectAction::Export,
        ObjectAction::Delete,
    ];

    /// The menu for an object of `kind`: lights have no material and don't
    /// export, nor do the endless planes; groups export but have no
    /// material. `many`: it is one of two or more selected (Group shows).
    pub fn menu(kind: &ObjectKind, many: bool) -> Vec<ObjectAction> {
        let group = *kind == ObjectKind::Group;
        ObjectAction::MENU
            .into_iter()
            .filter(|a| match a {
                ObjectAction::Group => many,
                ObjectAction::Ungroup => group,
                ObjectAction::Replicate | ObjectAction::Randomize => kind.is_body() || group,
                ObjectAction::EditMaterial => kind.is_body(),
                ObjectAction::Export => exports(kind),
                _ => true,
            })
            .collect()
    }

    /// `visible`: whether the object shows now (Hide or Show).
    pub fn label(self, visible: bool) -> &'static str {
        match self {
            ObjectAction::Duplicate => "Duplicate",
            ObjectAction::Group => "Group",
            ObjectAction::Ungroup => "Ungroup",
            ObjectAction::Replicate => "Replicate…",
            ObjectAction::Randomize => "Randomize…",
            ObjectAction::Rename => "Rename",
            ObjectAction::Hide if visible => "Hide",
            ObjectAction::Hide => "Show",
            ObjectAction::EditMaterial => "Edit material",
            ObjectAction::Export => "Export…",
            ObjectAction::Delete => "Delete",
        }
    }
}

/// Whether an object of `kind` can be exported: bodies (not endless
/// planes) and groups (with what shows in them).
fn exports(kind: &ObjectKind) -> bool {
    (kind.is_body() && !matches!(kind, ObjectKind::Shape(s) if is_plane(*s)))
        || *kind == ObjectKind::Group
}

/// The seed after `prev`: a hash of it, in 0..=9999 and never `prev`.
fn fresh_seed(prev: u32) -> u32 {
    let mut s = prev.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15);
    s ^= s >> 15;
    s = s.wrapping_mul(0x2C1B_3C6D);
    s ^= s >> 12;
    let next = s % 10_000;
    if next == prev {
        (next + 1) % 10_000
    } else {
        next
    }
}

/// An item in the Add pill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AddItem {
    Shape(Shape),
    Light,
    SpotLight,
    SquareLight,
    AreaLight,
    Text,
    /// Picks an SVG first.
    Logo,
    /// Picks a picture first.
    Picture,
    /// Picks an OBJ or glTF file first.
    Model,
    Terrain,
    Rock,
    Tree,
}

impl AddItem {
    pub const MENU: [AddItem; 24] = [
        AddItem::Shape(Shape::Sphere),
        AddItem::Shape(Shape::Cube),
        AddItem::Shape(Shape::Cylinder),
        AddItem::Shape(Shape::Cone),
        AddItem::Shape(Shape::Torus { minor: 0.3 }),
        AddItem::Shape(Shape::Pyramid),
        AddItem::Shape(Shape::Disc),
        AddItem::Shape(Shape::Square),
        AddItem::Shape(Shape::Blob { strength: 1.0 }),
        AddItem::Rock,
        AddItem::Tree,
        AddItem::Shape(Shape::Ground),
        AddItem::Shape(Shape::Water),
        AddItem::Shape(Shape::Slab),
        AddItem::Shape(Shape::CloudPlane),
        AddItem::Terrain,
        AddItem::Light,
        AddItem::SpotLight,
        AddItem::SquareLight,
        AddItem::AreaLight,
        AddItem::Text,
        AddItem::Logo,
        AddItem::Picture,
        AddItem::Model,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AddItem::Shape(Shape::Sphere) => "Sphere",
            AddItem::Shape(Shape::Cube) => "Cube",
            AddItem::Shape(Shape::Cylinder) => "Cylinder",
            AddItem::Shape(Shape::Cone) => "Cone",
            AddItem::Shape(Shape::Torus { .. }) => "Torus",
            AddItem::Shape(Shape::Pyramid) => "Pyramid",
            AddItem::Shape(Shape::Disc) => "Disc",
            AddItem::Shape(Shape::Square) => "Square",
            AddItem::Shape(Shape::Blob { .. }) => "Blob",
            AddItem::Rock => "Rock",
            AddItem::Tree => "Tree",
            AddItem::Shape(Shape::Ground) => "Ground",
            AddItem::Shape(Shape::Water) => "Water",
            AddItem::Shape(Shape::Slab) => "Slab",
            AddItem::Shape(Shape::CloudPlane) => "Clouds",
            AddItem::Light => "Light",
            AddItem::SpotLight => "Spot light",
            AddItem::SquareLight => "Square light",
            AddItem::AreaLight => "Area light",
            AddItem::Text => "Text",
            AddItem::Logo => "Logo…",
            AddItem::Picture => "Picture…",
            AddItem::Model => "Model…",
            AddItem::Terrain => "Terrain",
        }
    }
}

/// The gallery's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartAction {
    New,
}

/// Which colour a wheel sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColourFor {
    /// The selected object's colour.
    Surface,
    /// Its second (pattern) colour.
    Surface2,
    SkyTop,
    SkyHorizon,
    Sun,
    Haze,
    Fog,
    Clouds,
    /// The selected light's colour.
    Light,
    /// A layer's colour, by index, in the material the pill edits.
    Layer(usize),
    /// The volume's colour, in the material the pill edits.
    Volume,
}

/// Which face of an extruded text or logo a bevel is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
}

/// The settings in pills: numbers first, then buttons and toggles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    PosX,
    PosY,
    PosZ,
    TurnX,
    TurnY,
    TurnZ,
    SizeX,
    SizeY,
    SizeZ,
    Fov,
    SunAz,
    SunEl,
    SunStrength,
    Haze,
    Fog,
    FogHeight,
    CloudCover,
    CloudHeight,
    Ambient,
    Gloss,
    Shine,
    Mirror,
    Clear,
    Bend,
    Bump,
    PatternScale,
    RenderW,
    RenderH,
    LightStrength,
    LightRange,
    /// A spot or square light's full cone angle, degrees.
    LightCone,
    /// A spot or square light's fading share of its half-angle.
    LightSoftness,
    /// An area light's size.
    LightWidth,
    LightHeight,
    ShadowSoftness,
    GelScale,
    /// A material's mirror blur.
    ReflectionBlur,
    /// A material's picture texture: its scale, then its buttons.
    TextureScale,
    /// Picture…: ask for a picture texture.
    TexturePick,
    TextureRemove,
    TextureMapping(Mapping),
    /// Open a pill from the material pill.
    Sub(MaterialSub),
    /// The Layers pill: each layer's numbers (by index), then its chips
    /// and buttons.
    LayerAmount(usize),
    LayerScale(usize),
    LayerAdd,
    LayerRemove(usize),
    LayerPattern(usize, Pattern),
    LayerDrive(usize, Drive),
    /// The Volume pill: its numbers, then its switch.
    VolumeDensity,
    Patchiness,
    Volume,
    // The Effects pill: each effect's number, then its switch.
    SunSize,
    Aperture,
    Focus,
    SkyLightAmount,
    SoftShadows,
    BlurredReflections,
    DepthBlur,
    SkyLight,
    // The Sky pill's new rows: numbers, then the switches.
    /// Hours, 0..24.
    TimeOfDay,
    SunGlow,
    MoonPhase,
    StarDensity,
    RainbowStrength,
    /// The sky's 3D clouds: their slab's thickness and density.
    CloudThickness,
    CloudDensity,
    /// The size of the sky's clouds, flat or 3D (R76).
    CloudScale,
    Moon,
    Stars,
    Rainbow,
    Clouds3d,
    TorusMinor,
    /// A blob's strength, 0.1..2.
    BlobStrength,
    /// A rock's seed, roughness and sharpness; and a button for a fresh seed.
    RockSeed,
    RockRoughness,
    RockSharpness,
    NewRock,
    /// A tree's kind chips, numbers, and a button for a fresh seed.
    TreeKind(TreeKind),
    TreeSeed,
    TreeHeight,
    TreeTrunk,
    TreeBranches,
    TreeLeafSize,
    TreeLeafDensity,
    NewTree,
    /// A text or logo's depth.
    Depth,
    BevelSize(Side),
    LetterSpacing,
    LineSpacing,
    LookThrough,
    CameraFromView,
    QuickView(Quick),
    Pattern(Pattern),
    /// A light's gel chip: `None` takes the gel away.
    Gel(Pattern),
    /// Built-in presets, then the owner's.
    Preset(usize),
    SavePreset,
    Colour(ColourFor),
    Quality(Quality),
    /// An index into [`RENDER_SIZES`].
    SizePreset(usize),
    RenderGo,
    RenderStop,
    RenderSave,
    RenderBack,
    /// Start typing the selected text's text.
    TextEdit,
    /// Open (or close) the font list.
    Font,
    Bold,
    Italic,
    BevelStyle(Side, BevelStyle),
    Align(Align),
    // The Terrain pill: numbers, then chips and buttons.
    BrushSize,
    BrushStrength,
    Roughness,
    Seed,
    ErosionAmount,
    CliffSlope,
    SnowLine,
    TerrainBrush(crate::scene::Brush),
    TerrainStyle(crate::scene::Style),
    MakeNew,
    WaterErode,
    ThermalErode,
    TerrainRes(u32),
    /// The Terrain pill's Symmetric lattice: on or off.
    Lattice(bool),
    ImportHeightmap,
    /// A Look row (or a tree's Bark or Leaves row): opens the material
    /// pill for that band or part.
    Look(MaterialFor),
    // The Replicate pill: numbers (an axis each for the triples), then
    // its button.
    Copies,
    RepMove(usize),
    RepTurn(usize),
    RepSize(usize),
    MakeCopies,
    // The Randomize pill.
    ScatterMove,
    ScatterTurn,
    ScatterSize,
    ScatterSeed,
    Scatter,
    /// An Align chip: line the selection up along an axis (0 x, 1 y, 2 z).
    AlignTo(usize, Edge),
    /// A Combine chip: how the selected thing takes part in its group's
    /// solid.
    Combine(Combine),
}

/// What a click landed on (topmost first in the UI scene).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Tool(Tool),
    SceneBead,
    SceneMenu(SceneAction),
    /// An object bead.
    Object(u64),
    ObjectMenu(u64, ObjectAction),
    Add(AddItem),
    Control(Control),
    /// The colour wheel, centred here (logical px).
    Wheel(ColourFor, i32, i32),
    /// The dark-to-bright strip: its left end and width (logical px).
    Shade(ColourFor, i32, i32),
    /// The sun dome: its centre and radius (logical px).
    SunDome(i32, i32, i32),
    Start(StartAction),
    Recent(usize),
    Forget(usize),
    /// The font list's search line.
    FontSearch,
    /// A font in the list (an index into [`Editor::families`]).
    FontPick(usize),
    /// Inside a pill or menu but on nothing: keeps clicks off the view.
    Backing,
}

/// The shortcut keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Tool(Tool),
    Delete,
    Duplicate,
    Undo,
    Redo,
    Render,
    Frame,
    Escape,
    Group,
    Ungroup,
}

/// The command a key press means, if any.
pub fn shortcut(key: &Key, m: Mods) -> Option<Command> {
    use Command as C;
    Some(match (key, m.ctrl, m.shift) {
        (Key::Char('z'), true, false) => C::Undo,
        (Key::Char('z'), true, true) => C::Redo,
        (Key::Char('y'), true, false) => C::Redo,
        (Key::Char('d'), true, _) => C::Duplicate,
        (Key::Char('r'), true, _) => C::Render,
        (Key::Char('g'), true, false) => C::Group,
        (Key::Char('g'), true, true) => C::Ungroup,
        (Key::Delete | Key::Backspace, false, _) => C::Delete,
        (Key::Escape, _, _) => C::Escape,
        (Key::Char('f'), false, _) => C::Frame,
        (Key::Char(c), false, _) => C::Tool(Tool::ALL.into_iter().find(|t| t.key() == *c)?),
        _ => return None,
    })
}

/// Where on a sun dome centred at `c` with radius `r` the sun at azimuth
/// `az` and elevation `el` (degrees) sits. The dome is the sky seen from
/// above: +x to the right, +z down the screen, the zenith in the middle.
pub fn dome_point(az: f32, el: f32, c: (f32, f32), r: f32) -> (f32, f32) {
    let rho = r * (1.0 - el.clamp(0.0, 90.0) / 90.0);
    let a = az.to_radians();
    (c.0 + rho * a.sin(), c.1 + rho * a.cos())
}

/// The sun's (azimuth, elevation) for a press at `at` on the dome.
pub fn dome_angles(c: (f32, f32), r: f32, at: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (at.0 - c.0, at.1 - c.1);
    let az = dx.atan2(dy).to_degrees().rem_euclid(360.0);
    let d = (dx * dx + dy * dy).sqrt() / r.max(1.0);
    (az, 90.0 * (1.0 - d.min(1.0)))
}

pub struct Editor {
    pub scene: Option<Scene>,
    pub id: Option<Id>,
    /// The primary selection (its pill and gizmo show).
    pub selected: Option<u64>,
    /// The rest of the selection (Shift+click), beside `selected`.
    pub also: Vec<u64>,
    /// The Replicate or Randomize pill is showing.
    pub scene_tool: Option<SceneTool>,
    /// The Replicate pill's settings.
    pub replicate: scene_tools::Replicate,
    /// The Randomize pill's settings.
    pub scatter: scene_tools::Scatter,
    /// None: no tool (after Escape); the view only orbits.
    pub tool: Option<Tool>,
    /// The chosen tool's pill is showing.
    pub tool_open: bool,
    /// The material pill shows instead of the object pill.
    pub material_open: bool,
    /// Which material the material pill edits.
    pub material_for: MaterialFor,
    /// A pill opened from the material pill, showing in its place (Esc
    /// goes back to it).
    pub material_sub: Option<MaterialSub>,
    pub view: View,
    pub win: (f32, f32),
    /// The view is the render camera: navigating moves the camera.
    pub look_through: bool,
    pub render: RenderState,
    pub store: Store,
    pub recent: Vec<Recent>,
    pub user_presets: Vec<Material>,
    pub note: Option<(String, Instant)>,
    pub pointer: (f32, f32),
    pub hover: Option<Target>,
    /// The open menu: `SceneBead` or an `Object`.
    pub menu: Option<Target>,
    /// The colour wheel is showing for this colour.
    pub picker: Option<ColourFor>,
    /// The render size pill is showing.
    pub sizes_open: bool,
    /// The Effects pill is showing.
    pub effects_open: bool,
    /// A number being typed in: which, and the digits so far.
    pub entering: Option<(Control, String)>,
    /// An object being renamed, and its name so far.
    pub renaming: Option<(RenameOf, String)>,
    /// The name so far of a material being kept as a preset.
    pub naming_preset: Option<String>,
    /// The selected text's text being typed (shown live, one undo step
    /// when it's done).
    pub typing: Option<String>,
    /// Which text is being typed into, and how it was.
    typing_of: Option<Typing>,
    /// Installed font families, read when the font list first opens.
    pub families: Vec<String>,
    /// The font list is open.
    pub font_search: Option<FontSearch>,
    /// Each wheel's colour (hue and saturation kept even at black).
    hsv: HashMap<ColourFor, [f32; 3]>,
    gesture: Gesture,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    /// The last undo step came from a run of scrolls on this, last
    /// scrolled then. Any press or key ends the run.
    run: Option<(Run, Instant)>,
    changed_at: Option<Instant>,
    /// The last finished frame, not yet kept as the thumbnail.
    thumb: Option<Frame>,
    /// Effects waiting to go back from [`Editor::on`].
    out: Vec<Effect>,
    /// This drop holds the open kept scene.
    claim: Option<Claim>,
    /// Brush strokes begun (seeds each stroke's Roughen anew).
    strokes: u32,
    /// Terrains of the open scene with an erosion running.
    eroding: HashSet<u64>,
}

/// What a run of scroll events is changing (one undo step for the run).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Run {
    Number(Control),
    Camera,
}

/// What a press-and-drag is doing.
enum Gesture {
    None,
    Orbit {
        last: (f32, f32),
        before: Option<Scene>,
    },
    Pan {
        last: (f32, f32),
        before: Option<Scene>,
    },
    /// Dragging an object or one of its gizmo handles.
    Object {
        id: u64,
        mode: gizmo::Mode,
        handle: gizmo::Handle,
        start: crate::scene::Transform,
        /// The rest of the selection, moving with it, and where each began.
        others: Vec<(u64, Transform)>,
        from: (f32, f32),
        before: Scene,
    },
    Number {
        control: Control,
        last_x: f32,
        /// Dragged (rather than clicked).
        moved: bool,
        before: Option<Scene>,
    },
    Wheel {
        which: ColourFor,
        centre: (f32, f32),
        before: Option<Scene>,
    },
    Shade {
        which: ColourFor,
        x0: f32,
        w: f32,
        before: Option<Scene>,
    },
    Dome {
        c: (f32, f32),
        r: f32,
        before: Option<Scene>,
    },
    /// Sculpting a terrain (the scene is unchanged until it ends).
    Stroke(TerrainStroke),
    /// An object bead held: let go on another object bead, the two are
    /// grouped; anywhere else, nothing.
    Bead {
        id: u64,
        from: (f32, f32),
    },
}

impl Editor {
    pub fn new(store: Store) -> Editor {
        let recent = store.recent();
        let user_presets = crate::scene::presets::user_presets(store.root());
        Editor {
            scene: None,
            id: None,
            selected: None,
            also: Vec::new(),
            scene_tool: None,
            replicate: Default::default(),
            scatter: Default::default(),
            tool: Some(Tool::Select),
            tool_open: true,
            material_open: false,
            material_for: MaterialFor::Object,
            material_sub: None,
            view: View::from_camera(&crate::scene::new_scene().camera),
            win: (960.0, 680.0),
            look_through: false,
            render: RenderState::default(),
            store,
            recent,
            user_presets,
            note: None,
            pointer: (0.0, 0.0),
            hover: None,
            menu: None,
            picker: None,
            sizes_open: false,
            effects_open: false,
            entering: None,
            renaming: None,
            naming_preset: None,
            typing: None,
            typing_of: None,
            families: Vec::new(),
            font_search: None,
            hsv: HashMap::new(),
            gesture: Gesture::None,
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            changed_at: None,
            thumb: None,
            out: Vec::new(),
            claim: None,
            strokes: 0,
            eroding: HashSet::new(),
        }
    }

    // ---- Scenes in and out ----------------------------------------------

    fn start(&mut self, scene: Scene, id: Id, claim: Option<Claim>) {
        // Whatever was under way belonged to the old scene.
        self.end_gestures();
        self.view = View::from_camera(&scene.camera);
        // Every asset undo can bring back is named now or made later:
        // young now, so another drop's sweep doesn't take it.
        for name in scene.asset_names() {
            let _ = crate::io::assets::touch(name);
        }
        self.scene = Some(scene);
        self.id = Some(id);
        self.claim = claim;
        self.select(None);
        self.look_through = false;
        self.undo.clear();
        self.redo.clear();
        self.eroding.clear();
        self.run = None;
        self.hsv.clear();
        self.changed_at = None;
        self.reset_render();
    }

    /// Start a new scene here (it is kept from now on).
    pub fn new_scene_here(&mut self) {
        let id = self.store.create();
        let claim = self.store.claim(&id).ok();
        self.start(crate::scene::new_scene(), id, claim);
        self.changed_at = Some(Instant::now());
    }

    /// Carry on with kept scene `id`. A scene from a newer version doesn't
    /// load, so it is never kept over.
    pub fn open_kept(&mut self, id: Id) -> io::Result<()> {
        let claim = self
            .store
            .claim(&id)
            .map_err(|_| io::Error::other("it's open in another drop"))?;
        let scene = self.store.load(&id)?;
        self.start(scene, id, Some(claim));
        self.note_missing();
        Ok(())
    }

    /// Put the scene away (it was kept just before) and show the gallery.
    pub fn close_scene(&mut self) {
        self.end_gestures();
        self.scene = None;
        self.id = None;
        self.claim = None;
        self.select(None);
        self.look_through = false;
        self.undo.clear();
        self.redo.clear();
        self.eroding.clear();
        self.run = None;
        self.changed_at = None;
        self.reset_render();
        self.recent = self.store.recent();
    }

    /// Drop every press, pill and bit of typing under way.
    fn end_gestures(&mut self) {
        self.gesture = Gesture::None;
        self.menu = None;
        self.picker = None;
        self.sizes_open = false;
        self.effects_open = false;
        self.material_open = false;
        self.material_sub = None;
        self.entering = None;
        self.renaming = None;
        self.naming_preset = None;
        self.typing = None;
        self.typing_of = None;
        self.font_search = None;
        self.scene_tool = None;
    }

    pub fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.note = Some((text.clone(), Instant::now()));
        self.out.push(Effect::Note(text));
    }

    /// Effects from calls made outside [`Editor::on`] (they also go out
    /// with the next `on`).
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }

    /// The kept copy is due: the save to make, when it is (2 s after the
    /// last change and never mid-drag, or at once when `force`d). It carries
    /// the last finished render as the thumbnail, once.
    /// Text being typed in isn't kept until it's done; a forced save
    /// finishes it first.
    pub fn due_save(&mut self, force: bool) -> Option<Job> {
        if force {
            self.finish_typing();
        }
        let at = self.changed_at?;
        if !force && (at.elapsed() < SAVE_AFTER || self.busy() || self.typing.is_some()) {
            return None;
        }
        let (id, scene) = (self.id.clone()?, self.scene.clone()?);
        self.changed_at = None;
        // What undo or redo could bring back stays young (the saver
        // touches it), however long this session runs.
        let touch = self
            .undo
            .iter()
            .chain(&self.redo)
            .flat_map(Scene::asset_names)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(String::from)
            .collect();
        Some(Job {
            id,
            scene,
            thumb: self.thumb.take(),
            touch,
        })
    }

    // ---- Undo -----------------------------------------------------------

    /// The scene changed: keep it soon, and stop a render of the old one
    /// (its last frame stays up).
    fn dirty(&mut self) {
        self.changed_at = Some(Instant::now());
        self.stop_render();
    }

    /// Record `before` as one undo step if the scene has changed since.
    fn commit(&mut self, before: Scene) {
        self.run = None;
        if self.scene.as_ref().is_none_or(|s| *s == before) {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty();
    }

    /// Change the scene with `f`, as one undo step.
    fn edit(&mut self, f: impl FnOnce(&mut Scene)) {
        let Some(scene) = &mut self.scene else { return };
        let before = scene.clone();
        f(scene);
        self.commit(before);
    }

    /// Change the scene with `f` as part of a run of scrolls on the same
    /// thing: the whole run is one undo step. A run ends at any press or
    /// key, or after a pause of [`RUN_GAP`].
    fn edit_run(&mut self, run: Run, f: impl FnOnce(&mut Editor)) {
        let Some(before) = self.scene.clone() else {
            return;
        };
        f(self);
        if self.scene.as_ref() == Some(&before) {
            return;
        }
        let same = self
            .run
            .is_some_and(|(r, at)| r == run && at.elapsed() < RUN_GAP);
        if same {
            self.dirty();
        } else {
            self.commit(before);
        }
        self.run = Some((run, Instant::now()));
    }

    pub fn undo(&mut self) {
        self.step_history(true);
    }

    pub fn redo(&mut self) {
        self.step_history(false);
    }

    fn step_history(&mut self, back: bool) {
        let Some(scene) = &mut self.scene else { return };
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(other) = from.pop() else { return };
        to.push(std::mem::replace(scene, other));
        self.run = None;
        if self.look_through {
            self.view = View::from_camera(&scene.camera);
        }
        self.prune_selection();
        self.dirty();
    }

    // ---- Render ---------------------------------------------------------

    /// Render the scene as a new generation; frames of older ones are refused.
    fn start_render(&mut self) {
        let Some(scene) = &self.scene else { return };
        self.render.generation += 1;
        self.render.running = true;
        self.render.showing = true;
        self.render.latest = None;
        self.out
            .push(Effect::StartRender(self.render.generation, scene.clone()));
    }

    /// Stop a running render. A stopped render sends no last frame, so it is
    /// marked stopped here, and its generation is retired so a late frame
    /// can't mark it running again. The last frame stays up.
    fn stop_render(&mut self) {
        if self.render.running {
            self.render.running = false;
            self.render.generation += 1;
            self.out.push(Effect::StopRender);
        }
    }

    /// Back to editing from the render view; late frames don't reopen it.
    fn leave_render(&mut self) {
        self.stop_render();
        if self.render.showing {
            self.render.showing = false;
            self.render.generation += 1;
        }
    }

    fn reset_render(&mut self) {
        self.render.generation += 1;
        self.render.running = false;
        self.render.showing = false;
        self.render.latest = None;
        self.thumb = None;
    }

    /// A frame from render `id` (through [`RenderState::accept`]); a
    /// finished one becomes the scene's thumbnail at the next save.
    pub fn accept_frame(&mut self, id: u64, f: Frame) -> bool {
        let done = f.done;
        if !self.render.accept(id, f) {
            return false;
        }
        if done && self.scene.is_some() {
            self.thumb = self.render.latest.clone();
            self.changed_at.get_or_insert_with(Instant::now);
        }
        true
    }

    // ---- Tools, objects, the camera ---------------------------------------

    /// Choose tool `t` (None: no tool) and show its pill.
    pub fn set_tool(&mut self, t: Option<Tool>) {
        self.tool = t;
        self.tool_open = t.is_some();
        self.picker = None;
        self.menu = None;
        self.material_open = false;
        self.material_sub = None;
        self.scene_tool = None;
    }

    fn selected_object(&self) -> Option<&crate::scene::Object> {
        self.scene.as_ref()?.get(self.selected?)
    }

    /// The frame object `id`'s Transform is in (its group's world matrix),
    /// where its gizmo is drawn and dragged.
    fn frame_of(&self, id: u64) -> Mat4 {
        self.scene
            .as_ref()
            .map_or(Mat4::IDENTITY, |s| s.parent_matrix(id))
    }

    /// The selected object's gizmo, as the tool says: Select moves, Turn
    /// turns, Size sizes. Point lights and the endless planes only move;
    /// other lights move and turn.
    pub fn gizmo_mode(&self) -> Option<gizmo::Mode> {
        let o = self
            .selected_object()
            .filter(|o| self.scene.as_ref().is_some_and(|s| s.shown(o.id)))?;
        let mode = match self.tool? {
            Tool::Select => gizmo::Mode::Move,
            Tool::Turn => gizmo::Mode::Turn,
            Tool::Size => gizmo::Mode::Size,
            _ => return None,
        };
        let ok = match &o.kind {
            // A point light only moves; the others turn too.
            ObjectKind::Light(l) => {
                mode == gizmo::Mode::Move
                    || (mode == gizmo::Mode::Turn && l.shape != LampShape::Point)
            }
            ObjectKind::Shape(s) if is_plane(*s) => mode == gizmo::Mode::Move,
            _ => true,
        };
        ok.then_some(mode)
    }

    /// The selected object's gizmo handles (screen polylines), for drawing.
    pub fn gizmo(&self) -> Vec<(gizmo::Handle, Vec<(f32, f32)>)> {
        if self.tool == Some(Tool::Terrain) {
            return self.brush_circle();
        }
        match (self.gizmo_mode(), self.selected_object()) {
            (Some(mode), Some(o)) => {
                gizmo::handles(mode, &o.at, &self.frame_of(o.id), &self.view, self.win)
            }
            _ => Vec::new(),
        }
    }

    /// The handle being dragged, or else the one under the pointer.
    pub fn hot_handle(&self) -> Option<gizmo::Handle> {
        if let Gesture::Object { handle, .. } = &self.gesture {
            return Some(*handle);
        }
        let mode = self.gizmo_mode()?;
        let o = self.selected_object()?;
        gizmo::hit(
            mode,
            &o.at,
            &self.frame_of(o.id),
            &self.view,
            self.win,
            self.pointer,
        )
    }

    /// The nearest shown object under `at` (itself, not its group);
    /// endless planes count. A light is a point, picked when the press is
    /// near it on screen. A group with booleans is picked as its solid
    /// (traced): the member whose surface is hit. (A terrain member is
    /// picked as itself: no mesh is built on the window thread.)
    fn pick(&self, at: (f32, f32)) -> Option<u64> {
        let scene = self.scene.as_ref()?;
        let ray = self.view.ray_at(at, self.win);
        let mut best: Option<(f32, u64)> = None;
        let lay = scene.layout();
        let plan = csg::Plan::new(scene);
        let booleans = !plan.is_empty();
        // The solids' members, placed: picked through their solids.
        let mut leaves: Vec<(Prepared, Geom)> = Vec::new();
        let mut leaf_at = vec![None; scene.objects.len()];
        for (i, o) in scene.objects.iter().enumerate() {
            if !lay.shown[i] {
                continue;
            }
            let world = lay.world[i];
            let t = match &o.kind {
                ObjectKind::Light(_) => {
                    let pos = world.w_axis.truncate();
                    self.view
                        .to_screen(pos, self.win)
                        .filter(|p| (p.0 - at.0).hypot(p.1 - at.1) <= LIGHT_PICK)
                        .map(|_| (pos - ray.o).length())
                }
                // Marched over its heights, as strokes are (R40): no mesh
                // or BVH is built on the window thread.
                ObjectKind::Terrain(t) => terrain::load(&t.heights)
                    .and_then(|h| terrain_edit::ray_terrain(&h, &world, &ray, t.symmetric))
                    .map(|(_, t)| t),
                kind => geom_of(kind).and_then(|g| {
                    let p = Prepared::new(o.id, &g, world);
                    if booleans && plan.member(i) {
                        leaf_at[i] = Some(leaves.len());
                        leaves.push((p, g));
                        return None;
                    }
                    first_hit(&p, &g, &ray, 1e-4, f32::INFINITY).map(|(h, _)| h.t)
                }),
            };
            if let Some(t) = t
                && best.is_none_or(|(b, _)| t < b)
            {
                best = Some((t, o.id));
            }
        }
        // Fused blobs: traced as their set, each picking the blob that
        // counts most where it's hit.
        let blob_at = |g: &Geom, h: &crate::trace::Hit, id: u64| match g {
            Geom::Blobs(b) => b.dominant(h.local).unwrap_or(id),
            _ => id,
        };
        for set in blob::sets(scene, &lay, |i| lay.shown[i]) {
            let first = set.members[0];
            let g = Geom::Blobs(set.blobs);
            let p = Prepared::new(scene.objects[first].id, &g, set.world);
            if booleans && plan.member(first) {
                leaf_at[first] = Some(leaves.len());
                leaves.push((p, g));
            } else if let Some((h, _)) = first_hit(&p, &g, &ray, 1e-4, f32::INFINITY)
                && best.is_none_or(|(b, _)| h.t < b)
            {
                best = Some((h.t, blob_at(&g, &h, p.id)));
            }
        }
        if booleans {
            let leaf = |i: usize| leaf_at[i];
            for g in plan.tops() {
                let Some(s) = csg::Solid::build(&plan, scene, g, &leaf, leaves.as_slice()) else {
                    continue;
                };
                if let Some((k, h, _)) = s.first_hit(leaves.as_slice(), &ray, 1e-4, f32::INFINITY)
                    && best.is_none_or(|(b, _)| h.t < b)
                {
                    let (p, g) = &leaves[k];
                    best = Some((h.t, blob_at(g, &h, p.id)));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Add `item` (see [`Editor::add_object`]). A logo or picture asks
    /// for its file first.
    fn add(&mut self, item: AddItem) {
        if self.scene.is_none() {
            return;
        }
        let preset = |name| presets::preset(name).expect("built-in preset");
        let (kind, material) = match item {
            AddItem::Logo => return self.out.push(Effect::PickOpen(OpenFor::Logo)),
            AddItem::Picture => return self.out.push(Effect::PickOpen(OpenFor::Picture)),
            AddItem::Model => return self.out.push(Effect::PickOpen(OpenFor::Model)),
            AddItem::Terrain => return self.add_terrain(),
            AddItem::Light | AddItem::SpotLight | AddItem::SquareLight | AddItem::AreaLight => {
                let shape = match item {
                    AddItem::SpotLight => LampShape::SPOT,
                    AddItem::SquareLight => LampShape::SQUARE,
                    AddItem::AreaLight => LampShape::AREA,
                    _ => LampShape::Point,
                };
                let lamp = Lamp {
                    shape,
                    ..Lamp::default()
                };
                (ObjectKind::Light(lamp), preset("Plastic"))
            }
            // A slab is 2 thick; a cloud plane 4, of white cloud.
            AddItem::Shape(s @ Shape::Slab) => {
                let size = Vec3::new(1.0, 2.0, 1.0);
                return self.add_object_sized(ObjectKind::Shape(s), preset("Water"), None, size);
            }
            AddItem::Shape(s @ Shape::CloudPlane) => {
                let cloud = Material {
                    name: "Cloud".to_string(),
                    volume: Some(Volume {
                        density: 1.0,
                        colour: [1.0; 3],
                        patchiness: 0.6,
                    }),
                    ..Material::default()
                };
                let size = Vec3::new(1.0, 4.0, 1.0);
                return self.add_object_sized(ObjectKind::Shape(s), cloud, None, size);
            }
            AddItem::Shape(s) => (
                ObjectKind::Shape(s),
                preset(match s {
                    Shape::Ground => "Sand",
                    Shape::Water => "Water",
                    _ => "Plastic",
                }),
            ),
            AddItem::Text => (ObjectKind::Text(TextSpec::default()), preset("Gold")),
            AddItem::Rock => (ObjectKind::Rock(RockSpec::default()), preset("Rock")),
            AddItem::Tree => (ObjectKind::Tree(TreeSpec::default()), preset("Wood")),
        };
        self.add_object(kind, material, None);
    }

    /// Give the selected rock a fresh seed (one undo step).
    fn new_rock(&mut self) {
        if let Some(ObjectKind::Rock(r)) = self.selected_object().map(|o| &o.kind) {
            let seed = fresh_seed(r.seed);
            self.new_rock_with(seed);
        }
    }

    /// Give the selected rock `seed` (one undo step).
    pub(crate) fn new_rock_with(&mut self, seed: u32) {
        self.finish_typing();
        let Some(id) = self.selected else { return };
        self.edit(|s| {
            if let Some(ObjectKind::Rock(r)) = s.get_mut(id).map(|o| &mut o.kind) {
                r.seed = seed;
            }
        });
    }

    /// Give the selected tree a fresh seed (one undo step).
    fn new_tree(&mut self) {
        if let Some(ObjectKind::Tree(t)) = self.selected_object().map(|o| &o.kind) {
            let seed = fresh_seed(t.seed);
            self.new_tree_with(seed);
        }
    }

    /// Give the selected tree `seed` (one undo step).
    pub(crate) fn new_tree_with(&mut self, seed: u32) {
        self.edit_tree(|t| t.seed = seed);
    }

    /// Change the selected tree, as one undo step.
    fn edit_tree(&mut self, f: impl FnOnce(&mut TreeSpec)) {
        self.finish_typing();
        let Some(id) = self.selected else { return };
        self.edit(|s| {
            if let Some(ObjectKind::Tree(t)) = s.get_mut(id).map(|o| &mut o.kind) {
                f(t);
            }
        });
    }

    /// Where the view's centre ray meets the ground (else 6 units ahead),
    /// and the ray's direction: where new things go.
    fn placement(&self) -> (Vec3, Vec3) {
        let ray = self
            .view
            .ray_at((self.win.0 / 2.0, self.win.1 / 2.0), self.win);
        let t = (ray.d.y < -1e-6)
            .then(|| -ray.o.y / ray.d.y)
            .filter(|t| *t > 0.0)
            .unwrap_or(ADD_AHEAD);
        (ray.at(t), ray.d)
    }

    /// Add an object where the view's centre ray meets the ground (else 6
    /// units ahead), resting on y = 0 by the bottom of its bounds; a light
    /// floats 3 up, and a terrain's near edge is there instead of its
    /// centre. One undo step; it's selected. `name` replaces the
    /// kind's own name.
    fn add_object(&mut self, kind: ObjectKind, material: Material, name: Option<String>) {
        self.add_object_sized(kind, material, name, Vec3::ONE);
    }

    /// [`Editor::add_object`] at `size`.
    fn add_object_sized(
        &mut self,
        kind: ObjectKind,
        material: Material,
        name: Option<String>,
        size: Vec3,
    ) {
        // Typing in progress is its own undo step, before this one.
        self.finish_typing();
        self.font_search = None;
        let (mut p, d) = self.placement();
        // A terrain reaches away from the view, its near edge there (R43).
        let ahead = glam::Vec2::new(d.x, d.z);
        if matches!(kind, ObjectKind::Terrain(_)) && ahead.length() > 1e-4 {
            let a = ahead.normalize();
            // How far its centre is from its edge, along `a`.
            let reach = (size.x / a.x.abs()).min(size.z / a.y.abs());
            p += Vec3::new(a.x, 0.0, a.y) * reach;
        }
        let y = match &kind {
            ObjectKind::Light(_) => 3.0,
            ObjectKind::Shape(Shape::CloudPlane) => CLOUD_LIFT,
            // A slab's floor clears the Ground's top (as a terrain's
            // does, R39): shared, refracted rays could start under it.
            ObjectKind::Shape(Shape::Slab) => size.y + terrain_edit::TERRAIN_LIFT,
            ObjectKind::Shape(s) => rest_height(*s) * size.y,
            // Its bottom is y = 0 (without building its mesh).
            ObjectKind::Terrain(_) => terrain_edit::TERRAIN_LIFT,
            k => text_edit::local_bounds(k).map_or(0.0, |(lo, _)| -lo.y * size.y),
        };
        let at = Transform {
            pos: Vec3::new(p.x, y, p.z),
            size,
            ..Transform::default()
        };
        let mut new = None;
        self.edit(|s| {
            let id = s.add(kind, at, material);
            if let (Some(o), Some(name)) = (s.get_mut(id), name) {
                o.name = name;
            }
            new = Some(id);
        });
        self.select(new);
    }

    /// A menu action on `id`. Duplicate, Hide, Delete, Group, Replicate…
    /// and Randomize… take the whole selection if `id` is in it.
    fn object_action(&mut self, id: u64, a: ObjectAction) {
        self.menu = None;
        let Some(o) = self.scene.as_ref().and_then(|s| s.get(id)) else {
            return;
        };
        let ids = self.acting_on(id);
        match a {
            ObjectAction::Duplicate => {
                let mut new = Vec::new();
                self.edit(|s| new.extend(ids.iter().filter_map(|i| s.duplicate(*i))));
                if !new.is_empty() {
                    self.select_all(&new);
                }
            }
            ObjectAction::Group => self.group_selection(),
            ObjectAction::Ungroup => self.ungroup_all(&ids),
            ObjectAction::Replicate | ObjectAction::Randomize => {
                if !self.is_selected(id) {
                    self.select(Some(id));
                }
                self.picker = None;
                self.sizes_open = false;
                self.effects_open = false;
                self.scene_tool = Some(if a == ObjectAction::Replicate {
                    SceneTool::Replicate
                } else {
                    SceneTool::Randomize
                });
            }
            ObjectAction::Rename => self.renaming = Some((RenameOf::Object(id), o.name.clone())),
            ObjectAction::Hide => {
                let show = !o.visible;
                self.edit(|s| {
                    for i in &ids {
                        if let Some(o) = s.get_mut(*i) {
                            o.visible = show;
                        }
                    }
                });
            }
            ObjectAction::EditMaterial => {
                let shape = o.kind.is_body();
                self.lead(id);
                if !matches!(self.tool, Some(Tool::Select | Tool::Turn | Tool::Size)) {
                    self.set_tool(Some(Tool::Select));
                }
                self.tool_open = true;
                self.picker = None;
                self.material_open = shape;
                self.material_sub = None;
                self.material_for = MaterialFor::Object;
            }
            ObjectAction::Export => {
                if exports(&o.kind) {
                    let name = format!("{}.glb", safe_file_name(&o.name));
                    self.out.push(Effect::PickExport {
                        name,
                        only: Some(id),
                    });
                }
            }
            ObjectAction::Delete => {
                self.edit(|s| {
                    let ups: Vec<u64> = ids.iter().filter_map(|i| s.get(*i)?.parent).collect();
                    for i in &ids {
                        s.remove(*i);
                    }
                    scene_tools::drop_empty_groups(s, ups);
                });
                self.prune_selection();
            }
        }
    }

    /// Change the material the material pill edits, as one undo step.
    fn edit_material(&mut self, f: impl FnOnce(&mut Material)) {
        let (Some(id), which) = (self.selected, self.material_for) else {
            return;
        };
        self.edit(|s| {
            if let Some(m) = s.get_mut(id).and_then(|o| terrain_edit::band_mut(o, which)) {
                f(m);
            }
        });
    }

    /// The Layers pill's buttons and chips, each one undo step.
    fn layer_control(&mut self, c: Control) {
        // A layer's wheel closes when its layer stops changing the color,
        // or any layer goes (the rest move up).
        let close = match c {
            Control::LayerRemove(_) => matches!(self.picker, Some(ColourFor::Layer(_))),
            Control::LayerDrive(i, d) => {
                d != Drive::Colour && self.picker == Some(ColourFor::Layer(i))
            }
            _ => false,
        };
        if close {
            self.picker = None;
        }
        match c {
            Control::LayerAdd => self.edit_material(|m| {
                if m.layers.len() < MAX_LAYERS {
                    m.layers.push(Layer {
                        pattern: Pattern::Noise,
                        drives: Drive::Colour,
                        amount: 1.0,
                        scale: 1.0,
                        colour: m.colour2,
                    });
                }
            }),
            Control::LayerRemove(i) => self.edit_material(|m| {
                if i < m.layers.len() {
                    m.layers.remove(i);
                }
            }),
            Control::LayerPattern(i, p) => self.edit_material(|m| {
                if let Some(l) = m.layers.get_mut(i) {
                    l.pattern = p;
                }
            }),
            Control::LayerDrive(i, d) => self.edit_material(|m| {
                if let Some(l) = m.layers.get_mut(i) {
                    l.drives = d;
                }
            }),
            _ => {}
        }
    }

    /// Change the selected light with `f`, as one undo step.
    fn edit_lamp(&mut self, f: impl FnOnce(&mut Lamp)) {
        let Some(id) = self.selected else { return };
        self.edit(|s| {
            if let Some(ObjectKind::Light(l)) = s.get_mut(id).map(|o| &mut o.kind) {
                f(l);
            }
        });
    }

    /// The material the material pill edits (see [`MaterialFor`]).
    pub fn edited_material(&self) -> Option<&Material> {
        terrain_edit::band(self.selected_object()?, self.material_for)
    }

    /// The material the pill edits can fill its object with a volume
    /// (R67): a closed shape's, a cloud plane's (its cloud), or a
    /// terrain's Flats (its own material is its Flats too). Only then is
    /// Volume… offered.
    pub fn volume_editable(&self) -> bool {
        let Some(o) = self.selected_object() else {
            return false;
        };
        match o.kind {
            ObjectKind::Terrain(_) => {
                matches!(self.material_for, MaterialFor::Object | MaterialFor::Flats)
            }
            // A volume fills the whole tree, from its bark's material.
            ObjectKind::Tree(_) => self.material_for != MaterialFor::Leaves,
            ref k => k.uses_volume(),
        }
    }

    /// The selected object is all volume, with no surface for a picture
    /// or layers: a cloud plane, or what its material's volume fills.
    fn surfaceless(&self) -> bool {
        let Some(o) = self.selected_object() else {
            return false;
        };
        matches!(o.kind, ObjectKind::Shape(Shape::CloudPlane))
            || (self.volume_editable()
                && self.edited_material().is_some_and(|m| m.volume.is_some()))
    }

    /// Picture… is offered (M2): the material has a surface to show it on,
    /// and isn't a Picture object's (that shows its own picture).
    pub fn picture_editable(&self) -> bool {
        self.layers_editable()
            && !matches!(
                self.selected_object().map(|o| &o.kind),
                Some(ObjectKind::Picture(_))
            )
    }

    /// Layers… is offered (M2): the material has a surface to layer.
    pub fn layers_editable(&self) -> bool {
        self.edited_material().is_some() && !self.surfaceless()
    }

    /// Built-in presets, then the owner's.
    fn preset_at(&self, i: usize) -> Option<Material> {
        let built = presets::builtin_presets();
        let n = built.len();
        built
            .into_iter()
            .nth(i)
            .or_else(|| self.user_presets.get(i.checked_sub(n)?).cloned())
    }

    fn finish_rename(&mut self) {
        let Some((what, name)) = self.renaming.take() else {
            return;
        };
        let name: String = name.trim().chars().take(NAME_MAX).collect();
        let name = name.trim_end().to_string();
        if name.is_empty() {
            return;
        }
        self.edit(|s| match what {
            RenameOf::Object(id) => {
                if let Some(o) = s.get_mut(id) {
                    o.name = name;
                }
            }
            RenameOf::Scene => s.name = name,
        });
    }

    /// Keep the selected shape's material as a preset under the typed name.
    fn finish_naming(&mut self) {
        let Some(name) = self.naming_preset.take() else {
            return;
        };
        let name = name.trim();
        let Some(m) = self.edited_material() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let m = Material {
            name: name.to_string(),
            ..m.clone()
        };
        match presets::save_user_preset(self.store.root(), &m) {
            Ok(()) => self.user_presets = presets::user_presets(self.store.root()),
            Err(e) => self.say(format!("That preset couldn't be kept: {e}")),
        }
    }

    /// While looking through the camera, the camera follows the view (no
    /// undo step: the gesture or run records one).
    fn camera_follows(&mut self) {
        if !self.look_through {
            return;
        }
        let cam = self.view.to_camera();
        if let Some(s) = &mut self.scene
            && s.camera != cam
        {
            s.camera = cam;
            self.dirty();
        }
    }

    /// The camera follows a one-off view change, as one undo step.
    fn camera_step(&mut self) {
        if self.look_through {
            let cam = self.view.to_camera();
            self.edit(|s| s.camera = cam);
        }
    }

    /// F: fit the selection (or, with none, every finite object) in the view.
    fn frame_selection(&mut self) {
        let Some(s) = &self.scene else { return };
        let lay = s.layout();
        let ball = |o: &crate::scene::Object| {
            let m = lay.index(o.id).map_or(Mat4::IDENTITY, |i| lay.world[i]);
            let pos = m.w_axis.truncate();
            match &o.kind {
                ObjectKind::Shape(sh) => match bound(sh) {
                    Some((c, r)) => (m.transform_point3(c), r * stretch(&m)),
                    None => (pos, PLANE_FRAME),
                },
                // The union of everything in it.
                ObjectKind::Group => match world_bounds_in(s, &lay, o.id) {
                    Some((lo, hi)) => ((lo + hi) / 2.0, (hi - lo).length() / 2.0),
                    None => (pos, 1.0),
                },
                kind => match terrain_edit::terrain_bounds(kind)
                    .or_else(|| text_edit::local_bounds(kind))
                {
                    Some((lo, hi)) => (
                        m.transform_point3((lo + hi) / 2.0),
                        (hi - lo).length() / 2.0 * stretch(&m),
                    ),
                    None => (pos, 1.0),
                },
            }
        };
        let balls: Vec<_> = match self.selected.and_then(|id| s.get(id)) {
            Some(o) => vec![ball(o)],
            // A group's things count one by one.
            None => s
                .objects
                .iter()
                .enumerate()
                .filter(|(i, o)| {
                    lay.shown[*i]
                        && o.kind != ObjectKind::Group
                        && !matches!(o.kind, ObjectKind::Shape(s) if is_plane(s))
                })
                .map(|(_, o)| ball(o))
                .collect(),
        };
        if balls.is_empty() {
            return;
        }
        let c = balls.iter().map(|b| b.0).sum::<Vec3>() / balls.len() as f32;
        let r = balls
            .iter()
            .map(|b| (b.0 - c).length() + b.1)
            .fold(0.0, f32::max);
        self.view.frame(c, r, self.win);
        self.camera_step();
    }

    // ---- Colours ----------------------------------------------------------

    fn linear_of(&self, which: ColourFor) -> Option<Rgb> {
        let s = self.scene.as_ref()?;
        let o = || self.selected_object();
        Some(match which {
            ColourFor::Surface => self.edited_material()?.colour,
            ColourFor::Surface2 => self.edited_material()?.colour2,
            ColourFor::SkyTop => s.sky.top,
            ColourFor::SkyHorizon => s.sky.horizon,
            ColourFor::Sun => s.sky.sun_colour,
            ColourFor::Haze => s.sky.haze_colour,
            ColourFor::Fog => s.sky.fog_colour,
            ColourFor::Clouds => s.sky.cloud_colour,
            ColourFor::Light => match &o()?.kind {
                ObjectKind::Light(l) => l.colour,
                _ => return None,
            },
            ColourFor::Layer(i) if self.layers_editable() => {
                self.edited_material()?.layers.get(i)?.colour
            }
            ColourFor::Layer(_) => return None,
            ColourFor::Volume => self.edited_material()?.volume.as_ref()?.colour,
        })
    }

    /// Colour `which` as 8-bit sRGB; `None` when there's nothing to colour.
    pub fn colour_of(&self, which: ColourFor) -> Option<[u8; 3]> {
        self.linear_of(which).map(colour::to_srgb8)
    }

    /// The wheel's hue, saturation and value for `which`: what this
    /// picker last set while the colour still matches it (so its hue
    /// survives black), else read from the colour.
    pub fn hsv_of(&self, which: ColourFor) -> Option<[f32; 3]> {
        let rgb = self.colour_of(which)?;
        Some(match self.hsv.get(&which) {
            Some(h) if colour::hsv_to_rgb(*h) == rgb => *h,
            _ => colour::rgb_to_hsv(rgb),
        })
    }

    /// Set colour `which` (no undo step: the press records one).
    fn put_colour(&mut self, which: ColourFor, hsv: [f32; 3]) {
        self.hsv.insert(which, hsv);
        let c = colour::from_srgb8(colour::hsv_to_rgb(hsv));
        let (sel, band) = (self.selected, self.material_for);
        let Some(s) = &mut self.scene else { return };
        let slot = match which {
            ColourFor::SkyTop => Some(&mut s.sky.top),
            ColourFor::SkyHorizon => Some(&mut s.sky.horizon),
            ColourFor::Sun => Some(&mut s.sky.sun_colour),
            ColourFor::Haze => Some(&mut s.sky.haze_colour),
            ColourFor::Fog => Some(&mut s.sky.fog_colour),
            ColourFor::Clouds => Some(&mut s.sky.cloud_colour),
            ColourFor::Surface
            | ColourFor::Surface2
            | ColourFor::Light
            | ColourFor::Layer(_)
            | ColourFor::Volume => sel.and_then(|id| s.get_mut(id)).and_then(|o| match which {
                ColourFor::Light => match &mut o.kind {
                    ObjectKind::Light(l) => Some(&mut l.colour),
                    _ => None,
                },
                ColourFor::Surface => terrain_edit::band_mut(o, band).map(|m| &mut m.colour),
                ColourFor::Layer(i) => terrain_edit::band_mut(o, band)
                    .and_then(|m| m.layers.get_mut(i))
                    .map(|l| &mut l.colour),
                ColourFor::Volume => terrain_edit::band_mut(o, band)
                    .and_then(|m| m.volume.as_mut())
                    .map(|v| &mut v.colour),
                _ => terrain_edit::band_mut(o, band).map(|m| &mut m.colour2),
            }),
        };
        if let Some(slot) = slot
            && *slot != c
        {
            *slot = c;
            self.dirty();
        }
    }

    /// Set colour `which` from the wheel centred at `c`, pressed at `at`.
    fn pick_wheel(&mut self, which: ColourFor, c: (f32, f32), at: (f32, f32)) {
        let Some(mut hsv) = self.hsv_of(which) else {
            return;
        };
        let (h, s) = colour::wheel_at(((at.0 - c.0) / WHEEL_R, (at.1 - c.1) / WHEEL_R));
        // From black, a hue would stay black: go to full brightness.
        if hsv[2] < 0.1 {
            hsv[2] = 1.0;
        }
        (hsv[0], hsv[1]) = (h, s);
        self.put_colour(which, hsv);
    }

    /// Set colour `which`'s brightness from the strip at `x0`, `w` wide.
    fn pick_shade(&mut self, which: ColourFor, x0: f32, w: f32, at: (f32, f32)) {
        let Some(mut hsv) = self.hsv_of(which) else {
            return;
        };
        hsv[2] = ((at.0 - x0) / w.max(1.0)).clamp(0.0, 1.0);
        self.put_colour(which, hsv);
    }

    /// Put the sun where the dome at `c` (radius `r`) was pressed.
    fn set_sun(&mut self, c: (f32, f32), r: f32, at: (f32, f32)) {
        let (az, el) = dome_angles(c, r, at);
        if let Some(s) = &mut self.scene
            && ((s.sky.sun_azimuth, s.sky.sun_elevation) != (az, el) || s.sky.time.is_some())
        {
            // The sun placed by hand: no longer a time of day.
            (s.sky.sun_azimuth, s.sky.sun_elevation) = (az, el);
            s.sky.time = None;
            self.dirty();
        }
    }

    // ---- Pills ------------------------------------------------------------

    fn scene_action(&mut self, a: SceneAction) {
        self.menu = None;
        let Some(scene) = &self.scene else {
            if a == SceneAction::New {
                self.new_scene_here();
            }
            return;
        };
        match a {
            SceneAction::Gallery => {
                self.stop_render();
                self.end_gestures();
                self.out.push(Effect::ToGallery);
            }
            SceneAction::New => self.out.push(Effect::Spawn(vec!["--new".into()])),
            SceneAction::Rename => {
                self.picker = None;
                self.renaming = Some((RenameOf::Scene, scene.name.clone()));
            }
            SceneAction::Render => self.start_render(),
            SceneAction::RenderSize => {
                self.picker = None;
                self.effects_open = false;
                self.sizes_open = true;
            }
            SceneAction::Effects => {
                self.picker = None;
                self.sizes_open = false;
                self.effects_open = true;
            }
            SceneAction::SavePng => {
                if self.render.latest.is_some() {
                    let name = format!("{}.png", safe_file_name(&scene.name));
                    self.out.push(Effect::PickSave { name });
                } else {
                    self.say("Render the scene first, then save it as a PNG.");
                }
            }
            SceneAction::ExportModel => {
                let name = format!("{}.glb", safe_file_name(&scene.name));
                self.out.push(Effect::PickExport { name, only: None });
            }
            SceneAction::Undo => self.undo(),
            SceneAction::Redo => self.redo(),
        }
    }

    fn click_control(&mut self, c: Control) {
        match c {
            Control::LookThrough => {
                self.look_through = !self.look_through;
                if let (true, Some(s)) = (self.look_through, &self.scene) {
                    self.view = View::from_camera(&s.camera);
                }
            }
            Control::CameraFromView => {
                let cam = self.view.to_camera();
                self.edit(|s| s.camera = cam);
            }
            Control::QuickView(q) => {
                self.view.quick(q);
                self.camera_step();
            }
            Control::Pattern(p) => self.edit_material(|m| m.pattern = p),
            Control::Sub(sub) => {
                let shown = match sub {
                    MaterialSub::Picture => self.picture_editable(),
                    MaterialSub::Layers => self.layers_editable(),
                    MaterialSub::Volume => self.volume_editable(),
                };
                if self.edited_material().is_some() && shown {
                    self.material_sub = Some(sub);
                    self.picker = None;
                }
            }
            Control::TexturePick => {
                if self.picture_editable() {
                    self.out.push(Effect::PickOpen(OpenFor::Texture));
                }
            }
            Control::TextureRemove if self.picture_editable() => {
                self.edit_material(|m| m.texture = None)
            }
            Control::Volume if self.volume_editable() => {
                // Off takes the volume, and its wheel, away; on starts a
                // smoke of the material's colour.
                if self.picker == Some(ColourFor::Volume) {
                    self.picker = None;
                }
                self.edit_material(|m| {
                    m.volume = match m.volume {
                        Some(_) => None,
                        None => Some(Volume {
                            density: 1.0,
                            colour: m.colour,
                            patchiness: 0.5,
                        }),
                    }
                });
            }
            Control::LayerAdd
            | Control::LayerRemove(_)
            | Control::LayerPattern(..)
            | Control::LayerDrive(..)
                if self.layers_editable() =>
            {
                self.layer_control(c)
            }
            Control::TextureMapping(mapping) if self.picture_editable() => {
                self.edit_material(|m| {
                    if let Some(t) = &mut m.texture {
                        t.mapping = mapping;
                    }
                })
            }
            Control::Combine(c) => {
                if let Some(id) = self.selected
                    && let Some(s) = self.scene.as_ref()
                    && csg::combinable(s, id)
                {
                    // A fused set of blobs is one member, with its first
                    // blob's Combine (R79): any blob sets it for all.
                    let lay = s.layout();
                    let ids: Vec<u64> = lay
                        .index(id)
                        .and_then(|i| {
                            blob::sets(s, &lay, |i| lay.shown[i])
                                .into_iter()
                                .find(|set| set.members.contains(&i))
                        })
                        .map_or(vec![id], |set| {
                            set.members.iter().map(|&i| s.objects[i].id).collect()
                        });
                    self.edit(|s| {
                        for id in &ids {
                            if let Some(o) = s.get_mut(*id) {
                                o.combine = c;
                            }
                        }
                    });
                }
            }
            Control::Gel(p) => self.edit_lamp(|l| {
                l.gel = (p != Pattern::None).then(|| Gel {
                    pattern: p,
                    scale: l.gel.as_ref().map_or(GEL_SCALE, |g| g.scale),
                })
            }),
            Control::Preset(i) => {
                if let Some(p) = self.preset_at(i) {
                    self.edit_material(|m| *m = p);
                }
            }
            Control::SavePreset => {
                if self.colour_of(ColourFor::Surface).is_some() {
                    self.naming_preset = Some(String::new());
                }
            }
            Control::Colour(w) => {
                if self.picker == Some(w) {
                    self.picker = None;
                } else if self.colour_of(w).is_some() {
                    self.picker = Some(w);
                }
            }
            Control::Quality(q) => self.edit(|s| s.quality = q),
            Control::SoftShadows => self.edit(|s| s.effects.soft_shadows ^= true),
            Control::BlurredReflections => self.edit(|s| s.effects.blurred_reflections ^= true),
            Control::DepthBlur => self.edit(|s| s.effects.depth_blur ^= true),
            Control::SkyLight => self.edit(|s| s.effects.sky_light ^= true),
            Control::Moon => self.edit(|s| s.sky.moon ^= true),
            Control::Stars => self.edit(|s| s.sky.stars ^= true),
            Control::Rainbow => self.edit(|s| s.sky.rainbow ^= true),
            Control::Clouds3d => self.edit(|s| s.sky.clouds3d ^= true),
            Control::SizePreset(i) => {
                if let Some(&size) = RENDER_SIZES.get(i) {
                    self.edit(|s| s.render_size = size);
                }
            }
            Control::RenderGo => self.start_render(),
            Control::RenderStop => self.stop_render(),
            Control::RenderSave => self.scene_action(SceneAction::SavePng),
            Control::RenderBack => self.leave_render(),
            Control::TextEdit
            | Control::Font
            | Control::Bold
            | Control::Italic
            | Control::BevelStyle(..)
            | Control::Align(_) => self.text_control(c),
            Control::TerrainBrush(_)
            | Control::TerrainStyle(_)
            | Control::MakeNew
            | Control::WaterErode
            | Control::ThermalErode
            | Control::TerrainRes(_)
            | Control::Lattice(_)
            | Control::ImportHeightmap
            | Control::Look(_) => self.terrain_control(c),
            Control::NewRock => self.new_rock(),
            Control::NewTree => self.new_tree(),
            Control::TreeKind(k) => self.edit_tree(|t| t.kind = k),
            Control::MakeCopies | Control::Scatter | Control::AlignTo(..) => {
                self.scene_tool_control(c)
            }
            _ => {}
        }
    }

    /// Scrolling a colour chip turns its hue (no undo step).
    fn turn_hue(&mut self, which: ColourFor, steps: f32) {
        if let Some(mut hsv) = self.hsv_of(which) {
            hsv[0] = (hsv[0] + steps * HUE_STEP).rem_euclid(1.0);
            self.put_colour(which, hsv);
        }
    }

    // ---- Input --------------------------------------------------------------

    /// Handle `input`; `on` is the bead, pill or menu item under the
    /// pointer (None: the 3D view or empty space).
    pub fn on(&mut self, input: Input, on: Option<Target>) -> Vec<Effect> {
        self.sync_view();
        match input {
            Input::Resize(w) => self.win = w,
            Input::Move { at } => {
                self.pointer = at;
                self.hover = on;
                self.drag(at);
            }
            Input::Down { at, button, mods } => self.press(at, button, mods, on),
            Input::Up { at, .. } => {
                self.pointer = at;
                self.release(on);
            }
            Input::Scroll {
                at,
                delta,
                pixels,
                mods,
            } => self.scroll(at, delta, pixels, mods, on),
            Input::Key { key, mods, down } => self.key(key, mods, down),
            Input::Text(s) => self.typed(&s),
        }
        self.sync_view();
        std::mem::take(&mut self.out)
    }

    /// Keep the view's look-through framing in step with the render size
    /// (see `View::through`). Called around every input and before drawing.
    pub fn sync_view(&mut self) {
        self.view.through = match (&self.scene, self.look_through) {
            (Some(s), true) => Some(s.render_size.0.max(1) as f32 / s.render_size.1.max(1) as f32),
            _ => None,
        };
    }

    fn typed(&mut self, s: &str) {
        let text = s.chars().filter(|c| !c.is_control());
        if let Some((_, digits)) = &mut self.entering {
            digits.extend(text.filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-'));
        } else if let Some(fs) = &mut self.font_search {
            fs.query.extend(text);
            fs.first = 0;
        } else if let Some((_, name)) = &mut self.renaming {
            name.extend(text);
        } else if let Some(name) = &mut self.naming_preset {
            name.extend(text);
        } else if self.typing.is_some() {
            self.type_text(&text.collect::<String>());
        }
    }

    fn key(&mut self, key: Key, mods: Mods, down: bool) {
        if !down {
            return;
        }
        self.run = None;
        // Esc mid-stroke drops it: the heights stay as they were.
        if key == Key::Escape && self.cancel_stroke() {
            return;
        }
        // Writing takes the keys first.
        let writing = if let Some((_, t)) = &mut self.entering {
            Some(t)
        } else if let Some((_, t)) = &mut self.renaming {
            Some(t)
        } else {
            self.naming_preset.as_mut()
        };
        if let Some(text) = writing {
            match key {
                Key::Backspace | Key::Delete => {
                    text.pop();
                }
                Key::Enter => {
                    self.finish_entering();
                    self.finish_rename();
                    self.finish_naming();
                }
                Key::Escape => {
                    self.entering = None;
                    self.renaming = None;
                    self.naming_preset = None;
                }
                _ => {}
            }
            return;
        }
        if self.font_search.is_some() {
            return self.font_key(&key);
        }
        if self.typing.is_some() {
            return self.typing_key(&key, mods);
        }
        // Mid-drag, keys wait: the drag holds on to its object. While the
        // render shows, the scene is out of sight: only Esc and Ctrl+R act.
        if let Some(cmd) = shortcut(&key, mods)
            && !self.busy()
            && (!self.render.showing || matches!(cmd, Command::Escape | Command::Render))
        {
            self.command(cmd);
        }
    }

    fn command(&mut self, cmd: Command) {
        match cmd {
            Command::Tool(t) => self.set_tool(Some(t)),
            Command::Delete | Command::Duplicate => {
                if let Some(id) = self.selected {
                    let a = if cmd == Command::Delete {
                        ObjectAction::Delete
                    } else {
                        ObjectAction::Duplicate
                    };
                    self.object_action(id, a);
                }
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::Render => self.start_render(),
            Command::Frame => self.frame_selection(),
            Command::Escape => self.escape(),
            Command::Group => self.group_selection(),
            Command::Ungroup => self.ungroup_all(&self.roots()),
        }
    }

    /// Esc: closes a pill, else stops a running render, else leaves the
    /// render view, else puts the tool down.
    fn escape(&mut self) {
        let material = self.material_open && self.tool_open;
        // A pill opened from the material pill goes back to it.
        if material && self.material_sub.is_some() && self.menu.is_none() && self.picker.is_none() {
            self.material_sub = None;
            return;
        }
        let pill = self.sizes_open || self.effects_open || self.scene_tool.is_some();
        if self.menu.is_some() || self.picker.is_some() || pill || material {
            self.menu = None;
            self.picker = None;
            self.sizes_open = false;
            self.effects_open = false;
            self.scene_tool = None;
            self.material_open = false;
            self.material_sub = None;
        } else if self.render.running {
            self.stop_render();
        } else if self.render.showing {
            self.leave_render();
        } else {
            self.set_tool(None);
        }
    }

    fn scroll(
        &mut self,
        at: (f32, f32),
        delta: (f32, f32),
        pixels: bool,
        mods: Mods,
        on: Option<Target>,
    ) {
        if matches!(on, Some(Target::FontPick(_) | Target::FontSearch)) {
            let notch = if pixels { delta.1 / 20.0 } else { delta.1 };
            if notch != 0.0 {
                self.scroll_fonts(if notch > 0.0 { -1 } else { 1 });
            }
            return;
        }
        // A scroll that changes the scene comes after the typing's step.
        if matches!(on, Some(Target::Control(_))) || self.look_through {
            self.finish_typing();
        }
        if let Some(Target::Control(c)) = on {
            let notch = if pixels { delta.1 / 20.0 } else { delta.1 };
            if notch == 0.0 {
                return;
            }
            let steps = notch.signum() * if mods.shift { 10.0 } else { 1.0 };
            self.edit_run(Run::Number(c), |e| match c {
                Control::Colour(w) => e.turn_hue(w, steps),
                _ => e.nudge(c, steps),
            });
            return;
        }
        if on.is_some() || self.scene.is_none() {
            return;
        }
        self.edit_run(Run::Camera, |e| {
            if mods.ctrl || !pixels {
                // Ctrl+scroll, or a mouse wheel: zoom toward the pointer.
                let k = if pixels {
                    (-delta.1 / 200.0).exp()
                } else {
                    ZOOM_NOTCH.powf(delta.1)
                };
                e.view.zoom_at(k, at, e.win);
            } else if mods.shift {
                e.view.pan(delta, e.win);
            } else {
                e.view.orbit(delta.0 * ORBIT_PX, -delta.1 * ORBIT_PX);
            }
            e.camera_follows();
        });
    }

    fn press(&mut self, at: (f32, f32), button: Button, mods: Mods, on: Option<Target>) {
        self.pointer = at;
        self.run = None;
        // Another button mid-stroke: the stroke is kept before it pans,
        // orbits or clicks.
        self.end_stroke();
        if on != Some(Target::Backing) {
            self.finish_rename();
            self.finish_naming();
        }
        if !matches!(
            on,
            Some(Target::Backing | Target::Control(Control::TextEdit))
        ) {
            self.finish_typing();
        }
        let fonts_open = self.font_search.is_some();
        if !matches!(
            on,
            Some(
                Target::Backing
                    | Target::FontSearch
                    | Target::FontPick(_)
                    | Target::Control(Control::Font)
            )
        ) {
            self.font_search = None;
        }
        if let Some((c, _)) = &self.entering
            && on != Some(Target::Control(*c))
        {
            self.finish_entering();
        }
        if button == Button::Middle {
            self.gesture = Gesture::Pan {
                last: at,
                before: self.camera_before(),
            };
            return;
        }
        if let Some(t) = on {
            return self.press_target(t, at, button, mods);
        }
        // On the view: first it closes what's open.
        let pill = self.sizes_open || self.effects_open || self.scene_tool.is_some();
        if self.menu.is_some() || self.picker.is_some() || pill || fonts_open {
            self.menu = None;
            self.picker = None;
            self.sizes_open = false;
            self.effects_open = false;
            self.scene_tool = None;
            return;
        }
        if self.render.showing {
            self.leave_render();
            return;
        }
        if self.scene.is_none() {
            return;
        }
        let orbit = Gesture::Orbit {
            last: at,
            before: self.camera_before(),
        };
        match (button, self.tool) {
            (Button::Secondary, _) | (Button::Primary, None | Some(Tool::Camera)) => {
                self.gesture = orbit;
                return;
            }
            // Shift+click toggles here too, as everywhere.
            (Button::Primary, Some(Tool::Terrain)) if !mods.shift => {
                if !self.press_terrain(at) {
                    self.gesture = orbit;
                }
                return;
            }
            (Button::Primary, _) => {}
            _ => return,
        }
        // Gizmo handles come before picking (not for Shift+click).
        if !mods.shift
            && let (Some(mode), Some(o)) = (self.gizmo_mode(), self.selected_object())
            && let Some(handle) =
                gizmo::hit(mode, &o.at, &self.frame_of(o.id), &self.view, self.win, at)
        {
            // The rest of the selection moves with it (a click on its body
            // without a drag selects it alone: see `release`).
            self.gesture = self.object_drag(o.id, mode, handle, at);
            return;
        }
        // A click takes the whole group; Alt+click the thing itself.
        let hit = self.pick(at);
        let hit = match (hit, &self.scene) {
            (Some(id), Some(s)) if !mods.alt => Some(s.top_level(id)),
            _ => hit,
        };
        // Shift+click adds it to the selection, or takes it out.
        if mods.shift {
            if let Some(id) = hit {
                self.toggle(id);
            }
            return;
        }
        // With Select, a press on something drags it: on a selected thing,
        // the whole selection (it leads); else it alone.
        let drags = self.tool == Some(Tool::Select)
            && hit
                .and_then(|id| self.scene.as_ref()?.get(id))
                .is_some_and(|o| !matches!(o.kind, ObjectKind::Shape(s) if is_plane(s)));
        match hit {
            Some(id) if drags && self.is_selected(id) => self.lead(id),
            _ => self.select(hit),
        }
        if drags && let Some(id) = hit {
            self.gesture = self.object_drag(id, gizmo::Mode::Move, gizmo::Handle::Body, at);
        }
    }

    fn object_drag(
        &self,
        id: u64,
        mode: gizmo::Mode,
        handle: gizmo::Handle,
        from: (f32, f32),
    ) -> Gesture {
        let (Some(s), Some(o)) = (&self.scene, self.scene.as_ref().and_then(|s| s.get(id))) else {
            return Gesture::None;
        };
        // A move takes the other selected things along (not one the
        // dragged thing is inside: that moves it already).
        let others = if mode == gizmo::Mode::Move {
            let up = s.ancestry(id);
            self.roots()
                .into_iter()
                .filter(|r| !up.contains(r))
                .filter_map(|r| Some((r, s.get(r)?.at.clone())))
                .collect()
        } else {
            Vec::new()
        };
        Gesture::Object {
            id,
            mode,
            handle,
            start: o.at.clone(),
            others,
            from,
            before: s.clone(),
        }
    }

    /// What navigation may change: the camera, while looking through it.
    fn camera_before(&self) -> Option<Scene> {
        self.look_through.then(|| self.scene.clone()).flatten()
    }

    fn press_target(&mut self, t: Target, at: (f32, f32), button: Button, mods: Mods) {
        let before = self.scene.clone();
        match t {
            Target::Tool(tool) => {
                // The chosen tool's bead again: its pill closes (or reopens).
                if self.tool == Some(tool) && self.menu.is_none() {
                    self.tool_open = !self.tool_open;
                    self.picker = None;
                } else {
                    self.set_tool(Some(tool));
                }
            }
            Target::SceneBead => {
                self.menu = if self.menu == Some(t) { None } else { Some(t) };
            }
            Target::SceneMenu(a) => self.scene_action(a),
            Target::Object(id) => {
                if button == Button::Secondary {
                    self.menu = if self.menu == Some(t) { None } else { Some(t) };
                } else {
                    self.menu = None;
                    if mods.shift {
                        self.toggle(id);
                    } else {
                        self.select(Some(id));
                    }
                    self.gesture = Gesture::Bead { id, from: at };
                }
            }
            Target::ObjectMenu(id, a) => self.object_action(id, a),
            Target::Add(item) => self.add(item),
            Target::Control(c) => {
                if self.number(c).is_some() {
                    self.gesture = Gesture::Number {
                        control: c,
                        last_x: at.0,
                        moved: false,
                        before,
                    };
                } else {
                    self.click_control(c);
                }
            }
            Target::Wheel(which, x, y) => {
                let centre = (x as f32, y as f32);
                self.pick_wheel(which, centre, at);
                self.gesture = Gesture::Wheel {
                    which,
                    centre,
                    before,
                };
            }
            Target::Shade(which, x0, w) => {
                let (x0, w) = (x0 as f32, w as f32);
                self.pick_shade(which, x0, w, at);
                self.gesture = Gesture::Shade {
                    which,
                    x0,
                    w,
                    before,
                };
            }
            Target::SunDome(x, y, r) => {
                let (c, r) = ((x as f32, y as f32), r as f32);
                self.set_sun(c, r, at);
                self.gesture = Gesture::Dome { c, r, before };
            }
            Target::Start(StartAction::New) => self.scene_action(SceneAction::New),
            Target::Recent(n) => {
                // Only scenes the gallery listed (whole, and not newer).
                if let Some(r) = self.recent.get(n).cloned()
                    && let Err(e) = self.open_kept(r.id)
                {
                    self.say(format!("That scene couldn't be opened: {e}"));
                }
            }
            Target::Forget(n) => {
                if let Some(r) = self.recent.get(n).cloned() {
                    self.store.forget(&r.id);
                    self.recent = self.store.recent();
                }
            }
            Target::FontPick(i) => self.pick_font(i),
            Target::FontSearch | Target::Backing => {}
        }
    }

    fn drag(&mut self, at: (f32, f32)) {
        let win = self.win;
        match &mut self.gesture {
            Gesture::None | Gesture::Bead { .. } => {}
            Gesture::Orbit { last, .. } => {
                let d = (at.0 - last.0, at.1 - last.1);
                *last = at;
                self.view.orbit(d.0 * ORBIT_PX, -d.1 * ORBIT_PX);
                self.camera_follows();
            }
            Gesture::Pan { last, .. } => {
                let d = (at.0 - last.0, at.1 - last.1);
                *last = at;
                self.view.pan(d, win);
                self.camera_follows();
            }
            Gesture::Object {
                id,
                mode,
                handle,
                start,
                others,
                from,
                ..
            } => {
                let id = *id;
                let Some(s) = self.scene.as_mut() else { return };
                let frame = s.parent_matrix(id);
                let t = gizmo::drag(*mode, *handle, start, &frame, &self.view, win, *from, at);
                // The others move by the same amount in the world.
                let world = frame.transform_vector3(t.pos - start.pos);
                let mut changed = false;
                for (r, began) in others.iter() {
                    let pos = began.pos + s.parent_matrix(*r).inverse().transform_vector3(world);
                    if let Some(o) = s.get_mut(*r)
                        && o.at.pos != pos
                    {
                        o.at.pos = pos;
                        changed = true;
                    }
                }
                if let Some(o) = s.get_mut(id)
                    && o.at != t
                {
                    o.at = t;
                    changed = true;
                }
                if changed {
                    self.dirty();
                }
            }
            Gesture::Number {
                control,
                last_x,
                moved,
                ..
            } => {
                let d = at.0 - *last_x;
                if d.abs() >= NUMBER_PX {
                    let c = *control;
                    *last_x = at.0;
                    *moved = true;
                    match c {
                        Control::Colour(w) => self.turn_hue(w, (d / NUMBER_PX).round()),
                        _ => self.nudge(c, (d / NUMBER_PX).round()),
                    }
                }
            }
            Gesture::Wheel { which, centre, .. } => {
                let (which, centre) = (*which, *centre);
                self.pick_wheel(which, centre, at);
            }
            Gesture::Shade { which, x0, w, .. } => {
                let (which, x0, w) = (*which, *x0, *w);
                self.pick_shade(which, x0, w, at);
            }
            Gesture::Dome { c, r, .. } => {
                let (c, r) = (*c, *r);
                self.set_sun(c, r, at);
            }
            Gesture::Stroke(_) => self.drag_stroke(at),
        }
    }

    /// The pointer let go, over `on`.
    fn release(&mut self, on: Option<Target>) {
        match std::mem::replace(&mut self.gesture, Gesture::None) {
            // Dropped on another bead: the two grouped, as Ctrl+G would.
            Gesture::Bead { id, .. } => {
                if let Some(Target::Object(onto)) = on
                    && onto != id
                {
                    self.select_all(&[id, onto]);
                    self.group_selection();
                }
            }
            // A number clicked (not dragged): type an exact value in.
            Gesture::Number {
                control,
                moved: false,
                ..
            } => self.entering = Some((control, String::new())),
            Gesture::Object {
                before,
                handle,
                from,
                ..
            } => {
                self.commit(before);
                // A click on a selected thing (no drag) selects it alone.
                if handle == gizmo::Handle::Body && self.pointer == from {
                    self.also.clear();
                }
            }
            Gesture::Stroke(st) => self.keep_stroke(st),
            Gesture::Orbit {
                before: Some(b), ..
            }
            | Gesture::Pan {
                before: Some(b), ..
            }
            | Gesture::Number {
                before: Some(b), ..
            }
            | Gesture::Wheel {
                before: Some(b), ..
            }
            | Gesture::Shade {
                before: Some(b), ..
            }
            | Gesture::Dome {
                before: Some(b), ..
            } => self.commit(b),
            _ => {}
        }
    }

    /// The object bead being dragged (to drop onto another, to group),
    /// and where the press was.
    pub fn bead_drag(&self) -> Option<(u64, (f32, f32))> {
        match self.gesture {
            Gesture::Bead { id, from } => Some((id, from)),
            _ => None,
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.gesture, Gesture::None)
    }

    /// A drag in the view is under way (pills step aside).
    pub fn hides_pills(&self) -> bool {
        matches!(
            self.gesture,
            Gesture::Orbit { .. }
                | Gesture::Pan { .. }
                | Gesture::Object { .. }
                | Gesture::Stroke(_)
        )
    }
}

#[cfg(test)]
mod tests;
