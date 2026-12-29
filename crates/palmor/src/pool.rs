//! Worker threads for commands. Threads start on demand and leave when idle.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    idle: usize,
    threads: usize,
}

#[derive(Clone)]
pub(crate) struct Pool {
    shared: Arc<(Mutex<Queue>, Condvar)>,
    limit: usize,
}

impl Pool {
    pub fn new() -> Self {
        // Commands may block on files or the network, so allow more threads than cores
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Self {
            shared: Arc::default(),
            limit: (cores * 2).max(8),
        }
    }

    pub fn spawn(&self, job: impl FnOnce() + Send + 'static) {
        let (queue, wake) = &*self.shared;
        let mut q = queue.lock().unwrap();
        q.jobs.push_back(Box::new(job));
        if q.idle >= q.jobs.len() || q.threads >= self.limit {
            wake.notify_one();
            return;
        }
        q.threads += 1;
        drop(q);
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("palmor-worker".into())
            .spawn(move || work(&shared));
        if let Err(error) = spawned {
            self.shared.0.lock().unwrap().threads -= 1;
            eprintln!("palmor: cannot start a worker thread: {error}");
        }
    }
}

fn work((queue, wake): &(Mutex<Queue>, Condvar)) {
    let mut q = queue.lock().unwrap();
    loop {
        if let Some(job) = q.jobs.pop_front() {
            drop(q);
            // Jobs catch their own panics; this only keeps the counters right
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            q = queue.lock().unwrap();
            continue;
        }
        q.idle += 1;
        let (guard, timeout) = wake.wait_timeout(q, Duration::from_secs(5)).unwrap();
        q = guard;
        q.idle -= 1;
        if timeout.timed_out() && q.jobs.is_empty() {
            q.threads -= 1;
            return;
        }
    }
}
