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
        true
    }

    /// 0.0 to 1.0: how far the latest frame's passes have got.
    pub fn progress(&self) -> f32 {
        match &self.latest {
            None => 0.0,
            Some(f) if f.done => 1.0,
            Some(f) => (f.pass as f32 / f.passes.max(1) as f32).min(1.0),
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

    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(|h| h.is_finished())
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

    fn frame(done: bool) -> Frame {
        Frame {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
            pass: 1,
            passes: 4,
            done,
        }
    }

    #[test]
    fn stale_render_frames_ignored() {
        let (tx, rx) = mpsc::channel();
        let t1 = RenderThread::start(1, tiny(), {
            let tx = tx.clone();
            move |g, f| {
                let _ = tx.send((g, f));
            }
        });
        let mut state = RenderState::default();
        t1.stop();
        t1.join();
        let t2 = RenderThread::start(2, tiny(), move |g, f| {
            let _ = tx.send((g, f));
        });
        let (g, f) = loop {
            let (g, f) = rx.recv().unwrap();
            if g == 2 {
                break (g, f);
            }
        };
        assert!(state.accept(g, f));
        assert!(!state.accept(1, frame(false)), "late id-1 frame refused");
        assert_eq!(state.generation, 2);
        t2.join();
    }

    #[test]
    fn stop_ends_thread() {
        let mut s = new_scene();
        s.render_size = (1920, 1080);
        s.quality = Quality::Best;
        let t = RenderThread::start(1, s, |_, _| {});
        t.stop();
        let t0 = std::time::Instant::now();
        while !t.is_finished() {
            assert!(t0.elapsed().as_secs() < 10, "thread did not stop");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        t.join();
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
