//! The simulation on a thread of its own, so the frame (view, HUD, input) never waits for it.
//!
//! `SimRun` owns a world made by `sim::fork_world` and hands it, with a job, to its worker thread;
//! the job runs ticks on it while the main thread goes on drawing frames from its own copy of the
//! game (`sim::mirror`). The world is only ever in one place: with the worker while a job runs,
//! back home (`ready`) between jobs, when the session reads and changes it freely. The main thread
//! never waits for a running job, except when the run ends (`world`, `Drop`).
use bevy::prelude::World;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// A job: runs on the simulation world; the flag says it should finish as soon as it can.
type Job = Box<dyn FnOnce(&mut World, &AtomicBool) + Send>;

pub struct SimRun {
    home: Option<World>,
    stop: Arc<AtomicBool>,
    to: Option<mpsc::Sender<(World, Job)>>,
    back: mpsc::Receiver<World>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SimRun {
    pub fn new(world: World) -> SimRun {
        let (to, jobs) = mpsc::channel::<(World, Job)>();
        let (done, back) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("simulation".into())
            .spawn(move || {
                for (mut w, job) in jobs {
                    job(&mut w, &flag);
                    if done.send(w).is_err() {
                        break;
                    }
                }
            })
            .expect("cannot start the simulation thread");
        SimRun { home: Some(world), stop, to: Some(to), back, thread: Some(thread) }
    }

    /// True when the world is home (the last job has finished); never waits.
    pub fn ready(&mut self) -> bool {
        if self.home.is_none() {
            match self.back.try_recv() {
                Ok(w) => self.home = Some(w),
                Err(mpsc::TryRecvError::Empty) => return false,
                // The job panicked (its message is in the log).
                Err(mpsc::TryRecvError::Disconnected) => panic!("the simulation thread stopped"),
            }
        }
        true
    }

    /// The world: at once when it is home, otherwise once the running job has finished (asked to stop).
    pub fn world(&mut self) -> &mut World {
        if self.home.is_none() {
            self.stop.store(true, Ordering::Relaxed);
            let w = self.back.recv().expect("the simulation thread stopped");
            self.home = Some(w);
        }
        self.home.as_mut().expect("world at home")
    }

    /// Sends the world off with `job`. Until `ready` says it is back, it cannot be read.
    pub fn launch(&mut self, job: impl FnOnce(&mut World, &AtomicBool) + Send + 'static) {
        self.world();
        let w = self.home.take().expect("world at home");
        self.stop.store(false, Ordering::Relaxed);
        if let Some(to) = &self.to {
            to.send((w, Box::new(job))).expect("the simulation thread stopped");
        }
    }
}

impl Drop for SimRun {
    fn drop(&mut self) {
        if self.home.is_none() {
            self.stop.store(true, Ordering::Relaxed);
            // Dropped on this thread: a world can hold things that must not be dropped elsewhere.
            self.home = self.back.recv().ok();
        }
        self.to = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
