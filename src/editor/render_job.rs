//! The render thread and render generations. Each render gets a generation
//! number; frames from an older generation are refused, so a late frame from
//! a render the user replaced never reaches the screen.

use crate::scene::Scene;
use crate::trace::{self, Frame};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

#[derive(Debug, Default)]
pub struct RenderState {
    pub generation: u64,
    pub latest: Option<Frame>,
    pub running: bool,
    pub showing: bool,
    /// Counts accepted frames: a new count means a new picture to show.
    pub frames: u64,
}

impl RenderState {
    /// Takes a frame from render `id`; `false` (and nothing changes) if a
    /// newer generation has already been seen.
    pub fn accept(&mut self, id: u64, f: Frame) -> bool {
        if id < self.generation {
            return false;
        }
        self.generation = id;
        self.running = !f.done;
        self.showing = true;
        self.latest = Some(f);
        self.frames += 1;
        true
    }

    /// 0.0 to 1.0: how much of the render's work is done; 1.0 only once
    /// the last frame is in.
    pub fn progress(&self) -> f32 {
        match &self.latest {
            None => 0.0,
            Some(f) if f.done => 1.0,
            Some(f) => f.progress.clamp(0.0, 0.99),
        }
    }
}

/// A running render on its own thread, with its own stop flag.
pub struct RenderThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RenderThread {
    /// Renders `scene` at its own size and quality; `notify(id, frame)` runs
    /// on the render thread for each frame (about one per 250 ms plus the last).
    pub fn start(
        id: u64,
        scene: Scene,
        notify: impl Fn(u64, Frame) + Send + 'static,
    ) -> RenderThread {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::spawn(move || {
            trace::render(&scene, scene.render_size, scene.quality, &flag, |f| {
                notify(id, f.clone())
            });
        });
        RenderThread {
            stop,
            handle: Some(handle),
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Waits for the thread to end.
    pub fn join(mut self) {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for RenderThread {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Quality, new_scene};
    use std::sync::mpsc;

    fn tiny() -> Scene {
        let mut s = new_scene();
        s.render_size = (16, 16);
        s.quality = Quality::Draft;
        s
    }

    fn big() -> Scene {
        let mut s = new_scene();
        s.render_size = (640, 360);
        s.quality = Quality::Best;
        s
    }

    #[test]
    fn stale_render_frames_ignored() {
        let (tx, rx) = mpsc::channel();
        let tx1 = tx.clone();
        let t1 = RenderThread::start(1, big(), move |g, f| {
            let _ = tx1.send((g, f));
        });
        // A real gen-1 frame, held back until gen 2 has been accepted.
        let late = rx.recv().unwrap();
        assert_eq!(late.0, 1);
        let t2 = RenderThread::start(2, tiny(), move |g, f| {
            let _ = tx.send((g, f));
        });
        let mut state = RenderState::default();
        loop {
            let (g, f) = rx.recv().unwrap();
            if g == 2 {
                assert!(state.accept(g, f));
                break;
            }
        }
        assert!(!state.accept(late.0, late.1), "late gen-1 frame refused");
        t1.stop();
        t1.join();
        // Anything else gen 1 sent before it stopped is refused too.
        while let Ok((g, f)) = rx.try_recv() {
            if g == 1 {
                assert!(!state.accept(g, f));
            }
        }
        assert_eq!(state.generation, 2);
        t2.join();
    }

    #[test]
    fn stop_ends_thread() {
        let (tx, rx) = mpsc::channel();
        let t = RenderThread::start(1, big(), move |g, f| {
            let _ = tx.send((g, f));
        });
        let first = rx.recv().unwrap();
        assert!(!first.1.done, "render must still be running");
        t.stop();
        t.join(); // returns only when the render loop noticed the flag
        assert!(
            rx.try_iter().all(|(_, f)| !f.done),
            "no done frame after stop"
        );
    }

    #[test]
    fn accept_counts_frames() {
        let f = |done| Frame {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
            pass: 1,
            passes: 1,
            progress: if done { 1.0 } else { 0.5 },
            done,
        };
        let mut state = RenderState::default();
        assert_eq!(state.frames, 0);
        assert!(state.accept(1, f(false)));
        assert!(state.accept(1, f(true)));
        assert_eq!(state.frames, 2, "each accepted frame counts");
        state.generation = 3;
        assert!(!state.accept(2, f(true)));
        assert_eq!(state.frames, 2, "a refused frame doesn't");
    }

    #[test]
    fn progress_rises_through_final_pass() {
        // One thread: the final pass goes one tile row per band (4 bands
        // here), and with no wait between frames each band sends one.
        let mut scene = big();
        scene.render_size = (256, 128);
        let mut frames = Vec::new();
        let one = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        one.install(|| {
            let stop = AtomicBool::new(false);
            trace::render_every(
                &scene,
                scene.render_size,
                scene.quality,
                &stop,
                std::time::Duration::ZERO,
                |f| frames.push(f.clone()),
            )
        });
        let mut state = RenderState::default();
        let (mut seen, mut mid_final) = (Vec::new(), 0);
        for f in frames {
            let (done, last_pass) = (f.done, f.pass == f.passes);
            assert!(state.accept(1, f));
            let p = state.progress();
            if !done {
                assert!(p < 1.0, "{p} before done");
                if last_pass {
                    mid_final += 1;
                }
            }
            seen.push(p);
        }
        assert_eq!(mid_final, 3, "a frame per band but the last: {seen:?}");
        assert!(seen.windows(2).all(|p| p[0] <= p[1]), "{seen:?}");
        assert_eq!(seen.last(), Some(&1.0));
        // Even a frame claiming all the work, not yet done, is below 1.
        let mut state = RenderState::default();
        let f = Frame {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
            pass: 5,
            passes: 5,
            progress: 1.0,
            done: false,
        };
        assert!(state.accept(1, f));
        assert!(state.progress() < 1.0);
    }

    #[test]
    fn progress_reaches_one_when_done() {
        let (tx, rx) = mpsc::channel();
        let t = RenderThread::start(1, tiny(), move |g, f| {
            let _ = tx.send((g, f));
        });
        let mut state = RenderState::default();
        assert_eq!(state.progress(), 0.0);
        for (g, f) in rx {
            let done = f.done;
            assert!(state.accept(g, f));
            assert!(state.progress() > 0.0);
            if done {
                break;
            }
        }
        assert_eq!(state.progress(), 1.0);
        assert!(!state.running);
        t.join();
    }
}
