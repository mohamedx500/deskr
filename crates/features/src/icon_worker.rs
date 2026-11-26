//! Bounded background icon extraction worker pool with in-flight deduplication.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use deskr_platform::{DecodedBitmap, IconProvider, IconRequest, PlatformError};

use crate::icon_cache::IconCacheKey;

struct WorkerJob {
    key: IconCacheKey,
    req: IconRequest,
    content_stamp: Option<(u64, u64)>,
}

/// Completed background icon/thumbnail extraction returned by [`IconWorkerPool::drain_completed`].
pub struct CompletedIcon {
    /// Cache key originally submitted.
    pub key: IconCacheKey,
    /// Extracted bitmap or platform error.
    pub result: Result<DecodedBitmap, PlatformError>,
    /// Optional content stamp carried through for cache metadata.
    pub content_stamp: Option<(u64, u64)>,
}

/// Bounded background worker pool with in-flight key deduplication and UI wakeup notification.
pub struct IconWorkerPool {
    tx: Mutex<Option<SyncSender<WorkerJob>>>,
    completed_rx: Mutex<Receiver<CompletedIcon>>,
    in_flight: Arc<Mutex<HashSet<IconCacheKey>>>,
    handles: Vec<JoinHandle<()>>,
}

impl IconWorkerPool {
    /// Spawns `threads` (`>= 1`) worker threads backed by `provider`.
    #[must_use]
    pub fn new(
        provider: Arc<dyn IconProvider>,
        threads: usize,
        max_queued: usize,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let count = threads.max(1);
        let (job_tx, job_rx) = mpsc::sync_channel::<WorkerJob>(max_queued.max(1));
        let (done_tx, done_rx) = mpsc::channel::<CompletedIcon>();
        let shared_rx = Arc::new(Mutex::new(job_rx));
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let mut handles = Vec::with_capacity(count);
        for idx in 0..count {
            let prov = Arc::clone(&provider);
            let rx = Arc::clone(&shared_rx);
            let tx = done_tx.clone();
            let inflight = Arc::clone(&in_flight);
            let wake = wakeup.clone();
            if let Ok(h) = thread::Builder::new()
                .name(format!("deskr-icon-{idx}"))
                .spawn(move || worker_loop(&*prov, &rx, &tx, &inflight, wake.as_deref()))
            {
                handles.push(h);
            }
        }
        Self {
            tx: Mutex::new(Some(job_tx)),
            completed_rx: Mutex::new(done_rx),
            in_flight,
            handles,
        }
    }

    /// Enqueues a non-blocking extraction job unless `key` is already in-flight or queue is full.
    pub fn submit(
        &self,
        key: IconCacheKey,
        req: IconRequest,
        content_stamp: Option<(u64, u64)>,
    ) -> bool {
        let Ok(mut set) = self.in_flight.lock() else {
            return false;
        };
        if !set.insert(key.clone()) {
            return false;
        }
        drop(set);

        let sent = {
            let Ok(guard) = self.tx.lock() else {
                return false;
            };
            guard.as_ref().is_some_and(|tx| {
                match tx.try_send(WorkerJob {
                    key: key.clone(),
                    req,
                    content_stamp,
                }) {
                    Ok(()) => true,
                    Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
                }
            })
        };
        if !sent && let Ok(mut set) = self.in_flight.lock() {
            set.remove(&key);
        }
        sent
    }

    /// Drains up to `max_items` completed results without blocking the UI thread.
    #[must_use]
    pub fn drain_completed(&self, max_items: usize) -> Vec<CompletedIcon> {
        let mut out = Vec::new();
        {
            let Ok(rx) = self.completed_rx.lock() else {
                return out;
            };
            while out.len() < max_items {
                match rx.try_recv() {
                    Ok(item) => out.push(item),
                    Err(_) => break,
                }
            }
        }
        if !out.is_empty()
            && let Ok(mut set) = self.in_flight.lock()
        {
            for item in &out {
                set.remove(&item.key);
            }
        }
        out
    }

    /// Returns the number of keys currently queued or executing.
    #[must_use]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.lock().map_or(0, |s| s.len())
    }

    /// Closes the job queue and joins all worker threads cleanly.
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if let Ok(mut guard) = self.tx.lock() {
            *guard = None;
        }
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for IconWorkerPool {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

fn worker_loop(
    provider: &dyn IconProvider,
    rx: &Mutex<Receiver<WorkerJob>>,
    tx: &mpsc::Sender<CompletedIcon>,
    in_flight: &Mutex<HashSet<IconCacheKey>>,
    wakeup: Option<&(dyn Fn() + Send + Sync)>,
) {
    loop {
        let job = {
            let Ok(guard) = rx.lock() else {
                break;
            };
            match guard.recv() {
                Ok(job) => job,
                Err(_) => break,
            }
        };
        let result = provider.extract_icon(&job.req);
        let key_for_err = job.key.clone();
        if tx
            .send(CompletedIcon {
                key: job.key,
                result,
                content_stamp: job.content_stamp,
            })
            .is_err()
        {
            if let Ok(mut set) = in_flight.lock() {
                set.remove(&key_for_err);
            }
        } else if let Some(cb) = wakeup {
            cb();
        }
    }
}
