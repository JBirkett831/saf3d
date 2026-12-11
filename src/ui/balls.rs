//! The material balls the UI shows: a 64 px one on each object bead and
//! preset bead, and a 96 px live preview in the material pill.
//!
//! `build()` stays pure: it only names a picture (`ball:<hash>`, or
//! `preview`). This is the other half, the app's. Once per redraw the app
//! calls [`Balls::sync`] and hands every [`Pic`] it returns to
//! `Renderer::put_image` (which skips one whose version it already has),
//! keeping those keys with `keep_images`. Bead balls are small and are drawn
//! right there, a few per call. The preview ball is drawn on a worker
//! thread, 150 ms after the last change to the material (the first one at
//! once), and the thread calls `wake` when one is ready.
//!
//! The app's part: build a `Balls` with a `wake` that sends the event loop
//! a user event, and also wake the loop after [`Balls::wake_in`].

use crate::{
    editor::Editor,
    scene::{Material, ObjectKind, presets},
    trace::material_ball,
};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// How long the material must hold still before its preview is drawn.
pub const DEBOUNCE: Duration = Duration::from_millis(150);
/// The renderer's key for the material pill's preview ball.
pub const PREVIEW_KEY: &str = "preview";
/// Pixels of a bead ball and of the preview ball.
pub const THUMB: u32 = 64;
pub const PREVIEW: u32 = 96;
/// Bead balls drawn per [`Balls::sync`], so opening a pill never stalls.
const PER_SYNC: usize = 6;

/// A picture for `Renderer::put_image` (straight RGBA).
#[derive(Clone, Debug)]
pub struct Pic {
    pub key: String,
    pub version: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// A hash of how a material looks (not its name).
pub fn material_key(m: &Material) -> u64 {
    let mut h = DefaultHasher::new();
    for f in m.colour.iter().chain(&m.colour2).chain(&[
        m.pattern_scale,
        m.gloss,
        m.shine,
        m.mirror,
        m.clear,
        m.bend,
        m.bump,
    ]) {
        f.to_bits().hash(&mut h);
    }
    (m.pattern as u8).hash(&mut h);
    m.metal.hash(&mut h);
    h.finish()
}

/// The renderer's key for `m`'s bead ball.
pub fn ball_key(m: &Material) -> String {
    format!("ball:{:016x}", material_key(m))
}

/// Every material with a bead on screen now: the objects', and (with the
/// material pill open) the presets'.
fn wanted(ed: &Editor) -> Vec<Material> {
    let Some(s) = &ed.scene else {
        return Vec::new();
    };
    let mut v: Vec<Material> = s
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Shape(_)))
        .map(|o| o.material.clone())
        .collect();
    if ed.material_open && ed.tool_open {
        v.extend(presets::builtin_presets());
        v.extend(ed.user_presets.iter().cloned());
    }
    v
}

/// The selected shape's material, while the material pill shows it.
fn previewed(ed: &Editor) -> Option<&Material> {
    if !(ed.material_open && ed.tool_open) {
        return None;
    }
    let o = ed.scene.as_ref()?.get(ed.selected?)?;
    matches!(o.kind, ObjectKind::Shape(_)).then_some(&o.material)
}

pub struct Balls {
    thumbs: HashMap<u64, Arc<Vec<u8>>>,
    /// Some bead balls are still to draw.
    behind: bool,
    to_worker: Sender<(u64, Material)>,
    from_worker: Receiver<(u64, Vec<u8>)>,
    /// The newest preview back from the worker.
    shown: Option<(u64, Arc<Vec<u8>>)>,
    /// The look last sent to the worker.
    sent: Option<u64>,
    /// A look waiting out the debounce, and since when.
    waiting: Option<(u64, Material, Instant)>,
    asked: usize,
}

impl Balls {
    /// `wake` runs on the worker thread when a preview is ready; it should
    /// ask the event loop for a redraw.
    pub fn new(wake: impl Fn() + Send + 'static) -> Balls {
        let (to_worker, rx) = channel::<(u64, Material)>();
        let (tx, from_worker) = channel();
        std::thread::spawn(move || {
            // Ends when the `Balls` is dropped (the channel closes).
            while let Ok(mut req) = rx.recv() {
                // Only the newest matters.
                while let Ok(newer) = rx.try_recv() {
                    req = newer;
                }
                if tx.send((req.0, material_ball(&req.1, PREVIEW))).is_err() {
                    break;
                }
                wake();
            }
        });
        Balls {
            thumbs: HashMap::new(),
            behind: false,
            to_worker,
            from_worker,
            shown: None,
            sent: None,
            waiting: None,
            asked: 0,
        }
    }

    /// Call once per redraw: the pictures for this frame's beads and
    /// preview. Unchanged ones come back as the same `Arc`.
    pub fn sync(&mut self, ed: &Editor, now: Instant) -> Vec<Pic> {
        let mut pics = Vec::new();
        let mut keep = HashSet::new();
        let mut drawn = 0;
        self.behind = false;
        for m in wanted(ed) {
            let k = material_key(&m);
            if !keep.insert(k) {
                continue;
            }
            if !self.thumbs.contains_key(&k) {
                if drawn == PER_SYNC {
                    self.behind = true;
                    continue;
                }
                drawn += 1;
                self.thumbs.insert(k, Arc::new(material_ball(&m, THUMB)));
            }
            pics.push(Pic {
                key: format!("ball:{k:016x}"),
                version: k,
                w: THUMB,
                h: THUMB,
                rgba: self.thumbs[&k].clone(),
            });
        }
        // Balls nothing shows any more go.
        self.thumbs.retain(|k, _| keep.contains(k));

        while let Ok((k, px)) = self.from_worker.try_recv() {
            self.shown = Some((k, Arc::new(px)));
        }
        match previewed(ed) {
            Some(m) => {
                let k = material_key(m);
                if self.sent != Some(k) {
                    let first = self.shown.is_none() && self.sent.is_none();
                    let since = match &self.waiting {
                        Some((w, _, t)) if *w == k => *t,
                        _ => now,
                    };
                    if first || now.duration_since(since) >= DEBOUNCE {
                        self.sent = Some(k);
                        self.waiting = None;
                        self.asked += 1;
                        let _ = self.to_worker.send((k, m.clone()));
                    } else {
                        self.waiting = Some((k, m.clone(), since));
                    }
                } else {
                    self.waiting = None;
                }
            }
            None => self.waiting = None,
        }
        if let (Some((k, px)), Some(_)) = (&self.shown, previewed(ed)) {
            pics.push(Pic {
                key: PREVIEW_KEY.into(),
                version: *k,
                w: PREVIEW,
                h: PREVIEW,
                rgba: px.clone(),
            });
        }
        pics
    }

    /// How long until the app should call [`Balls::sync`] again with nothing
    /// else happening (a debounce running out, or bead balls to finish).
    pub fn wake_in(&self, now: Instant) -> Option<Duration> {
        if self.behind {
            return Some(Duration::ZERO);
        }
        let (_, _, since) = self.waiting.as_ref()?;
        Some(DEBOUNCE.saturating_sub(now.duration_since(*since)))
    }

    /// How many previews have been sent to the worker so far.
    pub fn asked(&self) -> usize {
        self.asked
    }
}
