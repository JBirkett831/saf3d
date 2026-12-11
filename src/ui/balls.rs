//! The material balls the UI shows: a 64 px one on each object bead and
//! preset bead, and a 96 px live preview in the material pill.
//!
//! `build()` stays pure: it only names a picture (`ball:<hash>`, or
//! `preview`). This is the other half, the app's. Once per redraw the app
//! calls [`Balls::sync`] and hands every [`Pic`] it returns to
//! `Renderer::put_image` (which skips one whose version it already has),
//! keeping those keys with `keep_images`.
//!
//! Every ball is drawn on a worker thread (a glassy one takes tens of ms),
//! never in `sync`: bead balls on one, in the order asked; the preview on
//! another, 150 ms after the last change to the material (the first one at
//! once), newest only. Until a bead's new ball is in, the object keeps its
//! previous one. While the editor is busy with a drag, no new bead balls are
//! asked for at all (the preview shows the drag). The built-in presets'
//! balls are kept once drawn. The workers call `wake` when a ball is ready.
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

/// Draws a material's ball, `side` px square (the workers' job).
pub type Paint = Arc<dyn Fn(&Material, u32) -> Vec<u8> + Send + Sync>;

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

/// Every material with a bead on screen now, with its object (presets
/// have none): the objects', and (with the material pill open) the presets'.
fn wanted(ed: &Editor) -> Vec<(Option<u64>, Material)> {
    let Some(s) = &ed.scene else {
        return Vec::new();
    };
    let mut v: Vec<_> = s
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Shape(_)))
        .map(|o| (Some(o.id), o.material.clone()))
        .collect();
    if ed.material_open && ed.tool_open {
        let presets = presets::builtin_presets().into_iter();
        v.extend(
            presets
                .chain(ed.user_presets.iter().cloned())
                .map(|m| (None, m)),
        );
    }
    v
}

/// The selected shape (id, material), while the material pill shows it.
fn previewed(ed: &Editor) -> Option<(u64, &Material)> {
    if !(ed.material_open && ed.tool_open) {
        return None;
    }
    let o = ed.scene.as_ref()?.get(ed.selected?)?;
    matches!(o.kind, ObjectKind::Shape(_)).then_some((o.id, &o.material))
}

enum Done {
    Thumb(u64, Vec<u8>),
    /// (preview round, look, picture)
    Preview(u64, u64, Vec<u8>),
}

pub struct Balls {
    thumbs: HashMap<u64, Arc<Vec<u8>>>,
    /// Bead balls asked of the worker and not back yet.
    pending: HashSet<u64>,
    /// The built-in presets' looks: their balls are never let go.
    builtin: HashSet<u64>,
    /// Each object's ball last shown (look, picture), shown on under its
    /// new look's key until that one is drawn.
    last: HashMap<u64, (u64, Arc<Vec<u8>>)>,
    to_thumbs: Sender<(u64, Material)>,
    to_preview: Sender<(u64, u64, Material)>,
    from_worker: Receiver<Done>,
    /// The newest preview back from the worker.
    shown: Option<(u64, Arc<Vec<u8>>)>,
    /// The look last sent to the worker.
    sent: Option<u64>,
    /// A look waiting out the debounce, and since when.
    waiting: Option<(u64, Material, Instant)>,
    /// The object being previewed, and a round number bumped when it
    /// changes: previews from an older round are dropped.
    of: Option<u64>,
    round: u64,
    asked: usize,
}

impl Balls {
    /// `wake` runs on a worker thread when a ball is ready; it should ask
    /// the event loop for a redraw.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Balls {
        Balls::with_paint(wake, Arc::new(material_ball))
    }

    /// As [`Balls::new`], drawing balls with `paint`.
    pub fn with_paint(wake: impl Fn() + Send + Sync + 'static, paint: Paint) -> Balls {
        let wake = Arc::new(wake);
        let (tx, from_worker) = channel();
        let (to_thumbs, thumbs_rx) = channel::<(u64, Material)>();
        let (to_preview, preview_rx) = channel::<(u64, u64, Material)>();
        {
            let (tx, wake, paint) = (tx.clone(), wake.clone(), paint.clone());
            // Each worker ends when the `Balls` is dropped (its channel closes).
            std::thread::spawn(move || {
                while let Ok((k, m)) = thumbs_rx.recv() {
                    if tx.send(Done::Thumb(k, paint(&m, THUMB))).is_err() {
                        break;
                    }
                    wake();
                }
            });
        }
        std::thread::spawn(move || {
            while let Ok(mut req) = preview_rx.recv() {
                // Only the newest matters.
                while let Ok(newer) = preview_rx.try_recv() {
                    req = newer;
                }
                let px = paint(&req.2, PREVIEW);
                if tx.send(Done::Preview(req.0, req.1, px)).is_err() {
                    break;
                }
                wake();
            }
        });
        Balls {
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            builtin: presets::builtin_presets()
                .iter()
                .map(material_key)
                .collect(),
            last: HashMap::new(),
            to_thumbs,
            to_preview,
            from_worker,
            shown: None,
            sent: None,
            waiting: None,
            of: None,
            round: 0,
            asked: 0,
        }
    }

    /// Call once per redraw: the pictures for this frame's beads and
    /// preview, as far as the workers have drawn them. Unchanged ones come
    /// back as the same `Arc`. Never draws a ball itself.
    pub fn sync(&mut self, ed: &Editor, now: Instant) -> Vec<Pic> {
        while let Ok(done) = self.from_worker.try_recv() {
            match done {
                Done::Thumb(k, px) => {
                    self.pending.remove(&k);
                    self.thumbs.insert(k, Arc::new(px));
                }
                Done::Preview(round, k, px) if round == self.round => {
                    self.shown = Some((k, Arc::new(px)));
                }
                Done::Preview(..) => {}
            }
        }

        let mut pics = Vec::new();
        let (mut keep, mut named) = (HashSet::new(), HashSet::new());
        let busy = ed.busy();
        for (obj, m) in wanted(ed) {
            let k = material_key(&m);
            keep.insert(k);
            let ready = self.thumbs.get(&k).cloned();
            if ready.is_none() && !busy && self.pending.insert(k) {
                let _ = self.to_thumbs.send((k, m));
            }
            let pic = match (ready, obj) {
                (Some(px), Some(id)) => {
                    self.last.insert(id, (k, px.clone()));
                    Some((k, px))
                }
                (Some(px), None) => Some((k, px)),
                // Its previous ball, until the new one is in.
                (None, Some(id)) => self.last.get(&id).cloned(),
                (None, None) => None,
            };
            if let Some((version, rgba)) = pic
                && named.insert(k)
            {
                pics.push(Pic {
                    key: format!("ball:{k:016x}"),
                    version,
                    w: THUMB,
                    h: THUMB,
                    rgba,
                });
            }
        }
        // Balls nothing shows any more go (the built-in presets' stay).
        let builtin = &self.builtin;
        self.thumbs
            .retain(|k, _| keep.contains(k) || builtin.contains(k));
        if let Some(s) = &ed.scene {
            self.last.retain(|id, _| s.get(*id).is_some());
        }

        let previewed = previewed(ed);
        let of = previewed.map(|(id, _)| id);
        if of != self.of {
            // Another object (or none): the old one's preview is not this one's.
            self.of = of;
            self.round += 1;
            self.shown = None;
            self.sent = None;
            self.waiting = None;
        }
        match previewed {
            Some((_, m)) => {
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
                        let _ = self.to_preview.send((self.round, k, m.clone()));
                    } else {
                        self.waiting = Some((k, m.clone(), since));
                    }
                } else {
                    self.waiting = None;
                }
                if let Some((k, px)) = &self.shown {
                    pics.push(Pic {
                        key: PREVIEW_KEY.into(),
                        version: *k,
                        w: PREVIEW,
                        h: PREVIEW,
                        rgba: px.clone(),
                    });
                }
            }
            None => self.waiting = None,
        }
        pics
    }

    /// How long until the app should call [`Balls::sync`] again with nothing
    /// else happening (a debounce running out). Finished balls wake the
    /// loop themselves.
    pub fn wake_in(&self, now: Instant) -> Option<Duration> {
        let (_, _, since) = self.waiting.as_ref()?;
        Some(DEBOUNCE.saturating_sub(now.duration_since(*since)))
    }

    /// How many previews have been sent to the worker so far.
    pub fn asked(&self) -> usize {
        self.asked
    }
}
