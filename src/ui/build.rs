//! The beads, pills and labels for this frame, from the editor's state.
//! Pure and quick: pictures (balls, the wheel, the render) are only named
//! here; the app supplies them (see `ui::balls`, `ui::wheel::pics`).

use crate::{
    editor::{
        ColourFor, Control, Editor, NOTE_FOR, ObjectAction, RenameOf, SceneAction, StartAction,
        Target, Tool, numbers, terrain_edit::surface,
    },
    scene::ObjectKind,
    ui::{
        balls::{ball_key, pic_key},
        layout::{
            BEAD_R, bottom_pill, object_beads, pill_at, pill_right_of, scene_bead, tool_beads,
        },
        scene::{Area, Item, Scene, UI_SIZE},
    },
};

pub(super) const ROW: f32 = 24.0;
pub(super) const PAD: f32 = 12.0;
/// Beads this close to the pointer fade while dragging.
const FADE_NEAR: f32 = 60.0;
/// A dragged object bead's ghost, under the pointer.
const GHOST: f32 = 0.5;

fn icon_of(t: Tool) -> &'static str {
    match t {
        Tool::Select => "select",
        Tool::Turn => "turn",
        Tool::Size => "size",
        Tool::Add => "plus",
        Tool::Terrain => "mountain",
        Tool::Camera => "camera",
        Tool::Sky => "sun",
    }
}

pub(super) struct B<'a> {
    pub s: Scene<Target>,
    pub ed: &'a Editor,
}

/// One row of a pill.
pub(super) enum Row {
    /// Text, what it does, lit.
    Line(String, Target, bool),
    /// A name and three numbers (X, Y, Z) with a unit.
    Triple(&'static str, [Control; 3], &'static str),
    /// A name with a colour chip (opening that colour's wheel).
    Chip(String, ColourFor),
    /// A name with a swatch of this colour before it.
    Swatch(String, [u8; 3], Target),
    /// Buttons side by side.
    Cells(Vec<(String, Target, bool)>),
    /// A name, then buttons side by side.
    Chips(&'static str, Vec<(String, Target, bool)>),
    /// A name, then buttons in lines of this many.
    ChipLines(&'static str, Vec<(String, Target, bool)>, usize),
    /// Numbers side by side: (which, name, unit).
    Nums(Vec<(Control, &'static str, &'static str)>),
    /// The sun dome.
    Dome,
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Dome => 2.0 * crate::ui::wheel::DOME_R + 14.0,
            Row::ChipLines(_, cells, per) => ROW * cells.len().div_ceil((*per).max(1)) as f32,
            _ => ROW,
        }
    }
}

/// Where a stack of rows went.
pub(super) struct Stacked {
    pub c: (f32, f32),
    pub w: f32,
    /// Where each colour chip is.
    pub chips: Vec<(ColourFor, (f32, f32))>,
    /// Each row's middle (y).
    pub rows: Vec<f32>,
}

/// Where a pill opens.
#[derive(Clone, Copy)]
pub(super) enum Place {
    /// Beside a bead, toward the middle.
    Beside((f32, f32)),
    /// Under the scene bead.
    Below((f32, f32)),
    /// Just right of this point (another pill's right side).
    RightOf((f32, f32)),
}

impl B<'_> {
    pub fn fade(&self, p: (f32, f32)) -> f32 {
        let d = ((p.0 - self.ed.pointer.0).powi(2) + (p.1 - self.ed.pointer.1).powi(2)).sqrt();
        // (Not while a bead is dragged: the bead it would drop onto shows.)
        if self.ed.busy() && self.ed.bead_drag().is_none() && d < FADE_NEAR {
            0.25
        } else {
            1.0
        }
    }

    pub fn bead(&mut self, p: (f32, f32), icon: &'static str, dark: bool, t: Target) {
        let a = self.fade(p);
        self.s.items.push(Item::Bead {
            x: p.0,
            y: p.1,
            r: BEAD_R,
            selected: false,
            alpha: a,
        });
        if dark {
            self.s.items.push(Item::Dot {
                x: p.0,
                y: p.1,
                r: BEAD_R - 1.0,
                rgba: [17, 17, 17, 255],
                alpha: a,
            });
        }
        self.s.items.push(Item::Icon {
            x: p.0,
            y: p.1,
            size: BEAD_R * 1.15,
            name: icon,
            grey: if dark { 0.97 } else { 0.07 },
            alpha: a,
        });
        self.s.targets.push((
            Area::Circle {
                x: p.0,
                y: p.1,
                r: BEAD_R + 2.0,
            },
            t,
        ));
    }

    pub fn label(&mut self, x: f32, y: f32, text: impl Into<String>, grey: f32) {
        self.s.items.push(Item::Label {
            x,
            y,
            text: text.into(),
            size: UI_SIZE,
            grey,
            alpha: 1.0,
        });
    }

    pub fn pill(&mut self, c: (f32, f32), size: (f32, f32)) {
        self.s.items.push(Item::Pill {
            x: c.0,
            y: c.1,
            w: size.0,
            h: size.1,
            alpha: 0.96,
        });
        self.s.targets.push((
            Area::Rect {
                x: c.0 - size.0 / 2.0,
                y: c.1 - size.1 / 2.0,
                w: size.0,
                h: size.1,
            },
            Target::Backing,
        ));
    }

    pub fn row(&mut self, c: (f32, f32), w: f32, text: impl Into<String>, t: Target, on: bool) {
        if on {
            self.s.items.push(Item::Pill {
                x: c.0,
                y: c.1,
                w: w - 8.0,
                h: ROW - 4.0,
                alpha: 0.9,
            });
        }
        self.label(c.0, c.1, text, if on { 0.0 } else { 0.07 });
        self.s.targets.push((
            Area::Rect {
                x: c.0 - w / 2.0,
                y: c.1 - ROW / 2.0,
                w,
                h: ROW,
            },
            t,
        ));
    }

    /// A number cell (shown under `label`), lit while a value is typed in.
    pub fn num_cell(&mut self, c: (f32, f32), w: f32, k: Control, label: &str, unit: &str) {
        let (text, on) = num_text(self.ed, k, label, unit);
        self.row(c, w, text, Target::Control(k), on);
    }

    /// A colour chip at `at`.
    pub fn chip(&mut self, at: (f32, f32), which: ColourFor) {
        let c = self.ed.colour_of(which).unwrap_or([128, 128, 128]);
        self.dot_chip(at, c, Target::Control(Control::Colour(which)));
    }

    /// A name with `which`'s chip at the right, in a row `w` wide centred
    /// at `c`. Returns where the chip is.
    pub fn chip_row(
        &mut self,
        c: (f32, f32),
        w: f32,
        text: impl Into<String>,
        which: ColourFor,
    ) -> (f32, f32) {
        self.row(
            (c.0 - 14.0, c.1),
            w - 28.0,
            text,
            Target::Control(Control::Colour(which)),
            self.ed.picker == Some(which),
        );
        let at = (c.0 + w / 2.0 - 24.0, c.1);
        self.chip(at, which);
        at
    }

    pub fn dot_chip(&mut self, at: (f32, f32), rgb: [u8; 3], t: Target) {
        for (r, rgba) in [
            (9.5, [17, 17, 17, 255]),
            (8.0, [rgb[0], rgb[1], rgb[2], 255]),
        ] {
            self.s.items.push(Item::Dot {
                x: at.0,
                y: at.1,
                r,
                rgba,
                alpha: 1.0,
            });
        }
        self.s.targets.push((
            Area::Circle {
                x: at.0,
                y: at.1,
                r: 11.0,
            },
            t,
        ));
    }

    /// A pill of `rows` of width `w`. Opens `place`d.
    pub fn stack(&mut self, place: Place, w: f32, rows: Vec<Row>) -> Stacked {
        self.columns(place, w, vec![rows])
    }

    /// A pill of `cols` stacks of rows side by side, each `w` wide, a
    /// `PAD` apart, as tall as the tallest.
    pub fn columns(&mut self, place: Place, w: f32, cols: Vec<Vec<Row>>) -> Stacked {
        let n = cols.len().max(1) as f32;
        let h = cols
            .iter()
            .map(|rows| rows.iter().map(Row::height).sum::<f32>())
            .fold(0.0, f32::max)
            + PAD;
        let all_w = w * n + PAD * (n - 1.0);
        let size = (all_w, h);
        let c = match place {
            Place::Beside(a) => pill_at(a, size, self.ed.win),
            Place::Below(a) => (a.0, a.1 + BEAD_R + 10.0 + h / 2.0),
            Place::RightOf(a) => pill_right_of(a, size, self.ed.win),
        };
        self.pill(c, size);
        let mut chips = Vec::new();
        let mut ys = Vec::new();
        for (k, rows) in cols.into_iter().enumerate() {
            let x = c.0 - all_w / 2.0 + w / 2.0 + k as f32 * (w + PAD);
            self.rows((x, c.1 - h / 2.0 + PAD / 2.0), w, rows, &mut chips, &mut ys);
        }
        Stacked {
            c,
            w: all_w,
            chips,
            rows: ys,
        }
    }

    /// `rows` down from (`c.0` the middle, `c.1` the top), `w` wide; their
    /// colour chips and middles go on `chips` and `ys`.
    fn rows(
        &mut self,
        c: (f32, f32),
        w: f32,
        rows: Vec<Row>,
        chips: &mut Vec<(ColourFor, (f32, f32))>,
        ys: &mut Vec<f32>,
    ) {
        let mut y = c.1;
        for r in rows {
            let ry = y + r.height() / 2.0;
            y += r.height();
            ys.push(ry);
            match r {
                Row::Line(text, t, on) => self.row((c.0, ry), w, text, t, on),
                Row::Triple(label, cs, unit) => {
                    let label_w = 70.0;
                    self.label(c.0 - w / 2.0 + label_w / 2.0, ry, label, 0.07);
                    let cw = (w - label_w) / 3.0;
                    for (k, (control, axis)) in cs.into_iter().zip(["X", "Y", "Z"]).enumerate() {
                        let x = c.0 - w / 2.0 + label_w + cw * (k as f32 + 0.5);
                        self.num_cell((x, ry), cw, control, axis, unit);
                    }
                }
                Row::Chip(text, which) => {
                    let at = self.chip_row((c.0, ry), w, text, which);
                    chips.push((which, at));
                }
                Row::Swatch(text, rgb, t) => {
                    self.row((c.0 + 12.0, ry), w - 24.0, text, t, false);
                    self.dot_chip((c.0 - w / 2.0 + 24.0, ry), rgb, t);
                }
                Row::Cells(cells) => {
                    let cw = w / cells.len().max(1) as f32;
                    for (k, (text, t, on)) in cells.into_iter().enumerate() {
                        let x = c.0 - w / 2.0 + cw * (k as f32 + 0.5);
                        self.row((x, ry), cw, text, t, on);
                    }
                }
                Row::Chips(label, cells) => {
                    let per = cells.len();
                    self.chip_lines((c.0, ry), w, label, cells, per);
                }
                Row::ChipLines(label, cells, per) => {
                    self.chip_lines(
                        (c.0, ry - h_of_lines(cells.len(), per) / 2.0 + ROW / 2.0),
                        w,
                        label,
                        cells,
                        per,
                    );
                }
                Row::Nums(cells) => {
                    let cw = w / cells.len().max(1) as f32;
                    for (k, (control, label, unit)) in cells.into_iter().enumerate() {
                        let x = c.0 - w / 2.0 + cw * (k as f32 + 0.5);
                        self.num_cell((x, ry), cw, control, label, unit);
                    }
                }
                Row::Dome => self.sun_dome((c.0, ry)),
            }
        }
    }

    /// A name at the left of the first line at `c` (`w` wide), then
    /// `cells` in lines of `per`.
    fn chip_lines(
        &mut self,
        c: (f32, f32),
        w: f32,
        label: &str,
        cells: Vec<(String, Target, bool)>,
        per: usize,
    ) {
        let label_w = 84.0;
        // A line that carries on the row above has no name.
        if !label.is_empty() {
            self.label(c.0 - w / 2.0 + label_w / 2.0, c.1, label, 0.07);
        }
        let per = per.max(1);
        let cw = (w - label_w - PAD / 2.0) / per as f32;
        for (k, (text, t, on)) in cells.into_iter().enumerate() {
            let x = c.0 - w / 2.0 + label_w + cw * ((k % per) as f32 + 0.5);
            self.row((x, c.1 + (k / per) as f32 * ROW), cw, text, t, on);
        }
    }

    /// The wheel for the open picker, if one of `chips` is it, beside the
    /// pill (centre `c`, width `w`).
    pub fn wheel_for(&mut self, st: &Stacked) {
        if let Some(which) = self.ed.picker
            && let Some((_, p)) = st.chips.iter().find(|(w, _)| *w == which)
        {
            self.colour_wheel((st.c.0 + st.w / 2.0 - 17.0, p.1), which);
        }
    }

    /// A pill of plain rows beside `anchor`; each row (text, target, lit).
    pub fn list(&mut self, place: Place, w: f32, rows: Vec<(String, Target, bool)>) -> Stacked {
        self.stack(
            place,
            w,
            rows.into_iter()
                .map(|(a, b, c)| Row::Line(a, b, c))
                .collect(),
        )
    }
}

/// The height of `n` chips in lines of `per`.
fn h_of_lines(n: usize, per: usize) -> f32 {
    ROW * n.div_ceil(per.max(1)) as f32
}

/// What a number row says, and whether it is being typed in.
pub(super) fn num_text(ed: &Editor, c: Control, label: &str, unit: &str) -> (String, bool) {
    if let Some((e, text)) = &ed.entering
        && *e == c
    {
        return (format!("{label}  {text}|{unit}"), true);
    }
    let v = ed.number(c).unwrap_or(0.0);
    (format!("{label}  {}{unit}", shown(c, v)), false)
}

/// `v` with as many decimals as its step has.
fn shown(c: Control, v: f32) -> String {
    let step = numbers::spec(c).map_or(1.0, |n| n.step);
    let places = if step >= 1.0 {
        0
    } else if step >= 0.1 {
        1
    } else if step >= 0.01 {
        2
    } else {
        3
    };
    // No "-0.0".
    let v = if (v * 10f32.powi(places)).round() == 0.0 {
        0.0
    } else {
        v
    };
    format!("{v:.*}", places as usize)
}

/// A number row: a name, its value and a unit.
pub(super) fn num(ed: &Editor, c: Control, label: &str, unit: &str) -> Row {
    let (text, on) = num_text(ed, c, label, unit);
    Row::Line(text, Target::Control(c), on)
}

pub(super) fn button(label: &str, c: Control) -> Row {
    Row::Line(label.to_string(), Target::Control(c), false)
}

pub(super) fn toggle(label: &str, c: Control, on: bool) -> Row {
    Row::Line(label.to_string(), Target::Control(c), on)
}

/// Everything besides the picture for this frame.
pub fn build(ed: &Editor, win: (f32, f32)) -> Scene<Target> {
    let mut b = B {
        s: Scene::default(),
        ed,
    };
    if ed.scene.is_none() {
        gallery(&mut b, win);
    } else if ed.render.showing {
        render_view(&mut b, win);
    } else {
        editing(&mut b, win);
    }
    if let Some((text, at)) = &ed.note
        && at.elapsed() < NOTE_FOR
    {
        let w = (text.chars().count() as f32 * 7.0 + 40.0).min(win.0 * 0.7);
        let c = (win.0 / 2.0, win.1 * 0.86);
        b.s.items.push(Item::Pill {
            x: c.0,
            y: c.1,
            w,
            h: 30.0,
            alpha: 0.97,
        });
        b.label(c.0, c.1, text.clone(), 0.07);
    }
    b.s
}

/// No scene open: the New bead and the kept scenes.
fn gallery(b: &mut B, win: (f32, f32)) {
    let (cx, cy) = (win.0 / 2.0, win.1 / 2.0);
    let row_y = if b.ed.recent.is_empty() {
        cy
    } else {
        cy - win.1 * 0.22
    };
    b.bead((cx, row_y), "plus", false, Target::Start(StartAction::New));
    b.label(cx, row_y + BEAD_R + 14.0, "New", 0.25);
    // Kept scenes: rows of thumbnail beads below.
    let per_row = ((win.0 * 0.6) / 84.0).max(1.0) as usize;
    for (n, r) in b.ed.recent.iter().enumerate() {
        let (col, line) = (n % per_row, n / per_row);
        let cols = per_row.min(b.ed.recent.len());
        let x = cx + (col as f32 - (cols as f32 - 1.0) / 2.0) * 84.0;
        let y = cy + 10.0 + line as f32 * 92.0;
        if y > win.1 * 0.82 {
            break;
        }
        b.s.items.push(Item::Bead {
            x,
            y,
            r: 32.0,
            selected: false,
            alpha: 1.0,
        });
        b.s.items.push(Item::Image {
            x,
            y,
            w: 58.0,
            h: 58.0,
            key: format!("recent:{}", r.id.0),
            round: true,
            alpha: 1.0,
        });
        b.s.targets
            .push((Area::Circle { x, y, r: 32.0 }, Target::Recent(n)));
        if b.ed.hover == Some(Target::Recent(n)) || b.ed.hover == Some(Target::Forget(n)) {
            b.label(x, y + 44.0, r.name.clone(), 0.25);
            let fx = (x + 26.0, y - 26.0);
            b.s.items.push(Item::Dot {
                x: fx.0,
                y: fx.1,
                r: 9.0,
                rgba: [17, 17, 17, 255],
                alpha: 1.0,
            });
            b.s.items.push(Item::Icon {
                x: fx.0,
                y: fx.1,
                size: 12.0,
                name: "close",
                grey: 0.97,
                alpha: 1.0,
            });
            b.s.targets.push((
                Area::Circle {
                    x: fx.0,
                    y: fx.1,
                    r: 10.0,
                },
                Target::Forget(n),
            ));
        }
    }
}

/// The render view's pill at the bottom (the preview draws the frame
/// itself, in `view::render_rect`).
fn render_view(b: &mut B, win: (f32, f32)) {
    let ed = b.ed;
    let running = ed.render.running;
    let (first, second) = if running {
        (
            format!("Rendering… {} %", (ed.render.progress() * 100.0).round()),
            ("Stop", Control::RenderStop),
        )
    } else {
        (
            "Save PNG…".to_string(),
            ("Back to editing", Control::RenderBack),
        )
    };
    let (w1, w2) = (
        (first.chars().count() as f32 * 7.0 + 40.0).max(110.0),
        (second.0.chars().count() as f32 * 7.0 + 40.0).max(80.0),
    );
    let size = (w1 + w2 + PAD, 34.0);
    let c = bottom_pill(win, size);
    b.pill(c, size);
    let left = c.0 - size.0 / 2.0 + PAD / 2.0;
    let p1 = (left + w1 / 2.0, c.1);
    if running {
        b.row(p1, w1, first, Target::Backing, false);
    } else {
        b.row(p1, w1, first, Target::Control(Control::RenderSave), false);
    }
    b.row(
        (left + w1 + w2 / 2.0, c.1),
        w2,
        second.0,
        Target::Control(second.1),
        true,
    );
}

fn editing(b: &mut B, win: (f32, f32)) {
    let ed = b.ed;
    let scene = ed.scene.as_ref().expect("editing has a scene");
    // Tools.
    let tools = tool_beads(win);
    for (t, p) in &tools {
        b.bead(*p, icon_of(*t), Some(*t) == ed.tool, Target::Tool(*t));
    }
    // Top-level objects, newest on top; a group is one bead. A selected
    // thing in a group marks its group's bead. `slots` index the scene.
    let lay = scene.layout();
    let tops: Vec<usize> = (0..scene.objects.len())
        .filter(|i| lay.top[*i] == scene.objects[*i].id)
        .collect();
    let marked: Vec<u64> = ed.selection().iter().map(|id| lay.top_of(*id)).collect();
    let primary = ed.selected.map(|id| lay.top_of(id));
    let selected = primary.and_then(|id| tops.iter().position(|i| scene.objects[*i].id == id));
    let mut slots = object_beads(win, tops.len(), selected);
    for (i, _) in &mut slots.beads {
        *i = tops[*i];
    }
    // A bead being dragged: the bead under the pointer it would drop
    // onto is drawn dark.
    let drag = ed.bead_drag();
    let onto = match (drag, ed.hover) {
        (Some((a, _)), Some(Target::Object(o))) if o != a => Some(o),
        _ => None,
    };
    for (i, p) in &slots.beads {
        let o = &scene.objects[*i];
        let a = b.fade(*p) * if o.visible { 1.0 } else { 0.4 };
        b.s.items.push(Item::Bead {
            x: p.0,
            y: p.1,
            r: BEAD_R,
            selected: marked.contains(&o.id) || onto == Some(o.id),
            alpha: a,
        });
        object_bead_face(b, o, *p, a);
        b.s.targets.push((
            Area::Circle {
                x: p.0,
                y: p.1,
                r: BEAD_R + 2.0,
            },
            Target::Object(o.id),
        ));
    }
    // Its ghost follows the pointer (once it has moved).
    if let Some((id, from)) = drag
        && ed.pointer != from
        && let Some(o) = scene.get(id)
    {
        let p = ed.pointer;
        b.s.items.push(Item::Bead {
            x: p.0,
            y: p.1,
            r: BEAD_R,
            selected: false,
            alpha: GHOST,
        });
        object_bead_face(b, o, p, GHOST);
    }
    if slots.hidden > 0
        && let Some((_, p)) = slots.beads.last()
    {
        b.label(
            p.0,
            p.1 + BEAD_R + 12.0,
            format!("+{} more", slots.hidden),
            0.35,
        );
    }
    // The scene bead.
    let top = scene_bead(win);
    b.bead(
        top,
        "scene",
        ed.menu == Some(Target::SceneBead),
        Target::SceneBead,
    );

    // Names on hover.
    match ed.hover {
        Some(Target::Tool(t)) => {
            if let Some((_, p)) = tools.iter().find(|(x, _)| *x == t) {
                let text = format!("{}  {}", t.name(), t.key().to_ascii_uppercase());
                b.label(
                    p.0 + BEAD_R + 8.0 + text.chars().count() as f32 * 3.4,
                    p.1,
                    text,
                    0.2,
                );
            }
        }
        Some(Target::Object(id)) => {
            if let Some((i, p)) = slots.beads.iter().find(|(i, _)| scene.objects[*i].id == id) {
                let name = &scene.objects[*i].name;
                b.label(
                    p.0 - BEAD_R - 8.0 - name.chars().count() as f32 * 3.4,
                    p.1,
                    name.clone(),
                    0.2,
                );
            }
        }
        Some(Target::SceneBead) if ed.menu.is_none() => {
            b.label(top.0, top.1 + BEAD_R + 12.0, "Scene", 0.2)
        }
        _ => {}
    }

    // Menus.
    match ed.menu {
        Some(Target::SceneBead) => {
            let rows = SceneAction::MENU
                .iter()
                .map(|a| (a.label().to_string(), Target::SceneMenu(*a), false))
                .collect();
            b.list(Place::Below(top), 170.0, rows);
        }
        Some(Target::Object(id)) => {
            if let Some((i, p)) = slots.beads.iter().find(|(i, _)| scene.objects[*i].id == id) {
                let o = &scene.objects[*i];
                let many = ed.is_selected(id) && ed.roots().len() >= 2;
                let rows = ObjectAction::menu(&o.kind, many)
                    .into_iter()
                    .map(|a| {
                        (
                            a.label(o.visible).to_string(),
                            Target::ObjectMenu(id, a),
                            false,
                        )
                    })
                    .collect();
                b.list(Place::Beside(*p), 150.0, rows);
            }
        }
        _ => {}
    }

    // Renaming an object.
    if let Some((RenameOf::Scene, name)) = &ed.renaming {
        let c = pill_at(top, (200.0, 34.0), win);
        b.pill(c, (200.0, 34.0));
        b.label(c.0, c.1, format!("{name}|"), 0.07);
    }
    if let Some((RenameOf::Object(id), name)) = &ed.renaming
        && let Some((_, p)) = slots
            .beads
            .iter()
            .find(|(i, _)| scene.objects[*i].id == *id)
    {
        let c = pill_at(*p, (200.0, 34.0), win);
        b.pill(c, (200.0, 34.0));
        b.label(c.0, c.1, format!("{name}|"), 0.07);
    }

    // The render size or Effects pill, a scene tool's pill (beside the selection's
    // bead), then the chosen tool's pill.
    if ed.menu.is_none() && ed.sizes_open {
        b.sizes_pill(top);
    } else if ed.menu.is_none() && ed.effects_open {
        b.effects_pill(top);
    } else if ed.menu.is_none()
        && !ed.hides_pills()
        && let Some(t) = ed.scene_tool
    {
        let bead = slots
            .beads
            .iter()
            .find(|(i, _)| Some(scene.objects[*i].id) == primary);
        let place = bead.map_or(Place::Below(top), |(_, p)| Place::Beside(*p));
        b.scene_tool_pill(t, place);
    } else if ed.menu.is_none()
        && ed.tool_open
        && !ed.hides_pills()
        && let Some(tool) = ed.tool
        && let Some((_, at)) = tools.iter().find(|(t, _)| *t == tool)
    {
        b.tool_pill(tool, *at);
    }
}

/// What an object bead shows at `p`: a picture's picture, a body's ball,
/// else its icon (a group's or a light's).
fn object_bead_face(b: &mut B, o: &crate::scene::Object, p: (f32, f32), a: f32) {
    match &o.kind {
        ObjectKind::Picture(pic) => b.s.items.push(Item::Image {
            x: p.0,
            y: p.1,
            w: BEAD_R * 1.7,
            h: BEAD_R * 1.7,
            key: pic_key(&pic.asset),
            round: true,
            alpha: a,
        }),
        k if k.is_body() => b.s.items.push(Item::Image {
            x: p.0,
            y: p.1,
            w: BEAD_R * 1.7,
            h: BEAD_R * 1.7,
            key: ball_key(surface(o)),
            round: true,
            alpha: a,
        }),
        k => b.s.items.push(Item::Icon {
            x: p.0,
            y: p.1,
            size: BEAD_R * 1.15,
            name: if *k == ObjectKind::Group {
                "group"
            } else {
                "bulb"
            },
            grey: 0.07,
            alpha: a,
        }),
    }
}
