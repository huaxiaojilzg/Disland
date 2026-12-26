use super::*;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

#[derive(Clone, Default)]
pub(super) struct Ticket(Arc<AtomicBool>);

impl Ticket {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn active(&self) -> bool {
        !self.0.load(Ordering::Acquire)
    }
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) enum Target {
    Copy { private: bool },
    Save(PathBuf),
    Pin,
}

pub(super) enum Picture {
    Image(Arc<Frame>),
    Edits(Tiles, Scene),
}

pub(super) enum Job {
    Capture(Vec<Display>),
    Trim(Tiles, Rect),
    Export(Picture, Target),
}

pub(super) enum Outcome {
    Frozen(Result<backend::Snapshot, Failure>),
    Trimmed(Result<Tiles, Failure>),
    Exported(Result<Option<Arc<Frame>>, Failure>),
}

pub(in crate::desktop) struct Completion {
    pub(super) ticket: Ticket,
    pub(super) outcome: Outcome,
}

fn run(ticket: &Ticket, job: Job) -> Outcome {
    match job {
        Job::Capture(screens) => Outcome::Frozen(backend::snapshot(&screens)),
        Job::Trim(tiles, rect) => Outcome::Trimmed(trim(tiles, rect).ok_or(Failure::Size)),
        Job::Export(picture, target) => Outcome::Exported(export(ticket, picture, target)),
    }
}

fn export(
    ticket: &Ticket,
    picture: Picture,
    target: Target,
) -> Result<Option<Arc<Frame>>, Failure> {
    let image = match picture {
        Picture::Image(image) => image,
        Picture::Edits(tiles, scene) => Arc::new(render::flatten(&tiles, &scene)?),
    };
    if !ticket.active() {
        return Err(Failure::Interrupted);
    }
    match target {
        Target::Copy { private } => output::copy(&image, private, ticket)?,
        Target::Save(path) => output::save(&image, &path, ticket)?,
        Target::Pin => return Ok(Some(image)),
    }
    Ok(None)
}

/// Lazily start one bounded worker. It only blocks on the queue between
/// explicit actions. A session ticket prevents late frames reviving a cancel.
pub(super) struct Worker {
    forward: Arc<dyn Fn(Completion) + Send + Sync>,
    sender: Option<mpsc::SyncSender<(Ticket, Job)>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn new(forward: impl Fn(Completion) + Send + Sync + 'static) -> Self {
        Self {
            forward: Arc::new(forward),
            sender: None,
            thread: None,
        }
    }

    pub fn submit(&mut self, ticket: &Ticket, job: Job) -> Result<(), Failure> {
        if self.sender.is_none() {
            let forward = self.forward.clone();
            let (tx, rx) = mpsc::sync_channel::<(Ticket, Job)>(2);
            let handle = thread::Builder::new()
                .name("disland-capture".into())
                .spawn(move || {
                    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                    while let Ok((ticket, job)) = rx.recv() {
                        if !ticket.active() {
                            continue;
                        }
                        let outcome = run(&ticket, job);
                        if ticket.active() {
                            forward(Completion { ticket, outcome });
                        }
                    }
                    if com {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                })
                .map_err(|_| Failure::Busy)?;
            self.thread = Some(handle);
            self.sender = Some(tx);
        }
        self.sender
            .as_ref()
            .ok_or(Failure::Busy)?
            .try_send((ticket.clone(), job))
            .map_err(|_| Failure::Busy)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_jobs_cannot_publish_or_write_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("cancelled.png");
        let (tx, rx) = mpsc::channel();
        let mut w = Worker::new(move |c| tx.send(c).unwrap());
        let stale = Ticket::default();
        stale.cancel();
        let current = Ticket::default();
        let r = Rect::new(-10, -25, 8, 9);
        let image = Arc::new(Frame::blank(r).unwrap());
        w.submit(
            &stale,
            Job::Export(Picture::Image(image.clone()), Target::Save(dest.clone())),
        )
        .unwrap();
        w.submit(
            &current,
            Job::Export(Picture::Edits(vec![image], Scene::new(r)), Target::Pin),
        )
        .unwrap();
        drop(w);
        let c = rx.try_recv().unwrap();
        assert!(c.ticket.same(&current));
        assert!(!c.ticket.same(&stale));
        assert!(matches!(c.outcome,Outcome::Exported(Ok(Some(pic))) if pic.rect==r));
        assert!(rx.try_recv().is_err());
        assert!(!dest.exists());
    }
}
