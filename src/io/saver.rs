//! One thread that keeps scenes, one save at a time: when saves pile up
//! only the newest is written, and closing waits for it.

use std::{
    sync::{
        atomic::AtomicBool,
        mpsc::{Sender, channel},
    },
    thread::JoinHandle,
};

pub use super::store::{Id, Store};
use crate::{
    scene::{Quality, Scene},
    trace::{Frame, render},
};

/// One save: the scene as it was, and the last finished render if any.
pub struct Job {
    pub id: Id,
    pub scene: Scene,
    pub thumb: Option<Frame>,
    /// Assets to make young again (see [`super::assets::touch`]): the ones
    /// the scene's undo and redo steps name, which the kept scene may not.
    pub touch: Vec<String>,
}

#[allow(clippy::large_enum_variant)]
enum Msg {
    Job(Job),
    /// Answer once every save sent before this is written.
    Flush(Sender<()>),
}

pub struct Saver {
    tx: Sender<Msg>,
    thread: JoinHandle<()>,
}

impl Saver {
    /// Start the saving thread; `failed` hears about saves that went wrong.
    pub fn start(store: Store, failed: impl Fn(String) + Send + 'static) -> Saver {
        let (tx, rx) = channel::<Msg>();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                // Saves that piled up meanwhile: only the newest counts.
                let (mut job, mut acks) = (None, Vec::new());
                let mut take = |m| match m {
                    Msg::Job(j) => job = Some(j),
                    Msg::Flush(a) => acks.push(a),
                };
                take(first);
                while let Ok(m) = rx.try_recv() {
                    take(m);
                }
                if let Some(job) = job
                    && let Err(e) = write(&store, job)
                {
                    failed(e.to_string());
                }
                for a in acks {
                    let _ = a.send(());
                }
            }
        });
        Saver { tx, thread }
    }

    pub fn send(&self, job: Job) {
        let _ = self.tx.send(Msg::Job(job));
    }

    /// Wait (a while at most) until every save sent so far is written.
    pub fn flush(&self) {
        let (tx, rx) = channel();
        if self.tx.send(Msg::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(20));
        }
    }

    /// Wait for the last save to be written.
    pub fn finish(self) {
        drop(self.tx);
        let _ = self.thread.join();
    }
}

/// Keep one job. With no finished render the previous thumbnail stays;
/// only a scene that has none yet gets a small Draft one.
fn write(store: &Store, job: Job) -> std::io::Result<()> {
    if !job.id.valid() {
        return Err(std::io::Error::other("bad scene id"));
    }
    let thumb = job.thumb.or_else(|| {
        if store.has_thumb(&job.id) {
            return None;
        }
        render(
            &job.scene,
            (256, 144),
            Quality::Draft,
            &AtomicBool::new(false),
            |_| {},
        )
    });
    store.save(&job.id, &job.scene, thumb.as_ref())?;
    for name in &job.touch {
        let _ = super::assets::touch(name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::new_scene;

    fn job(id: &Id, objects: usize) -> Job {
        let mut sc = new_scene();
        sc.objects.truncate(objects);
        Job {
            id: id.clone(),
            scene: sc,
            thumb: None,
            touch: Vec::new(),
        }
    }

    #[test]
    fn flush_waits_for_the_save() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create();
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        saver.send(job(&id, 2));
        saver.flush();
        assert_eq!(store.load(&id).unwrap().objects.len(), 2);
        // No render yet: the saver made a 256x144 thumbnail itself.
        assert_eq!(store.thumb(&id).map(|t| (t.0, t.1)), Some((256, 144)));
        saver.send(job(&id, 1));
        saver.flush();
        assert_eq!(store.load(&id).unwrap().objects.len(), 1);
        saver.finish();
    }

    #[test]
    fn edits_keep_the_last_renders_thumb() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create();
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        // A finished render (plain red, 300 x 150) becomes the thumb.
        let red = Frame {
            w: 300,
            h: 150,
            rgba: [200, 10, 10, 255].repeat(300 * 150),
            pass: 4,
            passes: 4,
            progress: 1.0,
            done: true,
        };
        saver.send(Job {
            thumb: Some(red),
            ..job(&id, 2)
        });
        saver.flush();
        let kept = store.thumb(&id).unwrap();
        assert_eq!((kept.0, kept.1), (256, 128));
        // Later edits with no new render leave it alone.
        saver.send(job(&id, 1));
        saver.flush();
        assert_eq!(store.load(&id).unwrap().objects.len(), 1);
        assert_eq!(store.thumb(&id), Some(kept));
        saver.finish();
    }

    #[test]
    fn newest_wins_and_finish_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create();
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        for n in [2, 1, 2, 1] {
            saver.send(job(&id, n));
        }
        saver.finish();
        assert_eq!(store.load(&id).unwrap().objects.len(), 1);
    }

    #[test]
    fn failures_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        let saver = Saver::start(store, move |e| {
            let _ = tx.send(e);
        });
        saver.send(job(&Id("../bad".into()), 1));
        saver.finish();
        assert!(rx.try_recv().is_ok());
    }
}
