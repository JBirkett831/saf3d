//! The pills: what each tool shows beside its bead, the render size pill,
//! and the material pill.

use crate::{
    editor::{
        AddItem, ColourFor, Control, Edge, Editor, FONT_ROWS, MaterialFor, MaterialSub,
        ObjectAction, RENDER_SIZES, SceneTool, Side, Target, Tool, colour,
        terrain_edit::{RESOLUTIONS, band},
        text_edit::{font_name, solid},
    },
    scene::{
        Align, BEVEL_STYLES, BevelStyle, Brush, Combine, Drive, Lamp, LampShape, MAX_LAYERS,
        Mapping, Material, Object, ObjectKind, Pattern, Quality, Shape, Style, TerrainSpec,
        TextSpec, TreeKind, TreeSpec, presets,
    },
    trace::csg,
    ui::{
        balls::{PREVIEW_KEY, ball_key},
        build::{B, PAD, Place, ROW, Row, button, num, toggle},
        layout::pill_at,
        scene::{Area, Item},
    },
    view::Quick,
};

/// The patterns, in pill order.
pub const PATTERNS: [(Pattern, &str); 10] = [
    (Pattern::None, "None"),
    (Pattern::Checker, "Checker"),
    (Pattern::Marble, "Marble"),
    (Pattern::Wood, "Wood"),
    (Pattern::Stone, "Stone"),
    (Pattern::Noise, "Noise"),
    (Pattern::Clouds, "Clouds"),
    (Pattern::Rust, "Rust"),
    (Pattern::Stripes, "Stripes"),
    (Pattern::Rings, "Rings"),
];

/// The Combine row's chips, in order.
const COMBINES: [(Combine, &str); 4] = [
    (Combine::Normal, "Normal"),
    (Combine::Cuts, "Cuts"),
    (Combine::Joins, "Joins"),
    (Combine::KeepsOverlap, "Keeps overlap"),
];

const QUALITIES: [(Quality, &str); 3] = [
    (Quality::Draft, "Draft"),
    (Quality::Good, "Good"),
    (Quality::Best, "Best"),
];

const BEVEL_NAMES: [&str; 4] = ["Flat", "Round", "Chisel", "Step"];

const ALIGNS: [(Align, &str); 3] = [
    (Align::Left, "Left"),
    (Align::Center, "Center"),
    (Align::Right, "Right"),
];

/// The Align row's chips: (axis, edge, name).
const ALIGN_TO: [(usize, Edge, &str); 9] = [
    (0, Edge::Min, "Left"),
    (0, Edge::Center, "Center X"),
    (0, Edge::Max, "Right"),
    (1, Edge::Min, "Bottom"),
    (1, Edge::Center, "Center Y"),
    (1, Edge::Max, "Top"),
    (2, Edge::Min, "Back"),
    (2, Edge::Center, "Center Z"),
    (2, Edge::Max, "Front"),
];

/// A light's rows after its place: Strength, Range and Color; Cone and
/// Softness (spot, square) or Width and Height (area); Shadow softness;
/// then, but for a point light, the Gel chips and (with a gel) its scale.
fn light_rows(ed: &Editor, l: &Lamp) -> Vec<Row> {
    let mut rows = vec![
        num(ed, Control::LightStrength, "Strength", ""),
        num(ed, Control::LightRange, "Range", ""),
        Row::Chip("Color".into(), ColourFor::Light),
    ];
    match l.shape {
        LampShape::Point => {}
        LampShape::Spot { .. } | LampShape::Square { .. } => {
            rows.push(num(ed, Control::LightCone, "Cone", "°"));
            rows.push(num(ed, Control::LightSoftness, "Softness", ""));
        }
        LampShape::Area { .. } => {
            rows.push(num(ed, Control::LightWidth, "Width", ""));
            rows.push(num(ed, Control::LightHeight, "Height", ""));
        }
    }
    // An area light is always soft (R55).
    if !matches!(l.shape, LampShape::Area { .. }) {
        rows.push(num(ed, Control::ShadowSoftness, "Shadow softness", ""));
    }
    if l.shape != LampShape::Point {
        let now = l.gel.as_ref().map_or(Pattern::None, |g| g.pattern);
        rows.push(Row::ChipLines(
            "Gel",
            PATTERNS
                .iter()
                .map(|(p, name)| {
                    (
                        name.to_string(),
                        Target::Control(Control::Gel(*p)),
                        *p == now,
                    )
                })
                .collect(),
            CHIPS_PER_LINE,
        ));
        if l.gel.is_some() {
            rows.push(num(ed, Control::GelScale, "Gel scale", ""));
        }
    }
    rows
}

/// A number row: its control, name and unit.
type NumRow = (Control, &'static str, &'static str);

/// Characters of a text shown in its row.
const TEXT_SHOWN: usize = 24;

/// The text row: the first line (with "…" if there's more), or while
/// typing the end of what's typed, with a cursor.
fn text_row(ed: &Editor, t: &TextSpec) -> Row {
    let target = Target::Control(Control::TextEdit);
    if let Some(typed) = &ed.typing {
        let last = typed.rsplit('\n').next().unwrap_or("");
        let n = last.chars().count();
        let tail: String = last.chars().skip(n.saturating_sub(TEXT_SHOWN)).collect();
        let more = if n > TEXT_SHOWN || typed.contains('\n') {
            "…"
        } else {
            ""
        };
        return Row::Line(format!("Text  {more}{tail}|"), target, true);
    }
    let first = t.text.lines().next().unwrap_or("");
    let head: String = first.chars().take(TEXT_SHOWN).collect();
    let more = if head.len() < first.len() || t.text.contains('\n') {
        "…"
    } else {
        ""
    };
    Row::Line(format!("Text  {head}{more}"), target, false)
}

/// A row of bevel style chips for `side`.
fn bevel_row(label: &'static str, side: Side, now: BevelStyle) -> Row {
    Row::Chips(
        label,
        BEVEL_STYLES
            .iter()
            .zip(BEVEL_NAMES)
            .map(|(st, name)| {
                (
                    name.to_string(),
                    Target::Control(Control::BevelStyle(side, *st)),
                    *st == now,
                )
            })
            .collect(),
    )
}

const BRUSHES: [(Brush, &str); 5] = [
    (Brush::Raise, "Raise"),
    (Brush::Lower, "Lower"),
    (Brush::Smooth, "Smooth"),
    (Brush::Flatten, "Flatten"),
    (Brush::Roughen, "Roughen"),
];

const STYLES: [(Style, &str); 6] = [
    (Style::Hills, "Hills"),
    (Style::Mountains, "Mountains"),
    (Style::Ridges, "Ridges"),
    (Style::Dunes, "Dunes"),
    (Style::Islands, "Islands"),
    (Style::Terraces, "Terraces"),
];

/// Chips a line in the Brush and Style rows.
const CHIPS_PER_LINE: usize = 3;

/// A terrain's three Look rows: each band's swatch, opening its material.
fn look_rows(o: &Object) -> Vec<Row> {
    MaterialFor::LOOK
        .iter()
        .map(|(which, name)| {
            let rgb = band(o, *which).map_or([128; 3], |m| colour::to_srgb8(m.colour));
            Row::Swatch(
                name.to_string(),
                rgb,
                Target::Control(Control::Look(*which)),
            )
        })
        .collect()
}

/// A tree's Kind chips, in order.
const TREE_KINDS: [(TreeKind, &str); 3] = [
    (TreeKind::Leafy, "Leafy"),
    (TreeKind::Conifer, "Conifer"),
    (TreeKind::Palm, "Palm"),
];

/// A tree's rows after its place: Kind, its numbers, the Bark and Leaves
/// swatches (each opening its part's material) and New tree.
fn tree_rows(ed: &Editor, o: &Object, t: &TreeSpec) -> Vec<Row> {
    let mut rows = vec![Row::ChipLines(
        "Kind",
        TREE_KINDS
            .iter()
            .map(|(k, name)| {
                let c = Target::Control(Control::TreeKind(*k));
                (name.to_string(), c, t.kind == *k)
            })
            .collect(),
        3,
    )];
    for (c, label) in [
        (Control::TreeSeed, "Seed"),
        (Control::TreeHeight, "Height"),
        (Control::TreeTrunk, "Trunk"),
        (Control::TreeBranches, "Branches"),
        (Control::TreeLeafSize, "Leaf size"),
        (Control::TreeLeafDensity, "Leaf density"),
    ] {
        rows.push(num(ed, c, label, ""));
    }
    for (which, name) in MaterialFor::TREE {
        let rgb = band(o, which).map_or([128; 3], |m| colour::to_srgb8(m.colour));
        rows.push(Row::Swatch(
            name.to_string(),
            rgb,
            Target::Control(Control::Look(which)),
        ));
    }
    rows.push(button("New tree", Control::NewTree));
    rows
}

/// The Picture pill's mapping chips.
const MAPPINGS: [(Mapping, &str); 4] = [
    (Mapping::Flat, "Flat"),
    (Mapping::Box, "Box"),
    (Mapping::Cylinder, "Cylinder"),
    (Mapping::Sphere, "Sphere"),
];

/// A picture's name in its row, in characters.
const PICTURE_NAME_SHOWN: usize = 24;

/// The Picture pill's rows: `No picture yet` and `Choose picture…`; or
/// with a picture, its name (choosing another), `Remove`, the Mapping
/// chips and Picture scale.
fn picture_rows(ed: &Editor, m: &Material) -> Vec<Row> {
    let Some(t) = &m.texture else {
        return vec![
            Row::Line("No picture yet".into(), Target::Backing, false),
            button("Choose picture…", Control::TexturePick),
        ];
    };
    let name = if t.name.is_empty() {
        "Picture"
    } else {
        &t.name
    };
    let mut shown: String = name.chars().take(PICTURE_NAME_SHOWN).collect();
    if name.chars().count() > PICTURE_NAME_SHOWN {
        shown.push('…');
    }
    vec![
        Row::Line(shown, Target::Control(Control::TexturePick), false),
        button("Remove", Control::TextureRemove),
        Row::ChipLines(
            "Mapping",
            MAPPINGS
                .iter()
                .map(|(mp, name)| {
                    (
                        name.to_string(),
                        Target::Control(Control::TextureMapping(*mp)),
                        t.mapping == *mp,
                    )
                })
                .collect(),
            2,
        ),
        num(ed, Control::TextureScale, "Picture scale", ""),
    ]
}

/// The Volume pill: its switch, then (on) Density, Volume color and
/// Patchiness.
fn volume_rows(ed: &Editor, m: &Material) -> Vec<Row> {
    let mut rows = vec![toggle("Volume", Control::Volume, m.volume.is_some())];
    if m.volume.is_some() {
        rows.extend([
            num(ed, Control::VolumeDensity, "Density", ""),
            Row::Chip("Volume color".into(), ColourFor::Volume),
            num(ed, Control::Patchiness, "Patchiness", ""),
        ]);
    }
    rows
}

/// What a layer can change, in chip order.
const DRIVES: [(Drive, &str); 5] = [
    (Drive::Colour, "Color"),
    (Drive::Gloss, "Gloss"),
    (Drive::Mirror, "Mirror"),
    (Drive::Clear, "See-through"),
    (Drive::Bump, "Bump"),
];

/// A Layers pill column's width.
const LAYERS_W: f32 = 258.0;

/// Each layer's rows: `Layer n` with `Remove`, the Pattern chips (no
/// None), the Changes chips (the last two on a line of their own, so
/// `See-through` fits), Amount and Layer scale side by side, and while it
/// changes the color its Color chip.
fn layer_rows(m: &Material) -> Vec<Vec<Row>> {
    let chip = |text: &str, c: Control, on: bool| (text.to_string(), Target::Control(c), on);
    m.layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut changes: Vec<_> = DRIVES
                .iter()
                .map(|(d, name)| chip(name, Control::LayerDrive(i, *d), l.drives == *d))
                .collect();
            let more = changes.split_off(3);
            let mut rows = vec![
                Row::Cells(vec![
                    (format!("Layer {}", i + 1), Target::Backing, false),
                    chip("Remove", Control::LayerRemove(i), false),
                ]),
                Row::ChipLines(
                    "Pattern",
                    PATTERNS[1..]
                        .iter()
                        .map(|(p, name)| chip(name, Control::LayerPattern(i, *p), l.pattern == *p))
                        .collect(),
                    3,
                ),
                Row::Chips("Changes", changes),
                Row::Chips("", more),
                Row::Nums(vec![
                    (Control::LayerAmount(i), "Amount", ""),
                    (Control::LayerScale(i), "Layer scale", ""),
                ]),
            ];
            if l.drives == Drive::Colour {
                rows.push(Row::Chip("Color".into(), ColourFor::Layer(i)));
            }
            rows
        })
        .collect()
}

/// Preset beads per row in the material pill, and their pitch.
const PER_ROW: usize = 7;
const PITCH: f32 = 28.0;

impl B<'_> {
    /// The pill the chosen tool opens, beside its bead at `at`.
    pub(super) fn tool_pill(&mut self, tool: Tool, at: (f32, f32)) {
        match tool {
            Tool::Select | Tool::Turn | Tool::Size => {
                let shape = self
                    .ed
                    .selected
                    .and_then(|id| self.ed.scene.as_ref()?.get(id))
                    .is_some_and(|o| o.kind.is_body());
                if self.ed.material_open && shape {
                    self.material_pill(at);
                } else {
                    self.object_pill(at);
                }
            }
            Tool::Add => {
                // Two columns, in menu order down the first then the second:
                // one tall column wouldn't fit the oval's corners.
                let mut first: Vec<Row> = AddItem::MENU
                    .iter()
                    .map(|a| Row::Line(a.label().to_string(), Target::Add(*a), false))
                    .collect();
                let second = first.split_off(first.len().div_ceil(2));
                self.columns(Place::Beside(at), 140.0, vec![first, second]);
            }
            Tool::Terrain => {
                let ed = self.ed;
                match ed.selected_terrain() {
                    None => {
                        self.list(
                            Place::Beside(at),
                            230.0,
                            vec![(
                                "Select a terrain to sculpt it".into(),
                                Target::Backing,
                                false,
                            )],
                        );
                    }
                    Some(_) if ed.material_open => self.material_pill(at),
                    Some((id, t)) => self.terrain_pill(at, id, t),
                }
            }
            Tool::Camera => self.camera_pill(at),
            Tool::Sky => self.sky_pill(at),
        }
    }

    fn object_pill(&mut self, at: (f32, f32)) {
        let ed = self.ed;
        let Some(o) = ed.selected.and_then(|id| ed.scene.as_ref()?.get(id)) else {
            self.list(
                Place::Beside(at),
                230.0,
                vec![(
                    "Click an object to select it".into(),
                    Target::Backing,
                    false,
                )],
            );
            return;
        };
        let point = matches!(&o.kind, ObjectKind::Light(l) if l.shape == LampShape::Point);
        let lamp = matches!(o.kind, ObjectKind::Light(_));
        let plane = matches!(
            o.kind,
            ObjectKind::Shape(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane)
        );
        // A slab's or cloud plane's thickness: its Size Y, alone.
        let layer = matches!(o.kind, ObjectKind::Shape(Shape::Slab | Shape::CloudPlane));
        let moves_only = point || plane;
        let mut rows = vec![Row::Line(o.name.clone(), Target::Backing, false)];
        let text = match &o.kind {
            ObjectKind::Text(t) => Some(t),
            _ => None,
        };
        let mut font_row = None;
        if let Some(t) = text {
            rows.push(text_row(ed, t));
            font_row = Some(rows.len());
            rows.push(Row::Line(
                format!("Font  {}", font_name(t)),
                Target::Control(Control::Font),
                ed.font_search.is_some(),
            ));
            rows.push(Row::Cells(vec![
                ("Bold".into(), Target::Control(Control::Bold), t.bold),
                ("Italic".into(), Target::Control(Control::Italic), t.italic),
            ]));
        }
        if let Some((_, front, back)) = solid(&o.kind) {
            rows.push(num(ed, Control::Depth, "Depth", ""));
            rows.push(bevel_row("Front bevel", Side::Front, front.style));
            rows.push(num(ed, Control::BevelSize(Side::Front), "Size", ""));
            rows.push(bevel_row("Back bevel", Side::Back, back.style));
            rows.push(num(ed, Control::BevelSize(Side::Back), "Size", ""));
        }
        if let Some(t) = text {
            rows.push(num(ed, Control::LetterSpacing, "Letter spacing", ""));
            if t.text.contains('\n') {
                rows.push(num(ed, Control::LineSpacing, "Line spacing", ""));
                rows.push(Row::Chips(
                    "Align",
                    ALIGNS
                        .iter()
                        .map(|(a, name)| {
                            (
                                name.to_string(),
                                Target::Control(Control::Align(*a)),
                                t.align == *a,
                            )
                        })
                        .collect(),
                ));
            }
        }
        rows.push(Row::Triple(
            "Position",
            [Control::PosX, Control::PosY, Control::PosZ],
            "",
        ));
        if layer {
            rows.push(num(ed, Control::SizeY, "Thickness", ""));
        }
        if !moves_only {
            rows.push(Row::Triple(
                "Turn",
                [Control::TurnX, Control::TurnY, Control::TurnZ],
                "°",
            ));
            // Lights turn but don't size.
            if !lamp {
                rows.push(Row::Triple(
                    "Size",
                    [Control::SizeX, Control::SizeY, Control::SizeZ],
                    "",
                ));
            }
        }
        // Two or more selected: line them up with this one.
        let many = ed.roots().len() >= 2;
        if many {
            rows.push(Row::ChipLines(
                "Align",
                ALIGN_TO
                    .iter()
                    .map(|(axis, edge, name)| {
                        let t = Target::Control(Control::AlignTo(*axis, *edge));
                        (name.to_string(), t, false)
                    })
                    .collect(),
                CHIPS_PER_LINE,
            ));
        }
        let combines = ed.scene.as_ref().is_some_and(|s| csg::combinable(s, o.id));
        if combines {
            rows.push(Row::ChipLines(
                "Combine",
                COMBINES
                    .iter()
                    .map(|(c, name)| {
                        let t = Target::Control(Control::Combine(*c));
                        (name.to_string(), t, o.combine == *c)
                    })
                    .collect(),
                2,
            ));
        }
        match &o.kind {
            ObjectKind::Light(l) => rows.extend(light_rows(ed, l)),
            ObjectKind::Terrain(_) => rows.extend(look_rows(o)),
            ObjectKind::Tree(t) => rows.extend(tree_rows(ed, o, t)),
            // A group has no material of its own.
            ObjectKind::Group => {}
            kind => {
                match kind {
                    ObjectKind::Shape(Shape::Torus { .. }) => {
                        rows.push(num(ed, Control::TorusMinor, "Thickness", ""));
                    }
                    ObjectKind::Shape(Shape::Blob { .. }) => {
                        rows.push(num(ed, Control::BlobStrength, "Strength", ""));
                    }
                    ObjectKind::Rock(_) => {
                        rows.push(num(ed, Control::RockSeed, "Seed", ""));
                        rows.push(num(ed, Control::RockRoughness, "Roughness", ""));
                        rows.push(num(ed, Control::RockSharpness, "Sharpness", ""));
                        rows.push(button("New rock", Control::NewRock));
                    }
                    _ => {}
                }
                rows.push(Row::Swatch(
                    "Edit material".into(),
                    ed.colour_of(ColourFor::Surface).unwrap_or([128; 3]),
                    Target::ObjectMenu(o.id, ObjectAction::EditMaterial),
                ));
            }
        }
        let w = if solid(&o.kind).is_some() || many || combines || (lamp && !point) {
            300.0
        } else {
            270.0
        };
        let st = self.stack(Place::Beside(at), w, rows);
        self.wheel_for(&st);
        if let (Some(k), Some(t)) = (font_row, text)
            && let Some(y) = st.rows.get(k)
        {
            self.font_list((st.c.0 + st.w / 2.0, *y), t);
        }
    }

    /// The font list beside the text pill: a search line, then the fonts
    /// that match.
    fn font_list(&mut self, at: (f32, f32), t: &TextSpec) {
        let ed = self.ed;
        let Some(fs) = &ed.font_search else { return };
        let search = if fs.query.is_empty() {
            "Type to search fonts".to_string()
        } else {
            format!("Search: {}|", fs.query)
        };
        let mut rows = vec![(search, Target::FontSearch, !fs.query.is_empty())];
        let found = ed.font_matches();
        if found.is_empty() {
            rows.push(("No fonts match".into(), Target::FontSearch, false));
        }
        let now = font_name(t);
        for &i in found.iter().skip(fs.first).take(FONT_ROWS) {
            let name = &ed.families[i];
            rows.push((name.clone(), Target::FontPick(i), *name == now));
        }
        self.list(Place::RightOf(at), 200.0, rows);
    }

    /// The Terrain pill for terrain `id`: brushes, making it anew,
    /// erosion, resolution, heightmaps and its look.
    fn terrain_pill(&mut self, at: (f32, f32), id: u64, t: &TerrainSpec) {
        let ed = self.ed;
        let Some(o) = ed.scene.as_ref().and_then(|s| s.get(id)) else {
            return;
        };
        let chips = |all: &[(Control, &str, bool)]| {
            all.iter()
                .map(|(c, name, on)| (name.to_string(), Target::Control(*c), *on))
                .collect::<Vec<_>>()
        };
        let brushes: Vec<_> = BRUSHES
            .iter()
            .map(|(b, n)| (Control::TerrainBrush(*b), *n, t.brush == *b))
            .collect();
        let styles: Vec<_> = STYLES
            .iter()
            .map(|(st, n)| (Control::TerrainStyle(*st), *n, t.style == *st))
            .collect();
        let mut rows = vec![
            Row::ChipLines("Brush", chips(&brushes), CHIPS_PER_LINE),
            Row::Nums(vec![
                (Control::BrushSize, "Brush size", ""),
                (Control::BrushStrength, "Strength", ""),
            ]),
            Row::ChipLines("Style", chips(&styles), CHIPS_PER_LINE),
            Row::Nums(vec![
                (Control::Roughness, "Roughness", ""),
                (Control::Seed, "Seed", ""),
            ]),
            button("Make new", Control::MakeNew),
            Row::Cells(vec![
                (
                    "Water erosion".into(),
                    Target::Control(Control::WaterErode),
                    false,
                ),
                (
                    "Thermal erosion".into(),
                    Target::Control(Control::ThermalErode),
                    false,
                ),
            ]),
            num(ed, Control::ErosionAmount, "Erosion amount", ""),
            Row::Chips(
                "Resolution",
                RESOLUTIONS
                    .iter()
                    .map(|r| {
                        (
                            r.to_string(),
                            Target::Control(Control::TerrainRes(*r)),
                            t.res == *r,
                        )
                    })
                    .collect(),
            ),
            Row::Chips(
                "Symmetric lattice",
                [("Off", false), ("On", true)]
                    .iter()
                    .map(|(n, on)| {
                        (
                            n.to_string(),
                            Target::Control(Control::Lattice(*on)),
                            t.symmetric == *on,
                        )
                    })
                    .collect(),
            ),
            button("Import heightmap…", Control::ImportHeightmap),
            Row::Line("Look".into(), Target::Backing, false),
        ];
        rows.extend(look_rows(o));
        rows.push(Row::Nums(vec![
            (Control::CliffSlope, "Cliff slope", "°"),
            (Control::SnowLine, "Snow line", ""),
        ]));
        self.stack(Place::Beside(at), 300.0, rows);
    }

    /// The Replicate or Randomize pill: its settings, then its button,
    /// for the whole selection.
    pub(super) fn scene_tool_pill(&mut self, t: SceneTool, place: Place) {
        let ed = self.ed;
        let rows = match t {
            SceneTool::Replicate => {
                let axes = |c: fn(usize) -> Control| [c(0), c(1), c(2)];
                vec![
                    num(ed, Control::Copies, "Copies", ""),
                    Row::Triple("Move", axes(Control::RepMove), ""),
                    Row::Triple("Turn", axes(Control::RepTurn), "°"),
                    Row::Triple("Size", axes(Control::RepSize), "×"),
                    button("Make copies", Control::MakeCopies),
                ]
            }
            SceneTool::Randomize => vec![
                num(ed, Control::ScatterMove, "Move amount", ""),
                num(ed, Control::ScatterTurn, "Turn amount", ""),
                num(ed, Control::ScatterSize, "Size amount", ""),
                num(ed, Control::ScatterSeed, "Seed", ""),
                button("Scatter", Control::Scatter),
            ],
        };
        let w = if t == SceneTool::Replicate {
            300.0
        } else {
            220.0
        };
        self.stack(place, w, rows);
    }

    fn camera_pill(&mut self, at: (f32, f32)) {
        let ed = self.ed;
        let rows = vec![
            toggle("Look through camera", Control::LookThrough, ed.look_through),
            button("Set camera to this view", Control::CameraFromView),
            num(ed, Control::Fov, "Field of view", "°"),
            Row::Cells(
                [
                    (Quick::Front, "Front"),
                    (Quick::Top, "Top"),
                    (Quick::Side, "Side"),
                ]
                .into_iter()
                .map(|(q, name)| {
                    (
                        name.to_string(),
                        Target::Control(Control::QuickView(q)),
                        false,
                    )
                })
                .collect(),
            ),
        ];
        self.stack(Place::Beside(at), 210.0, rows);
    }

    fn sky_pill(&mut self, at: (f32, f32)) {
        let ed = self.ed;
        let rows = vec![
            Row::Dome,
            Row::Chip("Sky top".into(), ColourFor::SkyTop),
            Row::Chip("Horizon".into(), ColourFor::SkyHorizon),
            Row::Chip("Sun color".into(), ColourFor::Sun),
            num(ed, Control::SunStrength, "Sun strength", ""),
            num(ed, Control::Haze, "Haze", "%"),
            num(ed, Control::Fog, "Fog", "%"),
            num(ed, Control::FogHeight, "Fog height", ""),
            num(ed, Control::CloudCover, "Clouds", "%"),
            num(ed, Control::CloudHeight, "Cloud height", ""),
            num(ed, Control::CloudScale, "Cloud scale", ""),
            num(ed, Control::Ambient, "Ambient", "%"),
        ];
        // The newer rows in a second column, so it fits in the drop.
        let mut more = vec![
            num(ed, Control::TimeOfDay, "Time of day", " h"),
            num(ed, Control::SunGlow, "Sun glow", ""),
        ];
        if let Some(s) = &ed.scene {
            let k = &s.sky;
            for (label, c, on, n) in [
                (
                    "Moon",
                    Control::Moon,
                    k.moon,
                    (Control::MoonPhase, "Moon phase"),
                ),
                (
                    "Stars",
                    Control::Stars,
                    k.stars,
                    (Control::StarDensity, "Star density"),
                ),
                (
                    "Rainbow",
                    Control::Rainbow,
                    k.rainbow,
                    (Control::RainbowStrength, "Rainbow strength"),
                ),
            ] {
                more.push(toggle(label, c, on));
                if on {
                    more.push(num(ed, n.0, n.1, ""));
                }
            }
            more.push(toggle("3D clouds", Control::Clouds3d, k.clouds3d));
            if k.clouds3d {
                more.push(num(ed, Control::CloudThickness, "Cloud thickness", ""));
                more.push(num(ed, Control::CloudDensity, "Cloud density", ""));
            }
        }
        let st = self.columns(Place::Beside(at), 220.0, vec![rows, more]);
        self.wheel_for(&st);
    }

    /// The render size pill, under the scene bead at `top`.
    pub(super) fn sizes_pill(&mut self, top: (f32, f32)) {
        let ed = self.ed;
        let Some(s) = &ed.scene else { return };
        let mut rows: Vec<Row> = RENDER_SIZES
            .iter()
            .enumerate()
            .map(|(i, (w, h))| {
                Row::Line(
                    format!("{w} × {h}"),
                    Target::Control(Control::SizePreset(i)),
                    s.render_size == (*w, *h),
                )
            })
            .collect();
        rows.push(num(ed, Control::RenderW, "Width", " px"));
        rows.push(num(ed, Control::RenderH, "Height", " px"));
        rows.push(Row::Cells(
            QUALITIES
                .iter()
                .map(|(q, name)| {
                    (
                        name.to_string(),
                        Target::Control(Control::Quality(*q)),
                        s.quality == *q,
                    )
                })
                .collect(),
        ));
        self.stack(Place::Below(top), 210.0, rows);
    }

    /// The Effects pill, under the scene bead at `top`: each effect's
    /// switch, with its numbers under it while it's on.
    pub(super) fn effects_pill(&mut self, top: (f32, f32)) {
        let ed = self.ed;
        let Some(s) = &ed.scene else { return };
        let e = &s.effects;
        let mut rows = Vec::new();
        let groups: [(&str, Control, bool, &[NumRow]); 4] = [
            (
                "Soft shadows",
                Control::SoftShadows,
                e.soft_shadows,
                &[(Control::SunSize, "Sun size", "°")],
            ),
            (
                "Blurred reflections",
                Control::BlurredReflections,
                e.blurred_reflections,
                &[],
            ),
            (
                "Depth blur",
                Control::DepthBlur,
                e.depth_blur,
                &[
                    (Control::Aperture, "Blur", ""),
                    (Control::Focus, "Focus distance", ""),
                ],
            ),
            (
                "Sky light",
                Control::SkyLight,
                e.sky_light,
                &[(Control::SkyLightAmount, "Sky light amount", "")],
            ),
        ];
        for (label, c, on, nums) in groups {
            rows.push(toggle(label, c, on));
            if on {
                rows.extend(nums.iter().map(|(c, l, u)| num(ed, *c, l, u)));
            }
        }
        self.stack(Place::Below(top), 230.0, rows);
    }

    /// The material pill: presets, the live ball and colours on the left,
    /// pattern and numbers on the right. It edits the selected object's
    /// material, or the terrain band chosen by its Look row.
    fn material_pill(&mut self, at: (f32, f32)) {
        let ed = self.ed;
        let Some(m) = ed.edited_material() else {
            return;
        };
        let m: &Material = m;
        match ed.material_sub {
            Some(MaterialSub::Picture) if ed.picture_editable() => {
                self.stack(Place::Beside(at), 260.0, picture_rows(ed, m));
                return;
            }
            Some(MaterialSub::Layers) if ed.layers_editable() => {
                // Two layers a column, so four stay inside the drop.
                let mut first = layer_rows(m);
                let second = first.split_off(first.len().min(2));
                let mut cols: Vec<Vec<Row>> = [first, second]
                    .into_iter()
                    .map(|c| c.into_iter().flatten().collect::<Vec<_>>())
                    .filter(|c| !c.is_empty())
                    .collect();
                if m.layers.len() < MAX_LAYERS {
                    if m.layers.is_empty() {
                        cols.push(vec![Row::Line(
                            "No layers yet".into(),
                            Target::Backing,
                            false,
                        )]);
                    }
                    let last = cols.last_mut().expect("a column");
                    last.push(button("Add layer", Control::LayerAdd));
                }
                let st = self.columns(Place::Beside(at), LAYERS_W, cols);
                self.wheel_for(&st);
                return;
            }
            Some(MaterialSub::Volume) if ed.volume_editable() => {
                let st = self.stack(Place::Beside(at), 230.0, volume_rows(ed, m));
                self.wheel_for(&st);
                return;
            }
            // (A Picture, Layers or Volume pill left open where it's
            // hidden shows the material pill.)
            _ => {}
        }
        let mut all = presets::builtin_presets();
        all.extend(ed.user_presets.iter().cloned());
        let grid_rows = all.len().div_ceil(PER_ROW);
        let (lw, rw) = (230.0, 200.0);
        let w = PAD * 3.0 + lw + rw;
        let left = grid_rows as f32 * PITCH + ROW + 108.0 + ROW;
        let right = ROW * (1.0 + 5.0 + 9.0);
        // A terrain's band (or a tree's part) is named first, as the
        // object pill names its object (R42).
        let chosen = ed.selected.and_then(|id| ed.scene.as_ref()?.get(id));
        let band = match chosen.map(|o| &o.kind) {
            Some(ObjectKind::Terrain(_)) => MaterialFor::LOOK
                .iter()
                .find(|(f, _)| *f == ed.material_for)
                .map_or("Flats", |(_, n)| *n),
            Some(ObjectKind::Tree(_)) => MaterialFor::TREE
                .iter()
                .find(|(f, _)| *f == ed.material_for)
                .map_or("Bark", |(_, n)| *n),
            _ => "",
        };
        let head = if band.is_empty() { 0.0 } else { ROW };
        let size = (w, head + left.max(right) + PAD);
        let c = pill_at(at, size, ed.win);
        self.pill(c, size);
        let top = c.1 - size.1 / 2.0 + PAD / 2.0;
        if !band.is_empty() {
            self.label(c.0, top + ROW / 2.0, band, 0.07);
        }
        let (x0, mut y) = (c.0 - w / 2.0 + PAD, top + head);
        let x1 = x0 + lw + PAD;

        // Preset beads.
        let hovered = match ed.hover {
            Some(Target::Control(Control::Preset(i))) => all.get(i),
            _ => None,
        };
        let start = x0 + (lw - PER_ROW as f32 * PITCH) / 2.0 + PITCH / 2.0;
        for (i, p) in all.iter().enumerate() {
            let pos = (
                start + (i % PER_ROW) as f32 * PITCH,
                y + PITCH / 2.0 + (i / PER_ROW) as f32 * PITCH,
            );
            self.s.items.push(Item::Bead {
                x: pos.0,
                y: pos.1,
                r: 11.0,
                selected: p == m,
                alpha: 1.0,
            });
            self.s.items.push(Item::Image {
                x: pos.0,
                y: pos.1,
                w: 19.0,
                h: 19.0,
                key: ball_key(p),
                round: true,
                alpha: 1.0,
            });
            self.s.targets.push((
                Area::Circle {
                    x: pos.0,
                    y: pos.1,
                    r: 12.5,
                },
                Target::Control(Control::Preset(i)),
            ));
        }
        y += grid_rows as f32 * PITCH;
        self.label(
            x0 + lw / 2.0,
            y + ROW / 2.0,
            hovered.unwrap_or(m).name.clone(),
            0.25,
        );
        y += ROW;

        // The live ball and the two colours.
        let ball = (x0 + 54.0, y + 54.0);
        self.s.items.push(Item::Bead {
            x: ball.0,
            y: ball.1,
            r: 52.0,
            selected: false,
            alpha: 1.0,
        });
        self.s.items.push(Item::Image {
            x: ball.0,
            y: ball.1,
            w: 96.0,
            h: 96.0,
            key: PREVIEW_KEY.into(),
            round: true,
            alpha: 1.0,
        });
        let cw = lw - 112.0;
        let cx = x0 + 112.0 + cw / 2.0;
        let mut chips = Vec::new();
        for (k, (text, which)) in [
            ("Color", ColourFor::Surface),
            ("Second color", ColourFor::Surface2),
        ]
        .into_iter()
        .enumerate()
        {
            let p = self.chip_row((cx, y + 30.0 + k as f32 * ROW * 1.4), cw, text, which);
            chips.push((which, p));
        }

        // Pattern, then the numbers.
        let mut ry = top + head;
        self.label(x1 + rw / 2.0, ry + ROW / 2.0, "Pattern", 0.25);
        ry += ROW;
        for (k, (p, name)) in PATTERNS.iter().enumerate() {
            let cell = (
                x1 + rw / 4.0 + (k % 2) as f32 * rw / 2.0,
                ry + ROW / 2.0 + (k / 2) as f32 * ROW,
            );
            self.row(
                cell,
                rw / 2.0,
                *name,
                Target::Control(Control::Pattern(*p)),
                m.pattern == *p,
            );
        }
        ry += 5.0 * ROW;
        // The numbers, with the Picture…, Layers… and Volume… buttons
        // after Reflection blur, side by side (R65).
        for (k, (control, label, unit)) in [
            (Control::PatternScale, "Pattern size", ""),
            (Control::Gloss, "Gloss", "%"),
            (Control::Shine, "Shine", ""),
            (Control::Mirror, "Mirror", "%"),
            (Control::ReflectionBlur, "Reflection blur", ""),
            (Control::Sub(MaterialSub::Picture), "Picture…", ""),
            (Control::Clear, "See-through", "%"),
            (Control::Bend, "Bend", ""),
            (Control::Bump, "Bump", "%"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = (x1 + rw / 2.0, ry + ROW / 2.0 + k as f32 * ROW);
            if let Control::Sub(_) = control {
                // Shares of the row by text width (Inter at 11.5 px:
                // 51, 68 and 54 px), so each keeps about 4 px a side.
                // Volume… only for what can hold a volume (R67); Picture…
                // and Layers… only where there's a surface for them, and
                // Picture… not on a Picture object (M2).
                let mut subs = Vec::new();
                if ed.picture_editable() {
                    subs.push((MaterialSub::Picture, label.to_string(), 30.0));
                }
                if ed.layers_editable() {
                    subs.push((
                        MaterialSub::Layers,
                        format!("Layers… ({})", m.layers.len()),
                        38.0,
                    ));
                }
                if ed.volume_editable() {
                    subs.push((MaterialSub::Volume, "Volume…".to_string(), 32.0));
                }
                let total: f32 = subs.iter().map(|s| s.2).sum();
                let mut x = x1;
                for (sub, text, share) in subs {
                    let cw = rw * share / total;
                    let cell = (x + cw / 2.0, at.1);
                    self.row(cell, cw, text, Target::Control(Control::Sub(sub)), false);
                    x += cw;
                }
            } else {
                self.num_cell(at, rw, control, label, unit);
            }
        }

        // Keeping it.
        let sy = y + 108.0 + ROW / 2.0;
        match &ed.naming_preset {
            Some(name) => self.row(
                (x0 + lw / 2.0, sy),
                lw,
                format!("Name  {name}|"),
                Target::Backing,
                true,
            ),
            None => self.row(
                (x0 + lw / 2.0, sy),
                lw,
                "Save as preset…",
                Target::Control(Control::SavePreset),
                false,
            ),
        }
        if let Some(which) = ed.picker
            && let Some((_, p)) = chips.iter().find(|(w, _)| *w == which)
        {
            self.colour_wheel((c.0 + w / 2.0 - 17.0, p.1), which);
        }
    }
}
