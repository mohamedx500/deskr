//! Zero-idle-wakeup filesystem watcher event coalescer.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use deskr_platform::{WatchEvent, WatchEventSink};

use crate::FeatureError;
pub use crate::watcher_coalescer_merge::{BurstCoalescer, coalesce_single_event};

/// Opaque identifier distinguishing watched directories inside [`WatcherCoalescer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatchId(pub u64);

/// Raw filesystem watch event tagged with its originating [`WatchId`] and root path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedWatchEvent {
    /// Watch registration identifier.
    pub watch_id: WatchId,
    /// Watched directory root path.
    pub root: PathBuf,
    /// Raw OS watch event.
    pub event: WatchEvent,
}

/// Coalesced burst of filesystem changes for a single watched directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoalescedWatchBatch {
    /// Originating watch registration identifier.
    pub watch_id: WatchId,
    /// Watched directory root path.
    pub root: PathBuf,
    /// `true` when an overflow or root error occurred and callers must run a full rescan.
    pub needs_full_rescan: bool,
    /// Deduplicated, burst-collapsed events in causal order.
    pub events: Vec<WatchEvent>,
}

/// Burst coalescing window tuning for [`WatcherCoalescer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoalescerConfig {
    /// Quiet period waited after the first event in a burst (`150..=250 ms` typical).
    pub coalesce_window: Duration,
    /// Maximum total burst delay before flushing even under continuous writes (`1000 ms`).
    pub max_burst: Duration,
}

impl Default for CoalescerConfig {
    fn default() -> Self {
        Self {
            coalesce_window: Duration::from_millis(200),
            max_burst: Duration::from_millis(1000),
        }
    }
}

enum CoalescerMsg {
    Events(WatchId, PathBuf, Vec<WatchEvent>),
    Stop,
}

struct TaggedSink {
    watch_id: WatchId,
    root: PathBuf,
    tx: mpsc::Sender<CoalescerMsg>,
}

impl WatchEventSink for TaggedSink {
    fn on_events(&mut self, events: Vec<WatchEvent>) {
        if events.is_empty() {
            return;
        }
        let _ = self.tx.send(CoalescerMsg::Events(
            self.watch_id,
            self.root.clone(),
            events,
        ));
    }
}

/// Multiplexes multiple directory watches onto one thread with zero idle wakeups.
pub struct WatcherCoalescer {
    in_tx: mpsc::Sender<CoalescerMsg>,
    wakeups: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl WatcherCoalescer {
    /// Spawns the coalescer worker thread blocking infinitely on `rx.recv()` when idle.
    pub fn spawn(
        config: CoalescerConfig,
        out_tx: mpsc::Sender<CoalescedWatchBatch>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, FeatureError> {
        let (in_tx, in_rx) = mpsc::channel();
        let wakeups = Arc::new(AtomicU64::new(0));
        let wake_counter = Arc::clone(&wakeups);
        let thread = thread::Builder::new()
            .name("deskr-watch-coalesce".to_owned())
            .spawn(move || run_coalescer_loop(config, in_rx, out_tx, wakeup, wake_counter))
            .map_err(|e| {
                deskr_platform::PlatformError::OperationFailed(format!(
                    "spawn coalescer thread: {e}"
                ))
            })?;
        Ok(Self {
            in_tx,
            wakeups,
            thread: Some(thread),
        })
    }

    /// Creates a [`WatchEventSink`] tagged with `watch_id` and `root`.
    #[must_use]
    pub fn sink_for(&self, watch_id: WatchId, root: PathBuf) -> Box<dyn WatchEventSink> {
        Box::new(TaggedSink {
            watch_id,
            root,
            tx: self.in_tx.clone(),
        })
    }

    /// Returns how many times the coalescer thread woke up to process incoming messages.
    #[must_use]
    pub fn wakeup_count(&self) -> u64 {
        self.wakeups.load(Ordering::SeqCst)
    }

    /// Signals shutdown and joins the coalescer thread.
    pub fn stop(&mut self) {
        let _ = self.in_tx.send(CoalescerMsg::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WatcherCoalescer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct WatchAccumulator {
    root: PathBuf,
    needs_full_rescan: bool,
    burst: BurstCoalescer,
}

fn run_coalescer_loop(
    config: CoalescerConfig,
    in_rx: mpsc::Receiver<CoalescerMsg>,
    out_tx: mpsc::Sender<CoalescedWatchBatch>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    wakeups: Arc<AtomicU64>,
) {
    let mut pending: BTreeMap<WatchId, WatchAccumulator> = BTreeMap::new();
    while let Ok(first) = in_rx.recv() {
        match first {
            CoalescerMsg::Stop => break,
            CoalescerMsg::Events(watch_id, root, events) => {
                wakeups.fetch_add(1, Ordering::SeqCst);
                accumulate_events(&mut pending, watch_id, root, events);
            }
        }

        if !collect_burst_window(config, &in_rx, &mut pending) {
            flush_pending(&mut pending, &out_tx, wakeup.as_ref());
            break;
        }
        flush_pending(&mut pending, &out_tx, wakeup.as_ref());
    }
}

fn collect_burst_window(
    config: CoalescerConfig,
    in_rx: &mpsc::Receiver<CoalescerMsg>,
    pending: &mut BTreeMap<WatchId, WatchAccumulator>,
) -> bool {
    let burst_start = Instant::now();
    let max_deadline = burst_start + config.max_burst;
    let mut quiet_deadline = burst_start + config.coalesce_window;

    loop {
        let now = Instant::now();
        let target = quiet_deadline.min(max_deadline);
        let Some(remaining) = target.checked_duration_since(now) else {
            return true;
        };
        match in_rx.recv_timeout(remaining) {
            Ok(CoalescerMsg::Stop) => return false,
            Ok(CoalescerMsg::Events(watch_id, root, events)) => {
                accumulate_events(pending, watch_id, root, events);
                quiet_deadline = Instant::now() + config.coalesce_window;
            }
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

fn flush_pending(
    pending: &mut BTreeMap<WatchId, WatchAccumulator>,
    out_tx: &mpsc::Sender<CoalescedWatchBatch>,
    wakeup: Option<&Arc<dyn Fn() + Send + Sync>>,
) {
    let mut sent_any = false;
    for (watch_id, acc) in std::mem::take(pending) {
        if !acc.needs_full_rescan && acc.burst.is_empty() {
            continue;
        }
        let batch = CoalescedWatchBatch {
            watch_id,
            root: acc.root,
            needs_full_rescan: acc.needs_full_rescan,
            events: acc.burst.into_events(),
        };
        if out_tx.send(batch).is_ok() {
            sent_any = true;
        }
    }
    if sent_any && let Some(wake) = wakeup {
        wake();
    }
}

fn accumulate_events(
    pending: &mut BTreeMap<WatchId, WatchAccumulator>,
    watch_id: WatchId,
    root: PathBuf,
    events: Vec<WatchEvent>,
) {
    let acc = pending.entry(watch_id).or_insert_with(|| WatchAccumulator {
        root,
        needs_full_rescan: false,
        burst: BurstCoalescer::default(),
    });
    if acc.needs_full_rescan {
        return;
    }
    for ev in events {
        if matches!(ev, WatchEvent::OverflowRescanRequired) {
            acc.needs_full_rescan = true;
            acc.burst = BurstCoalescer::default();
            return;
        }
        acc.burst.push(ev);
    }
}
