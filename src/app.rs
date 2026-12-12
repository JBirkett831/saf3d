//! The window: input → editor, the editor's effects → the render thread,
//! pickers, saves and new drops; then the 3D preview, beads and pills are
//! drawn.

use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use glam::{Vec2, Vec3};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key as WKey, ModifiersState, NamedKey},
    platform::wayland::WindowAttributesExtWayland,
    window::{Window, WindowId},
};

use crate::{
    editor::{
        AddItem, Button, Control, Editor, Effect, ErodeKind, Input, Key, MaterialFor, Mods,
        ObjectAction, OpenFor, SceneAction, Target, TextureTarget, Tool,
        render_job::RenderThread,
        scene_tools::{MAX_COPIES, Replicate},
        terrain_edit::{CANT_OPEN_HEIGHTMAP, ERODING, MISSING_TERRAIN, band_mut},
        text_edit::{
            CANT_OPEN, CANT_OPEN_MODEL, CANT_OPEN_SVG, FILE_MAX, keep_model, keep_picture,
        },
    },
    geom::{geom_of, model},
    io::{
        export::{export, format_for},
        png::{
            PictureFormat, centre_square, encode_jpeg, encode_png, picture_format_for, write_atomic,
        },
        portal,
        saver::Saver,
        store::{Id, Store},
    },
    render::{Renderer, gpu::Gpu, preview::Preview},
    scene::{
        Brush, Combine, Drive, MAX_LAYERS, Mapping, Material, ObjectKind, Pattern, PictureSpec,
        Quality, Rgb, Scene, Shape, Style, TerrainSpec, Transform, TreeKind, material::srgb_hex,
        presets::builtin_presets,
    },
    terrain::{self, erode},
    trace::Frame,
    ui::{balls::Balls, build::build, scene::hit, wheel},
    view::{View, render_rect},
};

/// How Saf3D was started.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    Gallery,
    New,
    Kept(String),
}

/// Answers coming back from other threads.
#[derive(Debug)]
pub enum Msg {
    /// A frame of render `generation`.
    Frame(u64, Frame),
    /// How saving the PNG went (None: the picker was cancelled).
    Saved(Option<Result<(), String>>),
    SaveFailed(String),
    /// A file picked for a logo or picture, ready to add, or the note to
    /// show (None: the picker was cancelled).
    Opened(Option<Result<Picked, String>>),
    /// How exporting went: the main file's name, or why not (None: the
    /// picker was cancelled).
    Exported(Option<Result<String, String>>),
    /// An erosion of scene `scene`'s terrain `id`'s heights `from` is
    /// done: kept as the asset named, or the note to show.
    Eroded {
        scene: Id,
        id: u64,
        from: String,
        result: Result<String, String>,
    },
    /// A material ball is ready: draw again.
    Wake,
}

/// A picked file, made ready on the picker's thread.
#[derive(Debug, PartialEq)]
pub enum Picked {
    /// An SVG file's name and bytes (outlining it is quick).
    Logo { name: String, svg: Vec<u8> },
    /// A picture file's name, already decoded and kept as `asset`.
    Picture {
        name: String,
        asset: String,
        aspect: f32,
    },
    /// A heightmap for scene `scene`'s terrain `id`, already decoded,
    /// resampled to its resolution and kept as `asset`.
    Heightmap { scene: Id, id: u64, asset: String },
    /// A picture file's name, already decoded and kept as `asset`, for
    /// the material `at` (the one the pill edited when it was asked).
    Texture {
        at: TextureTarget,
        name: String,
        asset: String,
    },
    /// A model file's name, already parsed and kept as `asset`, with each
    /// part's name and material.
    Model {
        name: String,
        asset: String,
        parts: Vec<(String, Material)>,
    },
}

/// The Open picker's filters: `(name, globs)`.
const LOGO_FILTERS: [(&str, &str); 1] = [("SVG (*.svg)", "*.svg")];
const PICTURE_FILTERS: [(&str, &str); 1] = [(
    "Pictures (*.png, *.jpg, *.jpeg, *.svg)",
    "*.png *.jpg *.jpeg *.svg",
)];
const HEIGHTMAP_FILTERS: [(&str, &str); 1] =
    [("Images (*.png, *.jpg, *.jpeg)", "*.png *.jpg *.jpeg")];
const MODEL_FILTERS: [(&str, &str); 1] = [("Models (*.obj, *.glb, *.gltf)", "*.obj *.glb *.gltf")];
/// The Save PNG… picker's filters: PNG (the suggested name, and main)
/// first, then JPEG.
const SAVE_FILTERS: [(&str, &str); 2] = [
    ("PNG picture (*.png)", "*.png"),
    ("JPEG picture (*.jpg, *.jpeg)", "*.jpg *.jpeg"),
];
/// The export picker's filters; `.glb` (the suggested name) first.
const EXPORT_FILTERS: [(&str, &str); 2] =
    [("glTF binary (*.glb)", "*.glb"), ("OBJ (*.obj)", "*.obj")];

/// How often to look in while idle (notes fading, saving, the demo).
const TICK: Duration = Duration::from_millis(120);
/// Degrees the demo's `orbit` turns the view each frame.
const ORBIT_STEP: f32 = 3.0;

pub fn run(start: Start, demo: Option<String>) -> anyhow::Result<()> {
    let demo = match demo.as_deref().map(parse_demo) {
        Some(Ok(steps)) => Some(VecDeque::from(steps)),
        Some(Err(e)) => anyhow::bail!("demo: {e}"),
        None => None,
    };
    let el = EventLoop::<Msg>::with_user_event().build()?;
    let mut ed = Editor::new(Store::new(Store::default_root()));
    match start {
        Start::Gallery => {}
        Start::New => ed.new_scene_here(),
        Start::Kept(id) => {
            if let Err(e) = ed.open_kept(Id(id)) {
                ed.say(format!("That scene couldn't be opened: {e}"));
            }
        }
    }
    let proxy = el.create_proxy();
    let tell = proxy.clone();
    let saver = Saver::start(ed.store.clone(), move |e| {
        eprintln!("saf3d: couldn't keep the scene: {e}");
        let _ = tell.send_event(Msg::SaveFailed(e));
    });
    let wake = proxy.clone();
    let balls = Balls::new(move || {
        let _ = wake.send_event(Msg::Wake);
    });
    let mut app = App {
        ed,
        saver,
        proxy,
        gpu: None,
        renderer: None,
        preview: None,
        balls,
        job: None,
        ui: Default::default(),
        mods: ModifiersState::empty(),
        thumbs: HashSet::new(),
        wake_at: None,
        demo,
        waiting: None,
        bench: None,
        drawn: false,
        error: None,
    };
    // Even if the loop fails (the compositor went away), the render stops
    // and the last changes are kept before leaving; the window goes first.
    let ran = el.run_app(&mut app);
    app.stop_render();
    app.preview = None;
    app.renderer = None;
    app.gpu = None;
    if let Some(job) = app.ed.due_save(true) {
        app.saver.send(job);
    }
    let App { saver, error, .. } = app;
    saver.finish();
    ran?;
    match error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// What the demo waits for before its next step.
enum Wait {
    Until(Instant),
    /// Since this long.
    Render(Instant),
    Orbit,
}

/// The demo's scripted orbit: frames left, and how long each took (ms).
struct Bench {
    left: u32,
    times: Vec<f32>,
}

struct App {
    ed: Editor,
    saver: Saver,
    proxy: EventLoopProxy<Msg>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    preview: Option<Preview>,
    balls: Balls,
    /// The running render.
    job: Option<RenderThread>,
    /// The beads and pills last drawn (for hit tests).
    ui: crate::ui::scene::Scene<Target>,
    mods: ModifiersState,
    /// Gallery pictures already handed to the renderer.
    thumbs: HashSet<String>,
    /// When the material balls want drawing again.
    wake_at: Option<Instant>,
    demo: Option<VecDeque<Step>>,
    waiting: Option<Wait>,
    bench: Option<Bench>,
    /// A frame has been drawn (the demo starts after it).
    drawn: bool,
    error: Option<anyhow::Error>,
}

fn mods(m: ModifiersState) -> Mods {
    Mods {
        ctrl: m.control_key(),
        shift: m.shift_key(),
        alt: m.alt_key(),
    }
}

/// The editor key a winit key means, if any.
fn key_of(k: &WKey) -> Option<Key> {
    match k {
        WKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WKey::Named(NamedKey::Enter) => Some(Key::Enter),
        WKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WKey::Character(s) => s.chars().next().map(|c| Key::Char(c.to_ascii_lowercase())),
        _ => None,
    }
}

/// What a message from another thread does to the editor.
fn deliver(ed: &mut Editor, m: Msg) {
    match m {
        Msg::Frame(generation, f) => {
            ed.accept_frame(generation, f);
        }
        Msg::Saved(Some(Ok(()))) => ed.say("Saved"),
        Msg::Saved(Some(Err(e))) => ed.say(format!("Couldn't save the PNG: {e}.")),
        Msg::SaveFailed(e) => ed.say(format!("Couldn't keep the scene: {e}")),
        Msg::Opened(Some(Ok(picked))) => {
            if let Err(note) = add_picked(ed, picked) {
                ed.say(note);
            }
        }
        Msg::Opened(Some(Err(note))) => ed.say(note),
        Msg::Exported(Some(Ok(file))) => ed.say(format!("Exported {file}.")),
        Msg::Exported(Some(Err(e))) => ed.say(format!("Couldn't export: {e}")),
        Msg::Eroded {
            scene,
            id,
            from,
            result,
        } => ed.apply_erosion(&scene, id, &from, result),
        Msg::Saved(None) | Msg::Opened(None) | Msg::Exported(None) | Msg::Wake => {}
    }
}

/// On the window thread: add a picked file to the open scene (if any).
fn add_picked(ed: &mut Editor, picked: Picked) -> Result<(), String> {
    match picked {
        Picked::Logo { name, svg } => ed.add_logo(&name, &svg),
        Picked::Picture {
            name,
            asset,
            aspect,
        } => {
            ed.add_kept_picture(&name, asset, aspect);
            Ok(())
        }
        Picked::Heightmap { scene, id, asset } => {
            ed.add_heightmap(&scene, id, asset);
            Ok(())
        }
        Picked::Texture { at, name, asset } => {
            ed.set_texture_for(&at, &name, asset);
            Ok(())
        }
        Picked::Model { name, asset, parts } => {
            ed.add_model(&name, asset, &parts);
            Ok(())
        }
    }
}

/// On a worker thread: erode a copy of heights `from` (scene `scene`'s
/// terrain `id`'s when asked) and keep it; the answer for the window thread.
fn erode_job(scene: Id, id: u64, from: String, kind: ErodeKind, amount: f32, seed: u32) -> Msg {
    let result = match terrain::load(&from) {
        None => Err(MISSING_TERRAIN.to_string()),
        Some(h) => {
            let mut h = (*h).clone();
            match kind {
                ErodeKind::Water => erode::water(&mut h, amount, seed),
                ErodeKind::Thermal => erode::thermal(&mut h, amount),
            }
            terrain::keep_and_remember(h)
                .map(|(name, _)| name)
                .map_err(|e| format!("That terrain couldn't be kept: {e}"))
        }
    };
    Msg::Eroded {
        scene,
        id,
        from,
        result,
    }
}

/// On the picker's thread: a read heightmap for scene `scene`'s terrain
/// `id` of resolution `res`, decoded, resampled to `res` and kept, or the
/// heightmap note.
fn prepare_heightmap(
    (scene, id, res): (Id, u64, u32),
    file: Option<Result<(String, Vec<u8>), String>>,
) -> Option<Result<Picked, String>> {
    let bytes = match file? {
        Ok((_, b)) => b,
        Err(note) => return Some(Err(note)),
    };
    let Some(h) = terrain::Heights::from_image(&bytes) else {
        return Some(Err(CANT_OPEN_HEIGHTMAP.into()));
    };
    let h = if h.res == res { h } else { h.resample(res) };
    Some(match terrain::keep_and_remember(h) {
        Ok((asset, _)) => Ok(Picked::Heightmap { scene, id, asset }),
        Err(e) => {
            eprintln!("saf3d: couldn't keep a heightmap: {e}");
            Err(CANT_OPEN_HEIGHTMAP.into())
        }
    })
}

/// On the picker's thread: a read picture for material `at`, decoded and
/// kept, or the picture note.
fn prepare_texture(
    at: TextureTarget,
    file: Option<Result<(String, Vec<u8>), String>>,
) -> Option<Result<Picked, String>> {
    let (name, bytes) = match file? {
        Ok(f) => f,
        Err(note) => return Some(Err(note)),
    };
    Some(keep_picture(&bytes).map(|(asset, _)| {
        // Decoded into the cache here, not on the window thread's first frame.
        let _ = crate::geom::texture_of(&asset);
        Picked::Texture { at, name, asset }
    }))
}

/// On the picker's thread: make a read file ready to add. A picture is
/// decoded, kept as an asset and its geometry cached here, so the window
/// thread doesn't stall on a big photo.
fn prepare(
    kind: OpenFor,
    file: Option<Result<(String, Vec<u8>), String>>,
) -> Option<Result<Picked, String>> {
    let (name, bytes) = match file? {
        Ok(f) => f,
        Err(note) => return Some(Err(note)),
    };
    Some(match kind {
        OpenFor::Logo => Ok(Picked::Logo { name, svg: bytes }),
        OpenFor::Heightmap => unreachable!("a heightmap goes to `prepare_heightmap`"),
        OpenFor::Model => unreachable!("a model goes to `prepare_model`"),
        OpenFor::Texture => unreachable!("a texture goes to `prepare_texture`"),
        OpenFor::Picture => keep_picture(&bytes).map(|(asset, aspect)| {
            let spec = PictureSpec {
                asset: asset.clone(),
                aspect,
            };
            let _ = geom_of(&ObjectKind::Picture(spec));
            Picked::Picture {
                name,
                asset,
                aspect,
            }
        }),
    })
}

/// On the picker's thread: the picked model file read (at most
/// [`model::FILE_MAX`]), an OBJ's colours taken from the `.mtl` beside it,
/// parsed, kept and its parts cached; or the model note. None if the
/// picker was cancelled.
fn prepare_model(picked: Result<Option<PathBuf>, String>) -> Option<Result<Picked, String>> {
    let dir = match &picked {
        Ok(Some(p)) => p.parent().map(Path::to_path_buf),
        _ => None,
    };
    let (name, bytes) = match read_picked(picked, OpenFor::Model, model::FILE_MAX)? {
        Ok(f) => f,
        Err(note) => return Some(Err(note)),
    };
    let obj = Path::new(&name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("obj"));
    let bytes = match dir {
        Some(dir) if obj => model::with_mtl(&bytes, &dir),
        _ => bytes,
    };
    Some(keep_model(&name, &bytes).map(|(asset, parts)| Picked::Model { name, asset, parts }))
}

/// `path`'s bytes, refused if it's bigger than `max`.
fn read_capped(path: &Path, max: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(std::io::Error::other("too big"));
    }
    Ok(bytes)
}

/// On the picker's thread: the picked file's name and bytes (at most
/// `max`), or the note to show. None if the picker was cancelled.
fn read_picked(
    picked: Result<Option<PathBuf>, String>,
    kind: OpenFor,
    max: usize,
) -> Option<Result<(String, Vec<u8>), String>> {
    let path = match picked {
        Ok(p) => p?,
        Err(e) => {
            let what = match kind {
                OpenFor::Logo => "logo",
                OpenFor::Picture | OpenFor::Texture => "picture",
                OpenFor::Heightmap => "heightmap",
                OpenFor::Model => "model",
            };
            return Some(Err(format!("Couldn't add the {what}: {e}.")));
        }
    };
    let cant = match kind {
        OpenFor::Logo => CANT_OPEN_SVG,
        OpenFor::Picture | OpenFor::Texture => CANT_OPEN,
        OpenFor::Heightmap => CANT_OPEN_HEIGHTMAP,
        OpenFor::Model => CANT_OPEN_MODEL,
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some(read_capped(&path, max).map(|b| (name, b)).map_err(|e| {
        eprintln!("saf3d: couldn't read {}: {e}", path.display());
        cant.to_string()
    }))
}

/// On the picker's thread: export `scene` (or only object `only`, as it
/// was when Export was clicked) where the picker said, in the format its
/// extension (else the chosen filter) names. The main file's name, or
/// why not; None if the picker was cancelled.
fn export_to(
    picked: Result<Option<(PathBuf, Option<String>)>, String>,
    scene: &Scene,
    only: Option<u64>,
) -> Option<Result<String, String>> {
    let (path, filter) = match picked {
        Ok(p) => p?,
        Err(e) => return Some(Err(e)),
    };
    let (format, path) = format_for(&path, filter.as_deref());
    Some(
        export(scene, only, &path, format)
            .map(|_| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .map_err(|e| e.to_string()),
    )
}

/// The file the demo's `logo:` or `picture:` step names, as if picked.
fn demo_file(ed: &mut Editor, kind: OpenFor, path: &Path) -> Result<(), String> {
    match prepare(
        kind,
        read_picked(Ok(Some(path.to_path_buf())), kind, FILE_MAX),
    ) {
        Some(Ok(picked)) => add_picked(ed, picked),
        Some(Err(note)) => Err(note),
        None => Ok(()),
    }
}

/// On the picker's thread: write `frame` (taken when Save PNG… was
/// clicked) where the picker said, as a PNG or a JPEG by its extension
/// (else the chosen filter). None if the picker was cancelled.
fn save_picture(
    picked: Result<Option<(PathBuf, Option<String>)>, String>,
    frame: &Frame,
) -> Option<Result<(), String>> {
    let (path, filter) = match picked {
        Ok(p) => p?,
        Err(e) => return Some(Err(e)),
    };
    let (format, path) = picture_format_for(&path, filter.as_deref());
    let bytes = match format {
        PictureFormat::Png => encode_png(frame.w, frame.h, &frame.rgba),
        PictureFormat::Jpeg => encode_jpeg(frame.w, frame.h, &frame.rgba),
    };
    Some(write_atomic(&path, &bytes).map_err(|e| e.to_string()))
}

impl App {
    fn window(&self) -> Option<&Window> {
        self.gpu.as_ref().map(|g| &g.window)
    }

    fn redraw(&self) {
        if let Some(w) = self.window() {
            w.request_redraw();
        }
    }

    fn size(&self) -> (f32, f32) {
        self.window().map_or(self.ed.win, |w| {
            let s = w.scale_factor() as f32;
            let p = w.inner_size();
            (p.width as f32 / s, p.height as f32 / s)
        })
    }

    fn target(&mut self, at: (f32, f32)) -> Option<Target> {
        let win = self.size();
        self.ui = build(&self.ed, win);
        hit(&self.ui, at.0, at.1)
    }

    fn input(&mut self, i: Input, target: Option<Target>) {
        let fx = self.ed.on(i, target);
        self.effects(fx);
        self.redraw();
    }

    fn stop_render(&mut self) {
        // The thread ends by itself soon after; frames it still sends are
        // refused (the editor has moved on a generation).
        if let Some(job) = self.job.take() {
            job.stop();
        }
    }

    fn effects(&mut self, fx: Vec<Effect>) {
        for f in fx {
            match f {
                Effect::Spawn(args) => {
                    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("saf3d"));
                    if let Err(e) = std::process::Command::new(exe).args(&args).spawn() {
                        self.ed.say(format!("Couldn't open another scene: {e}"));
                    }
                }
                Effect::PickSave { name } => {
                    // The picture as it is now, at the click.
                    let Some(frame) = self.ed.render.latest.clone() else {
                        deliver(
                            &mut self.ed,
                            Msg::Saved(Some(Err("there's no render".into()))),
                        );
                        continue;
                    };
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let picked = portal::save_file("Save PNG", &name, None, &SAVE_FILTERS);
                        let _ = proxy.send_event(Msg::Saved(save_picture(picked, &frame)));
                    });
                }
                Effect::StartRender(generation, scene) => {
                    self.stop_render();
                    let proxy = self.proxy.clone();
                    self.job = Some(RenderThread::start(generation, scene, move |g, f| {
                        let _ = proxy.send_event(Msg::Frame(g, f));
                    }));
                }
                Effect::StopRender => self.stop_render(),
                Effect::ToGallery => {
                    self.stop_render();
                    if let Some(job) = self.ed.due_save(true) {
                        self.saver.send(job);
                    }
                    // The gallery reads what was just kept.
                    self.saver.flush();
                    self.ed.close_scene();
                    self.thumbs.clear();
                }
                // Drawn from `Editor::note`.
                Effect::Note(_) => {}
                Effect::Erode {
                    scene,
                    id,
                    from,
                    kind,
                    amount,
                    seed,
                } => {
                    self.ed.say(ERODING);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let m = erode_job(scene, id, from, kind, amount, seed);
                        let _ = proxy.send_event(m);
                    });
                }
                Effect::PickOpen(OpenFor::Heightmap) => {
                    // For the terrain selected now, at its resolution now.
                    let (Some(scene), Some((id, t))) =
                        (self.ed.id.clone(), self.ed.selected_terrain())
                    else {
                        continue;
                    };
                    let target = (scene, id, t.res);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let kind = OpenFor::Heightmap;
                        let picked = portal::open_file("Import a heightmap", &HEIGHTMAP_FILTERS);
                        let file = prepare_heightmap(target, read_picked(picked, kind, FILE_MAX));
                        let _ = proxy.send_event(Msg::Opened(file));
                    });
                }
                Effect::PickOpen(OpenFor::Model) => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let picked = portal::open_file("Add a model", &MODEL_FILTERS);
                        let _ = proxy.send_event(Msg::Opened(prepare_model(picked)));
                    });
                }
                Effect::PickOpen(OpenFor::Texture) => {
                    // For the material the pill edits now.
                    let Some(at) = self.ed.texture_target() else {
                        continue;
                    };
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let kind = OpenFor::Texture;
                        let picked = portal::open_file("Add a picture texture", &PICTURE_FILTERS);
                        let file = prepare_texture(at, read_picked(picked, kind, FILE_MAX));
                        let _ = proxy.send_event(Msg::Opened(file));
                    });
                }
                Effect::PickOpen(kind) => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let picked = match kind {
                            OpenFor::Logo => portal::open_file("Add a logo", &LOGO_FILTERS),
                            OpenFor::Picture => {
                                portal::open_file("Add a picture", &PICTURE_FILTERS)
                            }
                            OpenFor::Heightmap | OpenFor::Model | OpenFor::Texture => {
                                unreachable!("a heightmap, model or texture has its own picker")
                            }
                        };
                        let file = prepare(kind, read_picked(picked, kind, FILE_MAX));
                        let _ = proxy.send_event(Msg::Opened(file));
                    });
                }
                Effect::PickExport { name, only } => {
                    // The scene as it is now, at the click.
                    let Some(scene) = self.ed.scene.clone() else {
                        continue;
                    };
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let picked =
                            portal::save_file("Export model", &name, None, &EXPORT_FILTERS);
                        let _ = proxy.send_event(Msg::Exported(export_to(picked, &scene, only)));
                    });
                }
            }
        }
    }

    fn draw(&mut self) {
        let win = self.size();
        if self.ed.win != win {
            self.ed.on(Input::Resize(win), None);
        }
        self.ed.sync_view();
        let (Some(gpu), Some(renderer), Some(preview)) =
            (&self.gpu, &mut self.renderer, &mut self.preview)
        else {
            return;
        };
        let t0 = Instant::now();
        // The demo's orbit strokes a live terrain each frame, round a circle.
        if let Some(b) = &self.bench
            && self.ed.live_terrain().is_some()
        {
            let a = b.times.len() as f32 * 0.1;
            self.ed
                .stroke_at(Vec2::new(a.cos(), a.sin()) * 0.5, 1.0 / 60.0);
        } else if self.ed.hold_stroke() {
            // A held brush works every frame, not only when the pointer
            // moves: keep the frames coming until it's let go.
            gpu.window.request_redraw();
        }
        let scale = gpu.window.scale_factor() as f32;
        let size = gpu.window.inner_size();
        let phys = (size.width, size.height);
        renderer.set_scale(scale);
        renderer.clear(phys);
        let ed = &self.ed;
        if let Some(scene) = &ed.scene {
            let render = (ed.render.showing)
                .then_some(ed.render.latest.as_ref())
                .flatten()
                .map(|f| (ed.render.frames, f));
            let guide =
                (ed.look_through && render.is_none()).then(|| render_rect(win, scene.render_size));
            preview.draw(
                &renderer.gl,
                scene,
                &ed.selection(),
                &ed.view,
                win,
                phys,
                &ed.gizmo(),
                ed.hot_handle(),
                guide,
                render,
                ed.live_terrain(),
            );
            // Gallery pictures go from the renderer while a scene is open.
            self.thumbs.clear();
        }
        let now = Instant::now();
        let mut keep = HashSet::new();
        let pics = self.balls.sync(&self.ed, now);
        for p in pics.into_iter().chain(wheel::pics(&self.ed, scale)) {
            renderer.put_image(&p.key, p.version, p.w, p.h, &p.rgba);
            keep.insert(p.key);
        }
        self.wake_at = self.balls.wake_in(now).map(|d| now + d);
        if self.ed.scene.is_none() {
            for r in &self.ed.recent {
                let key = format!("recent:{}", r.id.0);
                if self.thumbs.insert(key.clone())
                    && let Some((w, h, px)) = self.ed.store.thumb(&r.id)
                {
                    // The bead is round: its middle square, not squashed.
                    let (side, px) = centre_square(w, h, &px);
                    renderer.put_image(&key, 0, side, side, &px);
                }
                keep.insert(key);
            }
        }
        renderer.keep_images(&keep);
        let ui = build(&self.ed, win);
        renderer.draw(&ui, win.0, win.1, phys);
        self.ui = ui;
        if let Some(b) = &mut self.bench {
            renderer.finish();
            b.times.push(t0.elapsed().as_secs_f32() * 1000.0);
            b.left = b.left.saturating_sub(1);
            if b.left == 0 {
                log_bench(&b.times);
                self.bench = None;
            } else {
                self.ed.view.orbit(ORBIT_STEP, 0.0);
                gpu.window.request_redraw();
            }
        }
        gpu.present();
        self.drawn = true;
    }

    /// Run demo steps until one has to wait; when the script is done, close.
    fn step_demo(&mut self, el: &ActiveEventLoop) {
        if self.demo.is_none() || !self.drawn {
            return;
        }
        loop {
            match self.waiting {
                Some(Wait::Until(t)) if Instant::now() < t => return,
                Some(Wait::Render(_)) if self.ed.render.running => return,
                Some(Wait::Orbit) if self.bench.is_some() => return,
                Some(Wait::Render(t)) => eprintln!(
                    "saf3d: demo: render finished after {:.1} s",
                    t.elapsed().as_secs_f32()
                ),
                _ => {}
            }
            self.waiting = None;
            let Some(step) = self.demo.as_mut().and_then(|d| d.pop_front()) else {
                eprintln!("saf3d: demo: done");
                self.demo = None;
                el.exit();
                return;
            };
            match step {
                Step::Wait(ms) => {
                    self.waiting = Some(Wait::Until(Instant::now() + Duration::from_millis(ms)))
                }
                Step::WaitRender => self.waiting = Some(Wait::Render(Instant::now())),
                Step::Orbit(n) => {
                    self.bench = Some(Bench {
                        left: n.max(1),
                        times: Vec::new(),
                    });
                    self.waiting = Some(Wait::Orbit);
                }
                step => match apply(&mut self.ed, &step) {
                    Ok(fx) => self.effects(fx),
                    Err(e) => eprintln!("saf3d: demo: {e}"),
                },
            }
            self.redraw();
        }
    }
}

/// Say how long the orbit's frames took.
fn log_bench(times: &[f32]) {
    let mut t = times.to_vec();
    t.sort_by(f32::total_cmp);
    let n = t.len().max(1);
    let mean = t.iter().sum::<f32>() / n as f32;
    let at = |q: f32| {
        t.get(((n as f32 * q) as usize).min(n - 1))
            .copied()
            .unwrap_or(0.0)
    };
    eprintln!(
        "saf3d: demo: orbit {} frames: mean {mean:.2} ms, median {:.2}, p95 {:.2}, worst {:.2}",
        t.len(),
        at(0.5),
        at(0.95),
        t.last().copied().unwrap_or(0.0)
    );
    let all: Vec<String> = times.iter().map(|x| format!("{x:.2}")).collect();
    eprintln!("saf3d: demo: frame ms: {}", all.join(" "));
}

impl ApplicationHandler<Msg> for App {
    fn user_event(&mut self, _el: &ActiveEventLoop, m: Msg) {
        deliver(&mut self.ed, m);
        self.redraw();
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Saf3D")
            .with_name("saf3d", "saf3d")
            .with_inner_size(LogicalSize::new(960.0, 680.0));
        let made = Gpu::create(el, attrs).and_then(|(gpu, gl)| {
            let preview = Preview::new(&gl)?;
            Ok((gpu, Renderer::new(gl)?, preview))
        });
        match made {
            Ok((gpu, renderer, preview)) => {
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
                self.renderer = Some(renderer);
                self.preview = Some(preview);
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            let showing = self
                .ed
                .note
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() < crate::editor::NOTE_FOR + TICK);
            let balls = self.wake_at.is_some_and(|t| Instant::now() >= t);
            if showing || balls {
                self.redraw();
            }
        }
        self.step_demo(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Every pass, not only on the timer: steady pointer motion keeps
        // the timer from ever running out. Cheap when nothing is due.
        if let Some(job) = self.ed.due_save(false) {
            self.saver.send(job);
        }
        let mut next = Instant::now() + TICK;
        if let Some(t) = self.wake_at {
            next = next.min(t);
        }
        el.set_control_flow(ControlFlow::WaitUntil(next));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let scale = self.window().map_or(1.0, |w| w.scale_factor()) as f32;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(gpu) = &self.gpu {
                    gpu.resize(s.width, s.height);
                }
                let win = self.size();
                self.input(Input::Resize(win), None);
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let at = (position.x as f32 / scale, position.y as f32 / scale);
                let t = self.target(at);
                self.input(Input::Move { at }, t);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => Button::Primary,
                    MouseButton::Middle => Button::Middle,
                    MouseButton::Right => Button::Secondary,
                    _ => return,
                };
                let at = self.ed.pointer;
                match state {
                    ElementState::Pressed => {
                        let t = self.target(at);
                        let mods = mods(self.mods);
                        self.input(Input::Down { at, button, mods }, t);
                    }
                    ElementState::Released => {
                        // What it's let go over (a bead dropped on a bead).
                        let t = self.target(at);
                        self.input(Input::Up { at, button }, t);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // Wheel notches zoom; touchpad pixels orbit (Shift pans,
                // Ctrl zooms): the editor decides from `pixels` and `mods`.
                let (delta, pixels) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => ((x, y), false),
                    MouseScrollDelta::PixelDelta(p) => {
                        ((p.x as f32 / scale, p.y as f32 / scale), true)
                    }
                };
                let at = self.ed.pointer;
                let t = self.target(at);
                let mods = mods(self.mods);
                self.input(
                    Input::Scroll {
                        at,
                        delta,
                        pixels,
                        mods,
                    },
                    t,
                );
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let m = mods(self.mods);
                if let Some(key) = key_of(&event.logical_key) {
                    self.input(Input::Key { key, mods: m, down }, None);
                }
                if down
                    && !m.ctrl
                    && let Some(text) = &event.text
                {
                    self.input(Input::Text(text.to_string()), None);
                }
            }
            _ => {}
        }
    }
}

// ---- The debug demo script ------------------------------------------------

/// One step of a `--demo` script (debug builds, or the `demo` feature).
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// `add:sphere` (an Add pill item, by name).
    Add(AddItem),
    /// `select:N`: the Nth object (from 0).
    Select(usize),
    /// `preset:Glass`: a built-in preset on the selected object.
    Preset(usize),
    /// `tool:sky` (`tool:none` puts the tool down).
    Tool(Option<Tool>),
    /// `material`: the selected shape's material pill.
    Material,
    /// `render:draft` (or good, best).
    Render(Quality),
    /// `wait-render`: until the render has finished.
    WaitRender,
    /// `look`: look through the camera (toggles).
    Look,
    /// `ref`: the reference scene.
    Ref,
    /// `many:N`: N mixed shapes more.
    Many(usize),
    /// `orbit:N`: orbit the view for N frames, timing each.
    Orbit(u32),
    /// `wait:MS`.
    Wait(u64),
    /// `gallery`: Back to gallery.
    Gallery,
    /// `text:Saf3D`: a new text with these words (typed in, then done).
    Text(String),
    /// `font:ser`: the selected text's font list, searching for this.
    Font(String),
    /// `logo:PATH`: a logo from this SVG, as if picked.
    Logo(PathBuf),
    /// `picture:PATH`: a picture from this file, as if picked.
    Picture(PathBuf),
    /// `move:X,Y,Z`: move the selected object by this much.
    Move(Vec3),
    /// `delete`: the Delete key.
    Delete,
    /// `export:PATH`: export the scene there, as if picked.
    Export(PathBuf),
    /// `terrain:RES`: a new Mountains terrain of this resolution, 20 × 4 ×
    /// 20 at the origin, selected.
    Terrain(u32),
    /// `stroke`: the selected terrain's heights as a stroke under way, so
    /// the preview uploads them every frame (and the orbit strokes it).
    Stroke,
    /// `stroke:raise:X,Z:N`: a whole stroke with this brush on the selected
    /// terrain, N steps of 1/60 s at object (X, Z), then kept.
    StrokeAt { brush: Brush, at: Vec2, n: u32 },
    /// `erode:water` (or thermal): press that erosion button.
    Erode(ErodeKind),
    /// `band:peaks` (or flats, cliffs): that Look row of the selected
    /// terrain.
    Band(MaterialFor),
    /// `group`: Ctrl+G on the selection.
    Group,
    /// `replicate:N`: Make copies of the selection, N copies with the
    /// Replicate pill's default step.
    Replicate(u32),
    /// `randomize` (or `randomize:SEED`, else seed 1): Scatter the
    /// selection with the Randomize pill's default amounts.
    Randomize(u32),
    /// `shift-select:N`: Shift+click the Nth object (from 0).
    ShiftSelect(usize),
    /// `gel:checker` (or any pattern, or none): that Gel chip on the
    /// selected light. (`light:spot`, `light:square` and `light:area` are
    /// [`Step::Add`].)
    Gel(Pattern),
    /// `effects:all` or `effects:none`: every effect on, or off.
    Effects(bool),
    /// `time:H`: the sky's Time of day, hours 0–24.
    Time(f32),
    /// `sky:glow` (Sun glow 1), `sky:moon`, `sky:stars` or `sky:rainbow`:
    /// turn that on.
    Sky(SkyBit),
    /// `face:AZ` or `face:AZ,PITCH`: the camera turns where it stands to
    /// look toward sky azimuth AZ (degrees; 90 is east), at PITCH degrees
    /// up if given; the view goes with it.
    Face(f32, Option<f32>),
    /// `model:PATH`: a model from this file, as if picked.
    Model(PathBuf),
    /// `texture:PATH:MAPPING`: a picture texture from this file for the
    /// material the pill edits, as if picked, then that Mapping chip
    /// (flat, box, cylinder or sphere).
    Texture(PathBuf, Mapping),
    /// `layer:PATTERN:CHANGES` or `layer:PATTERN:CHANGES:RRGGBB`: Add layer
    /// on the material the pill edits, then that Pattern and Changes chip
    /// (color, gloss, mirror, see-through or bump), and its color if given.
    Layer(Pattern, Drive, Option<Rgb>),
    /// `volume:D`: the Volume switch on (if off) for the material the pill
    /// edits, at Density D (0.01–10).
    Volume(f32),
    /// `clouds3d:on` (or off): the sky's 3D clouds. (`slab` and `clouds`
    /// are [`Step::Add`].)
    Clouds3d(bool),
    /// `combine:cuts` (or normal, joins, overlap): that Combine chip on the
    /// selected thing, which must be in a group and able to take part.
    Combine(Combine),
    /// `rock` (or `rock:SEED`): Add, then Rock (then that seed). (`blob` is
    /// [`Step::Add`].)
    Rock(Option<u32>),
    /// `tree:leafy` (conifer or palm; or `tree:KIND:SEED`): Add, then Tree,
    /// then that Kind chip (then that seed).
    Tree(TreeKind, Option<u32>),
    /// `lattice:on` (or off): the selected terrain's Symmetric lattice.
    Lattice(bool),
    /// `place:X,Z`: the selected top-level thing goes to world X, Z, raised
    /// by the top of the highest unturned top-level terrain there (else not
    /// raised). For a thing just added, which rests on y = 0, so it stands
    /// on the terrain; each `place` raises it again.
    Place(Vec2),
    /// `style:islands` (or any terrain style): that Style chip on the
    /// selected terrain, then Make new.
    Style(Style),
}

/// A sky feature a `sky:` step turns on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SkyBit {
    Glow,
    Moon,
    Stars,
    Rainbow,
}

/// The patterns a `gel:` step names.
const GELS: [Pattern; 10] = [
    Pattern::None,
    Pattern::Checker,
    Pattern::Marble,
    Pattern::Wood,
    Pattern::Stone,
    Pattern::Noise,
    Pattern::Clouds,
    Pattern::Rust,
    Pattern::Stripes,
    Pattern::Rings,
];

/// The mappings a `texture:` step names.
const MAPPINGS: [Mapping; 4] = [
    Mapping::Flat,
    Mapping::Box,
    Mapping::Cylinder,
    Mapping::Sphere,
];

/// `PATTERN:CHANGES[:RRGGBB]` of a `layer:` step.
fn parse_layer(arg: &str) -> Result<Step, String> {
    let bad = || format!("layer needs PATTERN:CHANGES or PATTERN:CHANGES:RRGGBB, not {arg:?}");
    let parts: Vec<&str> = arg.split(':').map(str::trim).collect();
    let (p, d, c) = match parts[..] {
        [p, d] => (p, d, None),
        [p, d, c] => (p, d, Some(c)),
        _ => return Err(bad()),
    };
    let pattern = GELS[1..]
        .iter()
        .copied()
        .find(|x| format!("{x:?}").eq_ignore_ascii_case(p))
        .ok_or_else(bad)?;
    let drive = match d.to_ascii_lowercase().as_str() {
        "color" | "colour" => Drive::Colour,
        "gloss" => Drive::Gloss,
        "mirror" => Drive::Mirror,
        "see-through" | "clear" => Drive::Clear,
        "bump" => Drive::Bump,
        _ => return Err(bad()),
    };
    let colour = match c.map(|c| c.trim_start_matches('#')) {
        None => None,
        Some(hex) if hex.len() == 6 => {
            Some(srgb_hex(u32::from_str_radix(hex, 16).map_err(|_| bad())?))
        }
        Some(_) => return Err(bad()),
    };
    Ok(Step::Layer(pattern, drive, colour))
}

/// A `;`-separated demo script.
fn parse_demo(script: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (name, arg) = step.split_once(':').unwrap_or((step, ""));
        let arg = arg.trim();
        let num = || -> Result<u64, String> {
            arg.parse()
                .map_err(|_| format!("{name} needs a number, not {arg:?}"))
        };
        steps.push(match name {
            "add" => Step::Add(
                AddItem::MENU
                    .into_iter()
                    .find(|i| i.label().eq_ignore_ascii_case(arg))
                    .ok_or(format!("nothing called {arg:?} to add"))?,
            ),
            "select" => Step::Select(num()? as usize),
            "preset" => Step::Preset(
                builtin_presets()
                    .iter()
                    .position(|m| m.name.eq_ignore_ascii_case(arg))
                    .ok_or(format!("no preset {arg:?}"))?,
            ),
            "tool" if arg == "none" => Step::Tool(None),
            "tool" => Step::Tool(Some(
                Tool::ALL
                    .into_iter()
                    .find(|t| t.name().eq_ignore_ascii_case(arg))
                    .ok_or(format!("no tool {arg:?}"))?,
            )),
            "material" => Step::Material,
            "render" => Step::Render(match arg {
                "" | "good" => Quality::Good,
                "draft" => Quality::Draft,
                "best" => Quality::Best,
                _ => return Err(format!("no render quality {arg:?}")),
            }),
            "wait-render" => Step::WaitRender,
            "look" => Step::Look,
            "ref" => Step::Ref,
            "many" => Step::Many(num()? as usize),
            "orbit" => Step::Orbit(num()? as u32),
            "wait" => Step::Wait(num()?),
            "gallery" => Step::Gallery,
            "delete" => Step::Delete,
            "terrain" if arg.is_empty() => Step::Add(AddItem::Terrain),
            "terrain" => Step::Terrain(num()? as u32),
            "stroke" if arg.is_empty() => Step::Stroke,
            "stroke" => parse_stroke(arg)?,
            "band" => Step::Band(
                MaterialFor::LOOK
                    .into_iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(arg))
                    .ok_or(format!("no band {arg:?}"))?
                    .0,
            ),
            "erode" => Step::Erode(match arg {
                "water" => ErodeKind::Water,
                "thermal" => ErodeKind::Thermal,
                _ => return Err(format!("erode needs water or thermal, not {arg:?}")),
            }),
            "text" => Step::Text(arg.to_string()),
            "font" => Step::Font(arg.to_string()),
            "logo" | "picture" | "export" | "model" if arg.is_empty() => {
                return Err(format!("{name} needs a file"));
            }
            "model" => Step::Model(PathBuf::from(arg)),
            "group" => Step::Group,
            "replicate" => match num()? {
                n @ 1.. if n <= MAX_COPIES as u64 => Step::Replicate(n as u32),
                _ => return Err(format!("replicate needs 1 to {MAX_COPIES} copies")),
            },
            "randomize" if arg.is_empty() => Step::Randomize(1),
            "randomize" => Step::Randomize(num()? as u32),
            "shift-select" => Step::ShiftSelect(num()? as usize),
            "light" => Step::Add(match arg {
                "spot" => AddItem::SpotLight,
                "square" => AddItem::SquareLight,
                "area" => AddItem::AreaLight,
                _ => return Err(format!("light needs spot, square or area, not {arg:?}")),
            }),
            "gel" => Step::Gel(
                GELS.into_iter()
                    .find(|p| format!("{p:?}").eq_ignore_ascii_case(arg))
                    .ok_or(format!("no gel {arg:?}"))?,
            ),
            "effects" => Step::Effects(match arg {
                "all" => true,
                "none" => false,
                _ => return Err(format!("effects needs all or none, not {arg:?}")),
            }),
            "time" => match arg.parse::<f32>() {
                Ok(h) if (0.0..=24.0).contains(&h) => Step::Time(h),
                _ => return Err(format!("time needs hours 0 to 24, not {arg:?}")),
            },
            "sky" => Step::Sky(match arg {
                "glow" => SkyBit::Glow,
                "moon" => SkyBit::Moon,
                "stars" => SkyBit::Stars,
                "rainbow" => SkyBit::Rainbow,
                _ => {
                    return Err(format!(
                        "sky needs glow, moon, stars or rainbow, not {arg:?}"
                    ));
                }
            }),
            "face" => {
                let bad = || format!("face needs AZ or AZ,PITCH, not {arg:?}");
                let v: Vec<f32> = arg
                    .split(',')
                    .map(|n| n.trim().parse())
                    .collect::<Result<_, _>>()
                    .map_err(|_| bad())?;
                match v[..] {
                    [az] => Step::Face(az, None),
                    [az, pitch] => Step::Face(az, Some(pitch)),
                    _ => return Err(bad()),
                }
            }
            "texture" => {
                let bad = || format!("texture needs PATH:MAPPING, not {arg:?}");
                let (path, m) = arg.rsplit_once(':').ok_or_else(bad)?;
                let mapping = MAPPINGS
                    .into_iter()
                    .find(|x| format!("{x:?}").eq_ignore_ascii_case(m.trim()))
                    .ok_or_else(bad)?;
                if path.trim().is_empty() {
                    return Err(bad());
                }
                Step::Texture(PathBuf::from(path.trim()), mapping)
            }
            "layer" => parse_layer(arg)?,
            "volume" => match arg.parse::<f32>() {
                Ok(d) if (0.01..=10.0).contains(&d) => Step::Volume(d),
                _ => return Err(format!("volume needs a density 0.01 to 10, not {arg:?}")),
            },
            "slab" => Step::Add(AddItem::Shape(Shape::Slab)),
            "clouds" => Step::Add(AddItem::Shape(Shape::CloudPlane)),
            "clouds3d" => Step::Clouds3d(match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("clouds3d needs on or off, not {arg:?}")),
            }),
            "combine" => Step::Combine(match arg {
                "normal" => Combine::Normal,
                "cuts" => Combine::Cuts,
                "joins" => Combine::Joins,
                "overlap" => Combine::KeepsOverlap,
                _ => {
                    return Err(format!(
                        "combine needs normal, cuts, joins or overlap, not {arg:?}"
                    ));
                }
            }),
            "blob" => Step::Add(AddItem::Shape(Shape::Blob { strength: 1.0 })),
            "rock" if arg.is_empty() => Step::Rock(None),
            "rock" => Step::Rock(Some(num()? as u32)),
            "tree" => {
                let bad = || format!("tree needs leafy, conifer or palm (then :SEED), not {arg:?}");
                let (k, seed) = match arg.split_once(':') {
                    Some((k, n)) => (k, Some(n.trim().parse().map_err(|_| bad())?)),
                    None => (arg, None),
                };
                let kind = match k.trim() {
                    "leafy" => TreeKind::Leafy,
                    "conifer" => TreeKind::Conifer,
                    "palm" => TreeKind::Palm,
                    _ => return Err(bad()),
                };
                Step::Tree(kind, seed)
            }
            "style" => Step::Style(
                Style::ALL
                    .into_iter()
                    .find(|x| format!("{x:?}").eq_ignore_ascii_case(arg))
                    .ok_or(format!("no terrain style {arg:?}"))?,
            ),
            "lattice" => Step::Lattice(match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("lattice needs on or off, not {arg:?}")),
            }),
            "place" => {
                let bad = || format!("place needs X,Z, not {arg:?}");
                let v: Vec<f32> = arg
                    .split(',')
                    .map(|n| n.trim().parse())
                    .collect::<Result<_, _>>()
                    .map_err(|_| bad())?;
                match v[..] {
                    [x, z] => Step::Place(Vec2::new(x, z)),
                    _ => return Err(bad()),
                }
            }
            "export" => Step::Export(PathBuf::from(arg)),
            "logo" => Step::Logo(PathBuf::from(arg)),
            "picture" => Step::Picture(PathBuf::from(arg)),
            "move" => {
                let v: Vec<f32> = arg
                    .split(',')
                    .map(|n| n.trim().parse())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("move needs X,Y,Z, not {arg:?}"))?;
                match v[..] {
                    [x, y, z] => Step::Move(Vec3::new(x, y, z)),
                    _ => return Err(format!("move needs X,Y,Z, not {arg:?}")),
                }
            }
            _ => return Err(format!("unknown demo step {step:?}")),
        });
    }
    Ok(steps)
}

/// `brush:X,Z:N` of a `stroke:` step.
fn parse_stroke(arg: &str) -> Result<Step, String> {
    let bad = || format!("stroke needs BRUSH:X,Z:N, not {arg:?}");
    let mut parts = arg.split(':').map(str::trim);
    let (Some(b), Some(xz), Some(n), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let brush = Brush::ALL
        .into_iter()
        .find(|x| format!("{x:?}").eq_ignore_ascii_case(b))
        .ok_or_else(bad)?;
    let (x, z) = xz.split_once(',').ok_or_else(bad)?;
    let num = |v: &str| v.trim().parse::<f32>().map_err(|_| bad());
    Ok(Step::StrokeAt {
        brush,
        at: Vec2::new(num(x)?, num(z)?),
        n: n.parse().map_err(|_| bad())?,
    })
}

/// A click on `t`, as the editor would get it.
fn click(ed: &mut Editor, t: Target) -> Vec<Effect> {
    let at = ed.pointer;
    let mut fx = ed.on(
        Input::Down {
            at,
            button: Button::Primary,
            mods: Mods::default(),
        },
        Some(t),
    );
    fx.extend(ed.on(
        Input::Up {
            at,
            button: Button::Primary,
        },
        None,
    ));
    fx
}

/// Carry out a step that takes no time; the editor's effects come back.
fn apply(ed: &mut Editor, step: &Step) -> Result<Vec<Effect>, String> {
    if ed.scene.is_none() {
        ed.new_scene_here();
    }
    Ok(match step {
        Step::Add(item) => click(ed, Target::Add(*item)),
        Step::Select(n) => {
            let id = ed
                .scene
                .as_ref()
                .and_then(|s| s.objects.get(*n))
                .ok_or(format!("no object {n}"))?
                .id;
            click(ed, Target::Object(id))
        }
        Step::Preset(i) => click(ed, Target::Control(Control::Preset(*i))),
        Step::Tool(t) => {
            ed.set_tool(*t);
            Vec::new()
        }
        Step::Material => {
            let id = ed.selected.ok_or("material: nothing selected")?;
            click(ed, Target::ObjectMenu(id, ObjectAction::EditMaterial))
        }
        Step::Render(q) => {
            if let Some(s) = &mut ed.scene {
                s.quality = *q;
            }
            ed.on(
                Input::Key {
                    key: Key::Char('r'),
                    mods: Mods {
                        ctrl: true,
                        ..Mods::default()
                    },
                    down: true,
                },
                None,
            )
        }
        Step::Look => click(ed, Target::Control(Control::LookThrough)),
        Step::Ref => {
            let scene = crate::trace::reference_scene();
            ed.view = View::from_camera(&scene.camera);
            ed.scene = Some(scene);
            ed.selected = None;
            Vec::new()
        }
        Step::Many(n) => {
            if let Some(s) = &mut ed.scene {
                add_many(s, *n);
            }
            Vec::new()
        }
        Step::Gallery => click(ed, Target::SceneMenu(SceneAction::Gallery)),
        Step::Text(words) => {
            let mut fx = click(ed, Target::Add(AddItem::Text));
            fx.extend(click(ed, Target::Control(Control::TextEdit)));
            fx.extend(ed.on(Input::Text(words.clone()), None));
            fx.extend(ed.on(
                Input::Key {
                    key: Key::Enter,
                    mods: Mods::default(),
                    down: true,
                },
                None,
            ));
            fx
        }
        Step::Font(query) => {
            ed.selected.ok_or("font: nothing selected")?;
            let mut fx = click(ed, Target::Control(Control::Font));
            fx.extend(ed.on(Input::Text(query.clone()), None));
            fx
        }
        Step::Logo(path) => {
            demo_file(ed, OpenFor::Logo, path)?;
            Vec::new()
        }
        Step::Picture(path) => {
            demo_file(ed, OpenFor::Picture, path)?;
            Vec::new()
        }
        Step::Move(by) => {
            let id = ed.selected.ok_or("move: nothing selected")?;
            if let Some(o) = ed.scene.as_mut().and_then(|s| s.get_mut(id)) {
                o.at.pos += *by;
            }
            Vec::new()
        }
        Step::Export(path) => {
            let scene = ed.scene.clone().ok_or("export: no scene")?;
            let done = export_to(Ok(Some((path.clone(), None))), &scene, None);
            eprintln!("saf3d: demo: export {}: {done:?}", path.display());
            deliver(ed, Msg::Exported(done));
            Vec::new()
        }
        Step::Delete => ed.on(
            Input::Key {
                key: Key::Delete,
                mods: Mods::default(),
                down: true,
            },
            None,
        ),
        Step::Terrain(res) => {
            let h = crate::terrain::generate::generate(Style::Mountains, *res, 0.5, 1);
            let asset = crate::terrain::keep(&h).map_err(|e| format!("terrain: {e}"))?;
            let s = ed.scene.as_mut().ok_or("terrain: no scene")?;
            let at = Transform {
                size: Vec3::new(20.0, 4.0, 20.0),
                ..Transform::default()
            };
            let kind = ObjectKind::Terrain(TerrainSpec::new(asset, h.res));
            ed.selected = Some(s.add(kind, at, Default::default()));
            Vec::new()
        }
        Step::Stroke => {
            let id = ed.selected.ok_or("stroke: nothing selected")?;
            if ed.selected_terrain().is_none() {
                return Err("stroke: not a terrain".into());
            }
            if !ed.begin_stroke(id) {
                return Err("stroke: heights missing".into());
            }
            Vec::new()
        }
        Step::StrokeAt { brush, at, n } => {
            let (id, _) = ed.selected_terrain().ok_or("stroke: not a terrain")?;
            let fx = click(ed, Target::Control(Control::TerrainBrush(*brush)));
            if !ed.begin_stroke(id) {
                return Err("stroke: heights missing".into());
            }
            for _ in 0..*n {
                ed.stroke_at(*at, 1.0 / 60.0);
            }
            ed.end_stroke();
            fx
        }
        Step::Erode(kind) => {
            ed.selected_terrain().ok_or("erode: not a terrain")?;
            let c = match kind {
                ErodeKind::Water => Control::WaterErode,
                ErodeKind::Thermal => Control::ThermalErode,
            };
            click(ed, Target::Control(c))
        }
        Step::Band(which) => click(ed, Target::Control(Control::Look(*which))),
        Step::Group => ed.on(
            Input::Key {
                key: Key::Char('g'),
                mods: Mods {
                    ctrl: true,
                    ..Mods::default()
                },
                down: true,
            },
            None,
        ),
        Step::Replicate(n) => {
            ed.replicate = Replicate {
                copies: *n,
                ..Replicate::default()
            };
            click(ed, Target::Control(Control::MakeCopies))
        }
        Step::Randomize(seed) => {
            ed.scatter.seed = *seed;
            click(ed, Target::Control(Control::Scatter))
        }
        Step::ShiftSelect(n) => {
            let id = ed
                .scene
                .as_ref()
                .and_then(|s| s.objects.get(*n))
                .ok_or(format!("no object {n}"))?
                .id;
            let (at, t) = (ed.pointer, Some(Target::Object(id)));
            let shift = Mods {
                shift: true,
                ..Mods::default()
            };
            let mut fx = ed.on(
                Input::Down {
                    at,
                    button: Button::Primary,
                    mods: shift,
                },
                t,
            );
            fx.extend(ed.on(
                Input::Up {
                    at,
                    button: Button::Primary,
                },
                None,
            ));
            fx
        }
        Step::Gel(p) => click(ed, Target::Control(Control::Gel(*p))),
        Step::Effects(on) => {
            let fx = &mut ed.scene.as_mut().ok_or("effects: no scene")?.effects;
            fx.soft_shadows = *on;
            fx.blurred_reflections = *on;
            fx.depth_blur = *on;
            fx.sky_light = *on;
            Vec::new()
        }
        Step::Time(h) => {
            ed.set_number(Control::TimeOfDay, *h);
            Vec::new()
        }
        Step::Sky(bit) => {
            let sky = &mut ed.scene.as_mut().ok_or("sky: no scene")?.sky;
            match bit {
                SkyBit::Glow => sky.glow = 1.0,
                SkyBit::Moon => sky.moon = true,
                SkyBit::Stars => sky.stars = true,
                SkyBit::Rainbow => sky.rainbow = true,
            }
            Vec::new()
        }
        Step::Face(az, pitch) => {
            let cam = &mut ed.scene.as_mut().ok_or("face: no scene")?.camera;
            // Camera yaw 0 looks along −z, sky azimuth 0 is +z.
            cam.yaw = (180.0 - az).rem_euclid(360.0);
            if let Some(p) = pitch {
                cam.pitch = p.clamp(-89.0, 89.0);
            }
            ed.view = View::from_camera(cam);
            Vec::new()
        }
        Step::Model(path) => {
            match prepare_model(Ok(Some(path.clone()))) {
                Some(Ok(picked)) => add_picked(ed, picked)?,
                Some(Err(note)) => return Err(note),
                None => {}
            }
            Vec::new()
        }
        Step::Texture(path, mapping) => {
            let at = ed.texture_target().ok_or("texture: no material selected")?;
            let file = read_picked(Ok(Some(path.clone())), OpenFor::Texture, FILE_MAX);
            match prepare_texture(at, file) {
                Some(Ok(picked)) => add_picked(ed, picked)?,
                Some(Err(note)) => return Err(note),
                None => {}
            }
            click(ed, Target::Control(Control::TextureMapping(*mapping)))
        }
        Step::Layer(pattern, drive, colour) => {
            let n = |ed: &Editor| ed.edited_material().map(|m| m.layers.len());
            let before = n(ed).ok_or("layer: no material selected")?;
            let mut fx = click(ed, Target::Control(Control::LayerAdd));
            if n(ed) != Some(before + 1) {
                return Err(format!("layer: already {MAX_LAYERS} layers"));
            }
            fx.extend(click(
                ed,
                Target::Control(Control::LayerPattern(before, *pattern)),
            ));
            fx.extend(click(
                ed,
                Target::Control(Control::LayerDrive(before, *drive)),
            ));
            if let Some(c) = colour {
                let (id, which) = (ed.selected, ed.material_for);
                let layer = ed
                    .scene
                    .as_mut()
                    .zip(id)
                    .and_then(|(s, id)| s.get_mut(id))
                    .and_then(|o| band_mut(o, which))
                    .and_then(|m| m.layers.get_mut(before));
                if let Some(l) = layer {
                    l.colour = *c;
                }
            }
            fx
        }
        Step::Volume(density) => {
            if !ed.volume_editable() {
                return Err("volume: nothing selected that can hold one".into());
            }
            let mut fx = Vec::new();
            if ed.edited_material().is_some_and(|m| m.volume.is_none()) {
                fx = click(ed, Target::Control(Control::Volume));
            }
            ed.set_number(Control::VolumeDensity, *density);
            fx
        }
        Step::Clouds3d(on) => {
            ed.scene.as_mut().ok_or("clouds3d: no scene")?.sky.clouds3d = *on;
            Vec::new()
        }
        Step::Combine(c) => {
            let id = ed.selected.ok_or("combine: nothing selected")?;
            let s = ed.scene.as_ref().ok_or("combine: no scene")?;
            if !crate::trace::csg::combinable(s, id) {
                return Err("combine: not a part of a group that can take part".into());
            }
            click(ed, Target::Control(Control::Combine(*c)))
        }
        Step::Rock(seed) => {
            let fx = click(ed, Target::Add(AddItem::Rock));
            if let Some(n) = seed {
                ed.new_rock_with(*n);
            }
            fx
        }
        Step::Tree(kind, seed) => {
            let mut fx = click(ed, Target::Add(AddItem::Tree));
            fx.extend(click(ed, Target::Control(Control::TreeKind(*kind))));
            if let Some(n) = seed {
                ed.new_tree_with(*n);
            }
            fx
        }
        Step::Lattice(on) => {
            ed.selected_terrain().ok_or("lattice: not a terrain")?;
            click(ed, Target::Control(Control::Lattice(*on)))
        }
        Step::Style(st) => {
            ed.selected_terrain().ok_or("style: not a terrain")?;
            let mut fx = click(ed, Target::Control(Control::TerrainStyle(*st)));
            fx.extend(click(ed, Target::Control(Control::MakeNew)));
            fx
        }
        Step::Place(xz) => {
            let id = ed.selected.ok_or("place: nothing selected")?;
            let s = ed.scene.as_mut().ok_or("place: no scene")?;
            let lift = ground_under(s, *xz, id);
            let o = s.get_mut(id).ok_or("place: nothing selected")?;
            if o.parent.is_some() {
                return Err("place: not a top-level thing".into());
            }
            o.at.pos = Vec3::new(xz.x, o.at.pos.y + lift, xz.y);
            Vec::new()
        }
        Step::WaitRender | Step::Orbit(_) | Step::Wait(_) => Vec::new(),
    })
}

/// The top of the highest unturned top-level terrain at world `xz` (not
/// `except`), else 0 (the ground's height).
fn ground_under(s: &Scene, xz: Vec2, except: u64) -> f32 {
    s.objects
        .iter()
        .filter(|o| o.id != except && o.parent.is_none() && o.at.turn == Vec3::ZERO)
        .filter_map(|o| {
            let ObjectKind::Terrain(t) = &o.kind else {
                return None;
            };
            let m = s.world_matrix(o.id);
            let p = m.inverse().transform_point3(Vec3::new(xz.x, 0.0, xz.y));
            if p.x.abs() > 1.0 || p.z.abs() > 1.0 {
                return None;
            }
            let h = terrain::load(&t.heights)?.sample(p.x, p.z);
            Some(m.transform_point3(Vec3::new(p.x, h, p.z)).y)
        })
        .reduce(f32::max)
        .unwrap_or(0.0)
}

/// Add `n` mixed shapes with mixed presets in rows (for speed checks).
fn add_many(scene: &mut Scene, n: usize) {
    const SHAPES: [Shape; 8] = [
        Shape::Sphere,
        Shape::Cube,
        Shape::Cylinder,
        Shape::Cone,
        Shape::Torus { minor: 0.3 },
        Shape::Pyramid,
        Shape::Disc,
        Shape::Square,
    ];
    let presets = builtin_presets();
    for i in 0..n {
        let (row, col) = ((i / 10) as f32, (i % 10) as f32);
        let at = Transform {
            pos: Vec3::new((col - 4.5) * 2.5, 1.0, -row * 2.5),
            turn: Vec3::new(0.0, i as f32 * 17.0, 0.0),
            size: Vec3::splat(0.8),
        };
        let kind = ObjectKind::Shape(SHAPES[i % SHAPES.len()]);
        scene.add(kind, at, presets[i % presets.len()].clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::terrain_edit::{CANT_OPEN_HEIGHTMAP, MISSING_TERRAIN},
        scene::Brush,
    };
    use crate::{
        editor::{AddItem, Input, Mods, Target, Tool},
        io::{png::decode_png, store::Store},
        scene::{ObjectKind, Shape, presets::builtin_presets},
    };
    use glam::Vec2;
    use winit::keyboard::{NamedKey, SmolStr};

    fn ed() -> (Editor, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        let mut e = Editor::new(Store::new(d.path().join("data")));
        e.new_scene_here();
        (e, d)
    }

    fn frame(done: bool) -> Frame {
        Frame {
            w: 4,
            h: 2,
            rgba: vec![200; 4 * 2 * 4],
            pass: 1,
            passes: 1,
            progress: if done { 1.0 } else { 0.5 },
            done,
        }
    }

    fn render(e: &mut Editor) -> u64 {
        let fx = e.on(
            Input::Key {
                key: Key::Char('r'),
                mods: Mods {
                    ctrl: true,
                    ..Mods::default()
                },
                down: true,
            },
            None,
        );
        match fx.iter().find(|f| matches!(f, Effect::StartRender(..))) {
            Some(Effect::StartRender(g, _)) => *g,
            _ => panic!("no render started: {fx:?}"),
        }
    }

    fn click(e: &mut Editor, t: Target) -> Vec<Effect> {
        let mut fx = e.on(
            Input::Down {
                at: (0.0, 0.0),
                button: crate::editor::Button::Primary,
                mods: Mods::default(),
            },
            Some(t),
        );
        fx.extend(e.on(
            Input::Up {
                at: (0.0, 0.0),
                button: crate::editor::Button::Primary,
            },
            None,
        ));
        fx
    }

    #[test]
    fn winit_keys_map_to_editor_keys() {
        let ch = |s: &str| WKey::Character(SmolStr::new(s));
        assert_eq!(key_of(&ch("z")), Some(Key::Char('z')));
        // Shift gives a capital; shortcuts want lower case.
        assert_eq!(key_of(&ch("Z")), Some(Key::Char('z')));
        assert_eq!(key_of(&ch("k")), Some(Key::Char('k')));
        for (n, k) in [
            (NamedKey::Delete, Key::Delete),
            (NamedKey::Backspace, Key::Backspace),
            (NamedKey::Enter, Key::Enter),
            (NamedKey::Escape, Key::Escape),
        ] {
            assert_eq!(key_of(&WKey::Named(n)), Some(k));
        }
        assert_eq!(key_of(&WKey::Named(NamedKey::F5)), None);
        assert_eq!(key_of(&WKey::Named(NamedKey::Space)), None);
    }

    #[test]
    fn msg_frame_routes_through_accept() {
        let (mut e, _d) = ed();
        let g = render(&mut e);
        e.due_save(true);
        deliver(&mut e, Msg::Frame(g, frame(false)));
        assert!(e.render.latest.is_some() && e.render.running);
        assert_eq!(e.render.frames, 1);
        deliver(&mut e, Msg::Frame(g, frame(true)));
        assert!(!e.render.running);
        // Through `accept_frame`: the finished frame is the next save's thumb.
        let job = e.due_save(true).expect("a finished render is kept");
        assert_eq!(job.thumb.map(|f| (f.w, f.h)), Some((4, 2)));
        // A frame of an older render is refused.
        let g2 = render(&mut e);
        deliver(&mut e, Msg::Frame(g2 - 1, frame(true)));
        assert!(e.render.latest.is_none() && e.render.running);
    }

    #[test]
    fn pick_save_suggests_scene_name_png() {
        let (mut e, d) = ed();
        e.scene.as_mut().unwrap().name = "Beach".into();
        let g = render(&mut e);
        deliver(&mut e, Msg::Frame(g, frame(true)));
        let fx = click(&mut e, Target::SceneMenu(SceneAction::SavePng));
        assert!(
            fx.contains(&Effect::PickSave {
                name: "Beach.png".into()
            }),
            "{fx:?}"
        );
        // The picker's answer: the frame's PNG, written whole.
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let path = out.join("Beach.png");
        let f = e.render.latest.clone().unwrap();
        let png = Some("PNG picture (*.png)".to_string());
        deliver(
            &mut e,
            Msg::Saved(save_picture(Ok(Some((path.clone(), png))), &f)),
        );
        assert_eq!(e.note.as_ref().unwrap().0, "Saved");
        let (w, h, px) = decode_png(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((w, h, px), (4, 2, frame(true).rgba));
        let names: Vec<_> = std::fs::read_dir(&out).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "no temp file left");
        // The JPEG filter, chosen, with the suggested name kept: a JPEG,
        // named `.jpg`.
        e.note = None;
        let jpg = Some("JPEG picture (*.jpg, *.jpeg)".to_string());
        deliver(
            &mut e,
            Msg::Saved(save_picture(Ok(Some((path.clone(), jpg))), &f)),
        );
        assert_eq!(e.note.as_ref().unwrap().0, "Saved");
        let bytes = std::fs::read(out.join("Beach.jpg")).unwrap();
        assert_eq!(&bytes[..3], [0xFF, 0xD8, 0xFF]);
        let mut dec = zune_jpeg::JpegDecoder::new(&bytes);
        dec.decode_headers().unwrap();
        let info = dec.info().unwrap();
        assert_eq!((info.width, info.height), (4, 2));
        let names: Vec<_> = std::fs::read_dir(&out).unwrap().flatten().collect();
        assert_eq!(names.len(), 2, "Beach.png and Beach.jpg, no temp file");
        // A `.jpg` name with no filter is a JPEG too.
        let named = out.join("Named.JPG");
        deliver(
            &mut e,
            Msg::Saved(save_picture(Ok(Some((named.clone(), None))), &f)),
        );
        assert_eq!(&std::fs::read(&named).unwrap()[..3], [0xFF, 0xD8, 0xFF]);
        // Cancelled: nothing written, nothing said.
        e.note = None;
        deliver(&mut e, Msg::Saved(save_picture(Ok(None), &f)));
        assert!(e.note.is_none());
        // The picker offers PNG (the suggested name) first, then JPEG.
        assert_eq!(
            SAVE_FILTERS,
            [
                ("PNG picture (*.png)", "*.png"),
                ("JPEG picture (*.jpg, *.jpeg)", "*.jpg *.jpeg")
            ]
        );
    }

    #[test]
    fn png_suggestion_uses_new_name_and_is_safe() {
        let (mut e, _d) = ed();
        e.scene.as_mut().unwrap().name = "a/b\\c\u{7}d".into();
        let g = render(&mut e);
        deliver(&mut e, Msg::Frame(g, frame(true)));
        let fx = click(&mut e, Target::SceneMenu(SceneAction::SavePng));
        assert!(
            fx.contains(&Effect::PickSave {
                name: "a_b_c_d.png".into()
            }),
            "{fx:?}"
        );
    }

    #[test]
    fn save_picture_failures_are_said() {
        let (mut e, d) = ed();
        let f = frame(true);
        // No picker at all.
        deliver(
            &mut e,
            Msg::Saved(save_picture(Err("there's no file picker".into()), &f)),
        );
        assert_eq!(
            e.note.as_ref().unwrap().0,
            "Couldn't save the PNG: there's no file picker."
        );
        // A folder that isn't there.
        e.note = None;
        let path = d.path().join("gone").join("x.png");
        deliver(
            &mut e,
            Msg::Saved(save_picture(Ok(Some((path.clone(), None))), &f)),
        );
        assert!(
            e.note
                .as_ref()
                .unwrap()
                .0
                .starts_with("Couldn't save the PNG: ")
        );
        assert!(!path.exists());
    }

    #[test]
    fn demo_script_parses() {
        let glass = builtin_presets()
            .iter()
            .position(|m| m.name == "Glass")
            .unwrap();
        assert_eq!(
            parse_demo(
                "add:sphere; select:2;preset:Glass;tool:sky;material;render:draft;\
                 wait-render;look;ref;many:100;orbit:120;wait:500;gallery"
            )
            .unwrap(),
            vec![
                Step::Add(AddItem::Shape(Shape::Sphere)),
                Step::Select(2),
                Step::Preset(glass),
                Step::Tool(Some(Tool::Sky)),
                Step::Material,
                Step::Render(Quality::Draft),
                Step::WaitRender,
                Step::Look,
                Step::Ref,
                Step::Many(100),
                Step::Orbit(120),
                Step::Wait(500),
                Step::Gallery,
            ]
        );
        assert_eq!(
            parse_demo("add:torus").unwrap(),
            vec![Step::Add(AddItem::Shape(Shape::Torus { minor: 0.3 }))]
        );
        assert!(parse_demo("fly").is_err());
        assert!(parse_demo("preset:Bryce").is_err());
        assert!(parse_demo("add:teapot").is_err());
        assert!(parse_demo("many:x").is_err());
        assert_eq!(
            parse_demo("terrain:512;stroke").unwrap(),
            vec![Step::Terrain(512), Step::Stroke]
        );
        assert!(parse_demo("terrain:big").is_err());
    }

    #[test]
    fn demo_steps_drive_the_editor() {
        let (mut e, _d) = ed();
        let n = e.scene.as_ref().unwrap().objects.len();
        apply(&mut e, &Step::Add(AddItem::Shape(Shape::Cube))).unwrap();
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), n + 1);
        let cube = s.objects[n].id;
        apply(&mut e, &Step::Select(n)).unwrap();
        assert_eq!(e.selected, Some(cube));
        let glass = builtin_presets().iter().position(|m| m.name == "Glass");
        apply(&mut e, &Step::Preset(glass.unwrap())).unwrap();
        assert_eq!(e.scene.as_ref().unwrap().objects[n].material.name, "Glass");
        apply(&mut e, &Step::Material).unwrap();
        assert!(e.material_open && e.tool_open);
        apply(&mut e, &Step::Tool(Some(Tool::Sky))).unwrap();
        assert_eq!(e.tool, Some(Tool::Sky));
        apply(&mut e, &Step::Look).unwrap();
        assert!(e.look_through);
        let fx = apply(&mut e, &Step::Render(Quality::Draft)).unwrap();
        assert!(fx.iter().any(|f| matches!(f, Effect::StartRender(_, s)
            if s.quality == Quality::Draft)));
        apply(&mut e, &Step::Ref).unwrap();
        assert_eq!(e.scene, Some(crate::trace::reference_scene()));
        assert!(e.selected.is_none());
        assert!(apply(&mut e, &Step::Select(999)).is_err());
        let fx = apply(&mut e, &Step::Gallery).unwrap();
        assert!(fx.contains(&Effect::ToGallery), "{fx:?}");
        // Steps that need a scene make one.
        e.close_scene();
        apply(&mut e, &Step::Many(100)).unwrap();
        assert!(e.scene.is_some());
    }

    #[test]
    fn demo_text_step() {
        let (mut e, _d) = ed();
        let n = e.scene.as_ref().unwrap().objects.len();
        apply(&mut e, &Step::Text("Saf3D".into())).unwrap();
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), n + 1);
        match &s.objects[n].kind {
            ObjectKind::Text(t) => assert_eq!(t.text, "Saf3D"),
            k => panic!("not a text: {k:?}"),
        }
        assert_eq!(e.selected, Some(s.objects[n].id));
        assert!(e.typing.is_none(), "typing is done");
        // One undo step for the add, one for the words.
        e.undo();
        e.undo();
        assert_eq!(e.scene.as_ref().unwrap().objects.len(), n);
    }

    #[test]
    fn demo_terrain_then_stroke_goes_live() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        assert!(apply(&mut e, &Step::Stroke).is_err(), "nothing selected");
        apply(&mut e, &Step::Terrain(128)).unwrap();
        let id = e.selected.unwrap();
        let o = e.scene.as_ref().unwrap().get(id).unwrap();
        assert!(matches!(&o.kind, ObjectKind::Terrain(t) if t.res == 128));
        assert!(e.live_terrain().is_none());
        apply(&mut e, &Step::Stroke).unwrap();
        assert_eq!(e.live_terrain().map(|(i, h)| (i, h.res)), Some((id, 128)));
    }

    #[test]
    fn demo_terrain_steps_parse() {
        assert_eq!(
            parse_demo(
                "terrain; stroke:raise:0.2,-0.5:30; erode:water; erode:thermal; \
                 terrain:512; stroke"
            )
            .unwrap(),
            vec![
                Step::Add(AddItem::Terrain),
                Step::StrokeAt {
                    brush: Brush::Raise,
                    at: Vec2::new(0.2, -0.5),
                    n: 30
                },
                Step::Erode(ErodeKind::Water),
                Step::Erode(ErodeKind::Thermal),
                Step::Terrain(512),
                Step::Stroke,
            ]
        );
        assert_eq!(
            parse_demo("band:Peaks").unwrap(),
            vec![Step::Band(MaterialFor::Peaks)]
        );
        assert_eq!(
            parse_demo("stroke:Roughen:0,0:1").unwrap(),
            vec![Step::StrokeAt {
                brush: Brush::Roughen,
                at: Vec2::ZERO,
                n: 1
            }]
        );
        for bad in [
            "stroke:paint:0,0:3",
            "stroke:raise:0:3",
            "stroke:raise:0,0",
            "stroke:raise:0,0:x",
            "erode",
            "erode:wind",
            "band:sky",
            "terrain:big",
        ] {
            assert!(parse_demo(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn demo_stroke_and_erode_steps_drive_the_editor() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        let fx = apply(&mut e, &Step::Erode(ErodeKind::Water));
        assert!(fx.is_err(), "no terrain selected");
        apply(&mut e, &Step::Add(AddItem::Terrain)).unwrap();
        let t = e.selected_terrain().unwrap().1.clone();
        let before = crate::terrain::load(&t.heights).unwrap();
        let lower = Step::StrokeAt {
            brush: Brush::Lower,
            at: Vec2::ZERO,
            n: 10,
        };
        apply(&mut e, &lower).unwrap();
        assert!(e.live_terrain().is_none(), "the stroke is kept");
        let t = e.selected_terrain().unwrap().1.clone();
        assert_eq!(t.brush, Brush::Lower);
        let after = crate::terrain::load(&t.heights).unwrap();
        assert!(after.sample(0.0, 0.0) < before.sample(0.0, 0.0));
        apply(&mut e, &Step::Band(MaterialFor::Peaks)).unwrap();
        assert!(e.material_open && e.material_for == MaterialFor::Peaks);
        let fx = apply(&mut e, &Step::Erode(ErodeKind::Thermal)).unwrap();
        assert!(
            matches!(&fx[..], [Effect::Erode { kind: ErodeKind::Thermal, from, .. }]
                if *from == t.heights),
            "{fx:?}"
        );
    }

    #[test]
    fn erosion_is_worked_off_the_window_and_lands() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        apply(&mut e, &Step::Add(AddItem::Terrain)).unwrap();
        let (id, t) = e.selected_terrain().map(|(i, t)| (i, t.clone())).unwrap();
        let sc = e.id.clone().unwrap();
        let m = erode_job(sc.clone(), id, t.heights.clone(), ErodeKind::Water, 1.0, 1);
        let Msg::Eroded {
            result: Ok(asset), ..
        } = &m
        else {
            panic!("{m:?}")
        };
        let asset = asset.clone();
        assert_ne!(asset, t.heights);
        deliver(&mut e, m);
        assert_eq!(e.selected_terrain().unwrap().1.heights, asset);
        e.undo();
        assert_eq!(e.selected_terrain().unwrap().1.heights, t.heights);
        // Heights that can't be read: the missing-terrain note, no change.
        let m = erode_job(sc, id, "nope.png".into(), ErodeKind::Thermal, 0.5, 1);
        deliver(&mut e, m);
        assert_eq!(e.note.as_ref().unwrap().0, MISSING_TERRAIN);
        assert_eq!(e.selected_terrain().unwrap().1.heights, t.heights);
    }

    #[test]
    fn heightmaps_are_kept_at_the_terrains_resolution() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        apply(&mut e, &Step::Add(AddItem::Terrain)).unwrap();
        let (id, t) = e.selected_terrain().map(|(i, t)| (i, t.clone())).unwrap();
        let file = |name: &str, b: &[u8]| Some(Ok((name.to_string(), b.to_vec())));
        // 300 x 200, left dark, right light: kept 256 a side (the terrain's).
        let rgba: Vec<u8> = (0..300 * 200)
            .flat_map(|i| {
                let v = if i % 300 < 150 { 20 } else { 230 };
                [v, v, v, 255]
            })
            .collect();
        let png = crate::io::png::encode_png(300, 200, &rgba);
        let sc = e.id.clone().unwrap();
        let ready = prepare_heightmap((sc.clone(), id, t.res), file("Hills.png", &png));
        let Some(Ok(Picked::Heightmap {
            scene,
            id: to,
            asset,
        })) = &ready
        else {
            panic!("{ready:?}")
        };
        assert_eq!((scene, *to), (&sc, id));
        let h = crate::terrain::load(asset).unwrap();
        assert_eq!(h.res, t.res);
        assert!(h.sample(-0.9, 0.0) < 0.2 && h.sample(0.9, 0.0) > 0.8);
        let asset = asset.clone();
        deliver(&mut e, Msg::Opened(ready));
        let now = e.selected_terrain().unwrap().1;
        assert_eq!((now.heights.as_str(), now.res), (asset.as_str(), t.res));
        // A bad file: the heightmap note, worked out on the picker's thread.
        let bad = prepare_heightmap((sc.clone(), id, t.res), file("x.png", b"nope"));
        assert_eq!(bad, Some(Err(CANT_OPEN_HEIGHTMAP.into())));
        deliver(&mut e, Msg::Opened(bad));
        assert_eq!(e.note.as_ref().unwrap().0, CANT_OPEN_HEIGHTMAP);
        // Cancelled: nothing.
        assert_eq!(prepare_heightmap((sc, id, t.res), None), None);
        assert_eq!(HEIGHTMAP_FILTERS[0].0, "Images (*.png, *.jpg, *.jpeg)");
    }

    #[test]
    fn demo_steps_for_stage_2_parse() {
        assert_eq!(
            parse_demo(
                "text:Saf3D; font:ser; logo:/a/b.svg; picture:/c.png; move:1,0,-2.5; delete; \
                 export:/d/e.glb"
            )
            .unwrap(),
            vec![
                Step::Text("Saf3D".into()),
                Step::Font("ser".into()),
                Step::Logo(PathBuf::from("/a/b.svg")),
                Step::Picture(PathBuf::from("/c.png")),
                Step::Move(Vec3::new(1.0, 0.0, -2.5)),
                Step::Delete,
                Step::Export(PathBuf::from("/d/e.glb")),
            ]
        );
        assert!(parse_demo("move:1,2").is_err());
        assert!(parse_demo("logo:").is_err());
        assert!(parse_demo("export:").is_err());
    }

    #[test]
    fn demo_font_and_move_steps() {
        let (mut e, _d) = ed();
        apply(&mut e, &Step::Text("Hi".into())).unwrap();
        apply(&mut e, &Step::Font("ser".into())).unwrap();
        assert_eq!(e.font_search.as_ref().unwrap().query, "ser");
        let id = e.selected.unwrap();
        let before = e.scene.as_ref().unwrap().get(id).unwrap().at.pos;
        apply(&mut e, &Step::Move(Vec3::new(1.0, 0.0, -2.0))).unwrap();
        let after = e.scene.as_ref().unwrap().get(id).unwrap().at.pos;
        assert!((after - before - Vec3::new(1.0, 0.0, -2.0)).length() < 1e-5);
        // Delete is the font search's backspace while the list is open.
        apply(&mut e, &Step::Delete).unwrap();
        assert_eq!(e.font_search.as_ref().unwrap().query, "se");
        e.font_search = None;
        apply(&mut e, &Step::Delete).unwrap();
        assert!(e.scene.as_ref().unwrap().get(id).is_none());
    }

    const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="8"/></svg>"#;

    #[test]
    fn picked_files_are_read_with_a_cap() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("My logo.svg");
        std::fs::write(&p, SVG).unwrap();
        assert_eq!(
            read_picked(Ok(Some(p.clone())), OpenFor::Logo, 1 << 20),
            Some(Ok(("My logo.svg".into(), SVG.to_vec())))
        );
        // Cancelled: nothing.
        assert_eq!(read_picked(Ok(None), OpenFor::Logo, 1 << 20), None);
        // Too big, or unreadable: the "can't open" note for that kind.
        assert_eq!(
            read_picked(Ok(Some(p.clone())), OpenFor::Logo, 10),
            Some(Err("Saf3D can't open that SVG.".into()))
        );
        assert_eq!(
            read_picked(Ok(Some(p.clone())), OpenFor::Picture, 10),
            Some(Err("Saf3D can't open that picture.".into()))
        );
        assert_eq!(
            read_picked(
                Ok(Some(d.path().join("gone.png"))),
                OpenFor::Picture,
                1 << 20
            ),
            Some(Err("Saf3D can't open that picture.".into()))
        );
        // A file exactly at the cap is fine.
        assert!(matches!(
            read_picked(Ok(Some(p)), OpenFor::Logo, SVG.len()),
            Some(Ok(_))
        ));
        // No picker.
        assert_eq!(
            read_picked(
                Err("there's no file picker".into()),
                OpenFor::Picture,
                1 << 20
            ),
            Some(Err(
                "Couldn't add the picture: there's no file picker.".into()
            ))
        );
        assert_eq!(FILE_MAX, 32 << 20);
    }

    #[test]
    fn opened_files_add_logos_and_pictures() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        let n = e.scene.as_ref().unwrap().objects.len();
        let file = |name: &str, b: &[u8]| Some(Ok((name.to_string(), b.to_vec())));
        deliver(
            &mut e,
            Msg::Opened(prepare(OpenFor::Logo, file("Star.svg", SVG))),
        );
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), n + 1);
        assert!(matches!(s.objects[n].kind, ObjectKind::Logo(_)));
        assert_eq!(s.objects[n].name, "Star");
        // A picture is decoded and kept on the picker's thread; the window
        // thread only adds it.
        let png = crate::io::png::encode_png(3, 2, &[200u8; 3 * 2 * 4]);
        let ready = prepare(OpenFor::Picture, file("Photo.png", &png));
        let Some(Ok(Picked::Picture { asset, aspect, .. })) = &ready else {
            panic!("{ready:?}")
        };
        assert!(crate::io::assets::path(asset).is_some());
        assert!((aspect - 1.5).abs() < 1e-6);
        deliver(&mut e, Msg::Opened(ready));
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), n + 2);
        assert!(matches!(s.objects[n + 1].kind, ObjectKind::Picture(_)));
        assert_eq!(s.objects[n + 1].name, "Photo");
        // A bad picture: the note, worked out on the picker's thread.
        let bad = prepare(OpenFor::Picture, file("x.png", b"nope"));
        assert_eq!(bad, Some(Err("Saf3D can't open that picture.".into())));
        deliver(&mut e, Msg::Opened(bad));
        assert_eq!(e.note.as_ref().unwrap().0, "Saf3D can't open that picture.");
        assert_eq!(e.scene.as_ref().unwrap().objects.len(), n + 2);
        // A bad logo: the editor's note.
        e.note = None;
        deliver(
            &mut e,
            Msg::Opened(prepare(OpenFor::Logo, file("x.svg", b"nope"))),
        );
        assert_eq!(e.note.as_ref().unwrap().0, "Saf3D can't open that SVG.");
        // A note from reading is passed on.
        e.note = None;
        let note = Some(Err("Saf3D can't open that SVG.".to_string()));
        deliver(&mut e, Msg::Opened(prepare(OpenFor::Logo, note)));
        assert_eq!(e.note.as_ref().unwrap().0, "Saf3D can't open that SVG.");
        // Cancelled: nothing said. Back at the gallery: nothing added.
        e.note = None;
        deliver(&mut e, Msg::Opened(prepare(OpenFor::Logo, None)));
        assert!(e.note.is_none());
        e.close_scene();
        deliver(
            &mut e,
            Msg::Opened(prepare(OpenFor::Logo, file("Star.svg", SVG))),
        );
        assert!(e.scene.is_none() && e.note.is_none());
    }

    #[test]
    fn export_writes_and_notes() {
        let (mut e, d) = ed();
        let scene = e.scene.clone().unwrap();
        // The extension decides; the note names the main file.
        let p = d.path().join("Beach.glb");
        let r = export_to(Ok(Some((p.clone(), None))), &scene, None);
        assert_eq!(r, Some(Ok("Beach.glb".into())));
        let glb = std::fs::read(&p).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        // No extension: the OBJ filter makes it an OBJ.
        let p = d.path().join("Beach");
        let r = export_to(Ok(Some((p, Some("OBJ (*.obj)".into())))), &scene, None);
        assert_eq!(r, Some(Ok("Beach.obj".into())));
        assert!(d.path().join("Beach.obj").is_file());
        assert!(d.path().join("Beach.mtl").is_file());
        deliver(&mut e, Msg::Exported(r));
        assert_eq!(e.note.as_ref().unwrap().0, "Exported Beach.obj.");
        // Only the ground: nothing to export.
        let ground = scene.objects[0].id;
        let r = export_to(
            Ok(Some((d.path().join("g.glb"), None))),
            &scene,
            Some(ground),
        );
        deliver(&mut e, Msg::Exported(r));
        assert_eq!(
            e.note.as_ref().unwrap().0,
            "Couldn't export: there's nothing to export"
        );
        assert!(!d.path().join("g.glb").exists());
        // Cancelled: nothing said.
        e.note = None;
        deliver(&mut e, Msg::Exported(export_to(Ok(None), &scene, None)));
        assert!(e.note.is_none());
        // No picker.
        deliver(
            &mut e,
            Msg::Exported(export_to(
                Err("there's no file picker".into()),
                &scene,
                None,
            )),
        );
        assert_eq!(
            e.note.as_ref().unwrap().0,
            "Couldn't export: there's no file picker"
        );
    }

    #[test]
    fn demo_export_step() {
        let (mut e, d) = ed();
        let p = d.path().join("Scene.glb");
        apply(&mut e, &Step::Export(p.clone())).unwrap();
        assert!(p.is_file());
        assert_eq!(e.note.as_ref().unwrap().0, "Exported Scene.glb.");
    }

    #[test]
    fn pick_export_suggests_glb_with_both_filters() {
        let (mut e, _d) = ed();
        e.scene.as_mut().unwrap().name = "Beach".into();
        let fx = click(&mut e, Target::SceneMenu(SceneAction::ExportModel));
        assert!(
            fx.contains(&Effect::PickExport {
                name: "Beach.glb".into(),
                only: None
            }),
            "{fx:?}"
        );
        assert_eq!(
            EXPORT_FILTERS,
            [("glTF binary (*.glb)", "*.glb"), ("OBJ (*.obj)", "*.obj")]
        );
        assert_eq!(LOGO_FILTERS, [("SVG (*.svg)", "*.svg")]);
        assert_eq!(
            PICTURE_FILTERS,
            [(
                "Pictures (*.png, *.jpg, *.jpeg, *.svg)",
                "*.png *.jpg *.jpeg *.svg"
            )]
        );
    }

    #[test]
    fn many_adds_mixed_shapes() {
        let mut s = crate::scene::new_scene();
        let n = s.objects.len();
        add_many(&mut s, 100);
        assert_eq!(s.objects.len(), n + 100);
        let added = &s.objects[n..];
        let kinds: std::collections::HashSet<_> = added
            .iter()
            .map(|o| match &o.kind {
                ObjectKind::Shape(sh) => format!("{sh:?}"),
                _ => "other".into(),
            })
            .collect();
        assert!(kinds.len() >= 6, "{kinds:?}");
        let mats: std::collections::HashSet<_> =
            added.iter().map(|o| o.material.name.clone()).collect();
        assert!(mats.len() >= 10);
        // No two in the same place.
        for (i, a) in added.iter().enumerate() {
            for b in &added[i + 1..] {
                assert!(a.at.pos.distance(b.at.pos) > 1.0);
            }
        }
    }

    #[test]
    fn demo_stage4a_steps_parse() {
        assert_eq!(
            parse_demo(
                "group; replicate:4; randomize; randomize:7; shift-select:3; light:spot; \
                 light:square; light:area; gel:checker; effects:all; effects:none; time:17.5; \
                 sky:glow; sky:moon; sky:stars; sky:rainbow; face:90; face:270,15; \
                 model:/m/Boat.glb"
            )
            .unwrap(),
            vec![
                Step::Group,
                Step::Replicate(4),
                Step::Randomize(1),
                Step::Randomize(7),
                Step::ShiftSelect(3),
                Step::Add(AddItem::SpotLight),
                Step::Add(AddItem::SquareLight),
                Step::Add(AddItem::AreaLight),
                Step::Gel(Pattern::Checker),
                Step::Effects(true),
                Step::Effects(false),
                Step::Time(17.5),
                Step::Sky(SkyBit::Glow),
                Step::Sky(SkyBit::Moon),
                Step::Sky(SkyBit::Stars),
                Step::Sky(SkyBit::Rainbow),
                Step::Face(90.0, None),
                Step::Face(270.0, Some(15.0)),
                Step::Model(PathBuf::from("/m/Boat.glb")),
            ]
        );
        for bad in [
            "replicate:0",
            "replicate:101",
            "replicate:x",
            "light:point",
            "light:",
            "gel:plaid",
            "effects:some",
            "time:25",
            "time:dusk",
            "sky:sun",
            "face:x",
            "face:1,2,3",
            "model:",
            "shift-select:x",
        ] {
            assert!(parse_demo(bad).is_err(), "{bad} parsed");
        }
    }

    #[test]
    fn demo_stage4a_steps_drive_the_editor() {
        crate::io::assets::test_dir();
        let (mut e, d) = ed();
        // The new scene: ground, then the chrome sphere.
        apply(&mut e, &Step::Select(1)).unwrap();
        let sphere = e.selected.unwrap();
        apply(&mut e, &Step::Replicate(3)).unwrap();
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), 5);
        let step = crate::editor::scene_tools::Replicate::default().step.pos;
        let last = s.objects[4].at.pos - s.get(sphere).unwrap().at.pos;
        assert!((last - step * 3.0).length() < 1e-4, "{last}");
        for n in 2..5 {
            apply(&mut e, &Step::ShiftSelect(n)).unwrap();
        }
        assert_eq!(e.selection().len(), 4);
        let before: Vec<Vec3> = (1..5)
            .map(|i| e.scene.as_ref().unwrap().objects[i].at.pos)
            .collect();
        apply(&mut e, &Step::Randomize(3)).unwrap();
        let s = e.scene.as_ref().unwrap();
        assert!((1..5).all(|i| s.objects[i].at.pos != before[i - 1]));
        apply(&mut e, &Step::Group).unwrap();
        let s = e.scene.as_ref().unwrap();
        let g = e.selected.unwrap();
        assert_eq!(s.get(g).unwrap().kind, ObjectKind::Group);
        assert_eq!(s.objects.iter().filter(|o| o.parent == Some(g)).count(), 4);
        // Shift-select toggles back out.
        apply(&mut e, &Step::ShiftSelect(0)).unwrap();
        apply(&mut e, &Step::ShiftSelect(0)).unwrap();
        assert_eq!(e.selection(), vec![g]);

        // Lights, and a gel on the selected one.
        apply(&mut e, &Step::Add(AddItem::SpotLight)).unwrap();
        apply(&mut e, &Step::Gel(Pattern::Checker)).unwrap();
        let sel = |e: &Editor| {
            let s = e.scene.as_ref().unwrap();
            s.get(e.selected.unwrap()).unwrap().kind.clone()
        };
        let lamp = match sel(&e) {
            ObjectKind::Light(l) => l,
            k => panic!("{k:?}"),
        };
        assert_eq!(lamp.shape, crate::scene::LampShape::SPOT);
        assert_eq!(lamp.gel.unwrap().pattern, Pattern::Checker);
        apply(&mut e, &Step::Add(AddItem::AreaLight)).unwrap();
        assert!(matches!(
            sel(&e),
            ObjectKind::Light(l) if l.shape == crate::scene::LampShape::AREA
        ));

        // Effects, time of day and the sky's switches.
        apply(&mut e, &Step::Effects(true)).unwrap();
        let fx = &e.scene.as_ref().unwrap().effects;
        assert!(fx.soft_shadows && fx.blurred_reflections && fx.depth_blur && fx.sky_light);
        apply(&mut e, &Step::Effects(false)).unwrap();
        assert_eq!(
            e.scene.as_ref().unwrap().effects,
            crate::scene::Effects::default()
        );
        apply(&mut e, &Step::Time(18.0)).unwrap();
        let sky = &e.scene.as_ref().unwrap().sky;
        assert_eq!(sky.time, Some(18.0));
        assert!(sky.sun_elevation.abs() < 1e-3);
        for b in [SkyBit::Glow, SkyBit::Moon, SkyBit::Stars, SkyBit::Rainbow] {
            apply(&mut e, &Step::Sky(b)).unwrap();
        }
        let sky = &e.scene.as_ref().unwrap().sky;
        assert!(sky.glow > 0.0 && sky.moon && sky.stars && sky.rainbow);

        // Face: the camera turns in place toward that sky azimuth.
        let pos = e.scene.as_ref().unwrap().camera.pos;
        apply(&mut e, &Step::Face(90.0, Some(10.0))).unwrap();
        let cam = &e.scene.as_ref().unwrap().camera;
        assert_eq!(cam.pos, pos);
        let f = cam.forward();
        assert!(f.x > 0.95 && f.z.abs() < 1e-4 && f.y > 0.0, "{f}");
        assert_eq!(e.view.yaw, cam.yaw);

        // A model, as if picked: its .mtl beside it is read.
        let obj = d.path().join("Red tri.obj");
        std::fs::write(
            &obj,
            "mtllib tri.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl Red\nf 1 2 3\n",
        )
        .unwrap();
        std::fs::write(d.path().join("tri.mtl"), "newmtl Red\nKd 1 0 0\n").unwrap();
        let n = e.scene.as_ref().unwrap().objects.len();
        apply(&mut e, &Step::Model(obj)).unwrap();
        let s = e.scene.as_ref().unwrap();
        assert_eq!(s.objects.len(), n + 2);
        assert_eq!(s.objects[n].kind, ObjectKind::Group);
        assert_eq!(s.objects[n].name, "Red tri");
        assert_eq!(s.objects[n + 1].material.colour, [1.0, 0.0, 0.0]);
        assert_eq!(e.note.as_ref().unwrap().0, "Imported 1 part.");
        let gone = d.path().join("gone.glb");
        assert_eq!(
            apply(&mut e, &Step::Model(gone)),
            Err("Saf3D can't open that model.".into())
        );
    }

    /// M1: the picker's thread decodes the texture into the cache, so the
    /// preview's first frame doesn't decode it on the window thread.
    #[test]
    fn texture_picker_warms_the_texture_cache() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        apply(&mut e, &Step::Select(1)).unwrap();
        apply(&mut e, &Step::Material).unwrap();
        let at = e.texture_target().unwrap();
        // Its own pixels, so its own asset.
        let px: Vec<u8> = (0..5 * 3 * 4).map(|i| (i * 7 + 13) as u8).collect();
        let png = crate::io::png::encode_png(5, 3, &px);
        let ready = prepare_texture(at, Some(Ok(("Warm.png".into(), png))));
        let Some(Ok(Picked::Texture { asset, .. })) = &ready else {
            panic!("{ready:?}")
        };
        // Gone from disk, it is still there: decoded already.
        std::fs::remove_file(crate::io::assets::path(asset).unwrap()).unwrap();
        let pic = crate::geom::texture_of(asset).expect("decoded on the picker's thread");
        assert_eq!((pic.w, pic.h), (5, 3));
    }

    #[test]
    fn texture_picker_keeps_the_picture_for_its_target() {
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        let file = |name: &str, b: &[u8]| Some(Ok((name.to_string(), b.to_vec())));
        // The sphere's material pill asks for a picture.
        apply(&mut e, &Step::Select(1)).unwrap();
        let sphere = e.selected.unwrap();
        apply(&mut e, &Step::Material).unwrap();
        let at = e.texture_target().unwrap();
        // Decoded and kept on the picker's thread, for that target.
        let png = crate::io::png::encode_png(3, 2, &[200u8; 3 * 2 * 4]);
        let ready = prepare_texture(at.clone(), file("Bricks.png", &png));
        let Some(Ok(Picked::Texture {
            at: got,
            name,
            asset,
        })) = &ready
        else {
            panic!("{ready:?}")
        };
        assert_eq!((got, name.as_str()), (&at, "Bricks.png"));
        assert!(crate::io::assets::path(asset).is_some());
        // The ground is selected by the time it lands: still the sphere's.
        apply(&mut e, &Step::Select(0)).unwrap();
        deliver(&mut e, Msg::Opened(ready));
        let s = e.scene.as_ref().unwrap();
        let t = s.get(sphere).unwrap().material.texture.clone().unwrap();
        assert_eq!(t.name, "Bricks");
        assert_eq!(s.objects[0].material.texture, None);
        // A bad picture: the picture note. Cancelled: nothing.
        let bad = prepare_texture(at.clone(), file("x.png", b"nope"));
        assert_eq!(bad, Some(Err(CANT_OPEN.into())));
        deliver(&mut e, Msg::Opened(bad));
        assert_eq!(e.note.as_ref().unwrap().0, CANT_OPEN);
        assert_eq!(prepare_texture(at.clone(), None), None);
        // Another scene open when it lands: dropped.
        e.close_scene();
        e.new_scene_here();
        let late = prepare_texture(at, file("Wood.png", &png));
        deliver(&mut e, Msg::Opened(late));
        let s = e.scene.as_ref().unwrap();
        assert!(s.objects.iter().all(|o| o.material.texture.is_none()));
        assert_eq!(read_picked(Ok(None), OpenFor::Texture, 1), None);
    }

    #[test]
    fn demo_stage4b_steps_parse() {
        assert_eq!(
            parse_demo(
                "texture:/p/a:b.png:sphere; layer:marble:color; layer:stripes:see-through; \
                 layer:wood:mirror:#ffc850; volume:0.5; slab; clouds; clouds3d:on; clouds3d:off"
            )
            .unwrap(),
            vec![
                Step::Texture(PathBuf::from("/p/a:b.png"), Mapping::Sphere),
                Step::Layer(Pattern::Marble, Drive::Colour, None),
                Step::Layer(Pattern::Stripes, Drive::Clear, None),
                Step::Layer(Pattern::Wood, Drive::Mirror, Some(srgb_hex(0xffc850))),
                Step::Volume(0.5),
                Step::Add(AddItem::Shape(Shape::Slab)),
                Step::Add(AddItem::Shape(Shape::CloudPlane)),
                Step::Clouds3d(true),
                Step::Clouds3d(false),
            ]
        );
        for bad in [
            "texture:",
            "texture:/p.png",
            "texture:/p.png:tube",
            "layer:marble",
            "layer:none:color",
            "layer:marble:shine",
            "layer:marble:color:zz",
            "layer:marble:color:ffc850:1",
            "volume:x",
            "volume:0",
            "volume:11",
            "clouds3d:maybe",
        ] {
            assert!(parse_demo(bad).is_err(), "{bad} parsed");
        }
    }

    #[test]
    fn demo_stage4b_steps_drive_the_editor() {
        crate::io::assets::test_dir();
        let (mut e, d) = ed();
        let mat = |e: &Editor| {
            let s = e.scene.as_ref().unwrap();
            s.get(e.selected.unwrap()).unwrap().material.clone()
        };
        // A picture texture on the chrome sphere, sphere-mapped.
        apply(&mut e, &Step::Select(1)).unwrap();
        let png = d.path().join("Bricks.png");
        std::fs::write(&png, crate::io::png::encode_png(2, 2, &[90u8; 16])).unwrap();
        apply(&mut e, &Step::Texture(png, Mapping::Sphere)).unwrap();
        let t = mat(&e).texture.unwrap();
        assert_eq!((t.name.as_str(), t.mapping), ("Bricks", Mapping::Sphere));
        let gone = d.path().join("gone.png");
        assert_eq!(
            apply(&mut e, &Step::Texture(gone, Mapping::Flat)),
            Err(CANT_OPEN.into())
        );
        // Layers, each added last; the colour if given.
        apply(&mut e, &Step::Layer(Pattern::Marble, Drive::Colour, None)).unwrap();
        let gold = srgb_hex(0xffc850);
        let l = Step::Layer(Pattern::Wood, Drive::Mirror, Some(gold));
        apply(&mut e, &l).unwrap();
        let ls = mat(&e).layers;
        assert_eq!(ls.len(), 2);
        assert_eq!(
            (ls[0].pattern, ls[0].drives),
            (Pattern::Marble, Drive::Colour)
        );
        assert_eq!(
            (ls[1].pattern, ls[1].drives),
            (Pattern::Wood, Drive::Mirror)
        );
        assert_eq!(ls[1].colour, gold);
        apply(&mut e, &l).unwrap();
        apply(&mut e, &l).unwrap();
        assert!(apply(&mut e, &l).is_err(), "a fifth layer");
        // A volume of that density.
        apply(&mut e, &Step::Volume(0.4)).unwrap();
        assert_eq!(mat(&e).volume.unwrap().density, 0.4);
        apply(&mut e, &Step::Volume(2.0)).unwrap();
        assert_eq!(mat(&e).volume.unwrap().density, 2.0);
        apply(&mut e, &Step::Select(0)).unwrap();
        assert!(apply(&mut e, &Step::Volume(1.0)).is_err(), "the ground");
        // Slab and clouds, and the sky's 3D clouds.
        for (step, shape) in [("slab", Shape::Slab), ("clouds", Shape::CloudPlane)] {
            let st = &parse_demo(step).unwrap()[0];
            apply(&mut e, st).unwrap();
            let s = e.scene.as_ref().unwrap();
            let o = s.get(e.selected.unwrap()).unwrap();
            assert_eq!(o.kind, ObjectKind::Shape(shape));
        }
        apply(&mut e, &Step::Clouds3d(true)).unwrap();
        assert!(e.scene.as_ref().unwrap().sky.clouds3d);
        apply(&mut e, &Step::Clouds3d(false)).unwrap();
        assert!(!e.scene.as_ref().unwrap().sky.clouds3d);
    }

    #[test]
    fn demo_stage4c_steps_parse() {
        use crate::scene::{Combine, TreeKind};
        assert_eq!(
            parse_demo(
                "combine:normal; combine:cuts; combine:joins; combine:overlap; blob; rock; \
                 rock:7; tree:leafy; tree:conifer; tree:palm:9; lattice:on; lattice:off; \
                 place:3,-4.5; style:islands"
            )
            .unwrap(),
            vec![
                Step::Combine(Combine::Normal),
                Step::Combine(Combine::Cuts),
                Step::Combine(Combine::Joins),
                Step::Combine(Combine::KeepsOverlap),
                Step::Add(AddItem::Shape(Shape::Blob { strength: 1.0 })),
                Step::Rock(None),
                Step::Rock(Some(7)),
                Step::Tree(TreeKind::Leafy, None),
                Step::Tree(TreeKind::Conifer, None),
                Step::Tree(TreeKind::Palm, Some(9)),
                Step::Lattice(true),
                Step::Lattice(false),
                Step::Place(Vec2::new(3.0, -4.5)),
                Step::Style(Style::Islands),
            ]
        );
        for bad in [
            "combine:",
            "combine:minus",
            "rock:x",
            "tree",
            "tree:oak",
            "tree:palm:x",
            "tree:palm:1:2",
            "lattice:yes",
            "place:1",
            "place:1,2,3",
            "style:moon",
        ] {
            assert!(parse_demo(bad).is_err(), "{bad} parsed");
        }
    }

    #[test]
    fn demo_stage4c_steps_drive_the_editor() {
        use crate::scene::{Combine, RockSpec, TreeKind};
        crate::io::assets::test_dir();
        let (mut e, _d) = ed();
        let sel = |e: &Editor| {
            let s = e.scene.as_ref().unwrap();
            s.get(e.selected.unwrap()).unwrap().clone()
        };
        // The sphere and a cube, grouped: [ground, group, sphere, cube].
        apply(&mut e, &Step::Add(AddItem::Shape(Shape::Cube))).unwrap();
        apply(&mut e, &Step::Select(1)).unwrap();
        apply(&mut e, &Step::ShiftSelect(2)).unwrap();
        apply(&mut e, &Step::Group).unwrap();
        assert_eq!(sel(&e).kind, ObjectKind::Group);
        assert!(
            apply(&mut e, &Step::Combine(Combine::Cuts)).is_err(),
            "a top-level group"
        );
        apply(&mut e, &Step::Select(3)).unwrap();
        apply(&mut e, &Step::Combine(Combine::Cuts)).unwrap();
        assert_eq!(sel(&e).combine, Combine::Cuts);
        apply(&mut e, &Step::Select(2)).unwrap();
        apply(&mut e, &Step::Combine(Combine::KeepsOverlap)).unwrap();
        assert_eq!(sel(&e).combine, Combine::KeepsOverlap);
        apply(&mut e, &Step::Select(0)).unwrap();
        assert!(apply(&mut e, &Step::Combine(Combine::Joins)).is_err());
        // A blob, rocks and trees.
        apply(&mut e, &parse_demo("blob").unwrap()[0]).unwrap();
        assert_eq!(
            sel(&e).kind,
            ObjectKind::Shape(Shape::Blob { strength: 1.0 })
        );
        apply(&mut e, &Step::Rock(None)).unwrap();
        assert_eq!(sel(&e).kind, ObjectKind::Rock(RockSpec::default()));
        apply(&mut e, &Step::Rock(Some(7))).unwrap();
        assert!(matches!(sel(&e).kind, ObjectKind::Rock(r) if r.seed == 7));
        apply(&mut e, &Step::Tree(TreeKind::Palm, Some(9))).unwrap();
        let ObjectKind::Tree(t) = sel(&e).kind else {
            panic!("not a tree")
        };
        assert_eq!((t.kind, t.seed), (TreeKind::Palm, 9));
        apply(&mut e, &Step::Tree(TreeKind::Conifer, None)).unwrap();
        let ObjectKind::Tree(t) = sel(&e).kind else {
            panic!("not a tree")
        };
        assert_eq!((t.kind, t.seed), (TreeKind::Conifer, 1));
        assert!(apply(&mut e, &Step::Lattice(true)).is_err(), "a tree");
        // Standing on the terrain under it.
        let tree = e.selected.unwrap();
        let y0 = sel(&e).at.pos.y;
        apply(&mut e, &Step::Terrain(128)).unwrap();
        let ObjectKind::Terrain(spec) = sel(&e).kind else {
            panic!("not a terrain")
        };
        assert!(apply(&mut e, &Step::Style(Style::Islands)).is_ok());
        let ObjectKind::Terrain(isle) = sel(&e).kind else {
            panic!("not a terrain")
        };
        assert_eq!(isle.style, Style::Islands);
        assert_ne!(isle.heights, spec.heights, "made new");
        apply(&mut e, &Step::Lattice(true)).unwrap();
        assert!(matches!(sel(&e).kind, ObjectKind::Terrain(t) if t.symmetric));
        apply(&mut e, &Step::Lattice(false)).unwrap();
        assert!(matches!(sel(&e).kind, ObjectKind::Terrain(t) if !t.symmetric));
        e.selected = Some(tree);
        let h = |x: f32, z: f32| {
            terrain::load(&isle.heights)
                .unwrap()
                .sample(x / 20.0, z / 20.0)
                * 4.0
        };
        // Off the terrain: not raised. On it: raised by its height there.
        apply(&mut e, &Step::Place(Vec2::new(30.0, 0.0))).unwrap();
        assert_eq!(sel(&e).at.pos, Vec3::new(30.0, y0, 0.0));
        apply(&mut e, &Step::Place(Vec2::new(2.0, 3.0))).unwrap();
        assert!(h(2.0, 3.0) > 0.01);
        let p = sel(&e).at.pos;
        assert!(
            (p - Vec3::new(2.0, y0 + h(2.0, 3.0), 3.0)).length() < 1e-4,
            "{p}"
        );
        // A terrain below y = 0 lowers it.
        let land = e.scene.as_ref().unwrap().objects.last().unwrap().id;
        e.selected = Some(land);
        apply(&mut e, &Step::Move(Vec3::new(0.0, -10.0, 0.0))).unwrap();
        e.selected = Some(tree);
        apply(&mut e, &Step::Place(Vec2::new(2.0, 3.0))).unwrap();
        let p2 = sel(&e).at.pos;
        assert!((p2.y - (p.y + h(2.0, 3.0) - 10.0)).abs() < 1e-4, "{p2}");
    }

    #[test]
    fn model_picker_reads_beside_and_caps_at_64_mb() {
        crate::io::assets::test_dir();
        let (mut e, d) = ed();
        let obj = d.path().join("Tri.OBJ");
        std::fs::write(
            &obj,
            "mtllib t.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl Blue\nf 1 2 3\n",
        )
        .unwrap();
        std::fs::write(d.path().join("t.mtl"), "newmtl Blue\nKd 0 0 1\n").unwrap();
        let ready = prepare_model(Ok(Some(obj)));
        let Some(Ok(Picked::Model { name, parts, .. })) = &ready else {
            panic!("{ready:?}")
        };
        assert_eq!(name, "Tri.OBJ");
        assert_eq!(parts[0].1.colour, [0.0, 0.0, 1.0]);
        let n = e.scene.as_ref().unwrap().objects.len();
        deliver(&mut e, Msg::Opened(ready));
        assert_eq!(e.scene.as_ref().unwrap().objects.len(), n + 2);
        // Over 64 MB: the "can't open" note (R59), not read whole.
        let big = d.path().join("big.glb");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(crate::geom::model::FILE_MAX as u64 + 1).unwrap();
        assert_eq!(
            prepare_model(Ok(Some(big))),
            Some(Err("Saf3D can't open that model.".into()))
        );
        // Not a model: the same note. Cancelled: nothing. No picker: said.
        let junk = d.path().join("junk.gltf");
        std::fs::write(&junk, b"nope").unwrap();
        assert_eq!(
            prepare_model(Ok(Some(junk))),
            Some(Err("Saf3D can't open that model.".into()))
        );
        assert_eq!(prepare_model(Ok(None)), None);
        assert_eq!(
            prepare_model(Err("there's no file picker".into())),
            Some(Err("Couldn't add the model: there's no file picker.".into()))
        );
        assert_eq!(
            MODEL_FILTERS,
            [("Models (*.obj, *.glb, *.gltf)", "*.obj *.glb *.gltf")]
        );
        assert_eq!(crate::geom::model::FILE_MAX, 64 << 20);
    }
}
