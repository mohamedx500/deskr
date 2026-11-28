//! Non-blocking cached pre-blurred wallpaper backdrop coordinator for frosted boxes.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use deskr_core::{MAX_PREBLUR_EDGE_PX, PreblurJobSpec, RectI32};
use deskr_platform::{MonitorWallpaperInfo, PlatformError, PreblurCodec, WallpaperQuery};
use deskr_ui_kit::{BitmapId, BoxBackdropView, Rect, RendererBackend};

use crate::wallpaper_blur_lru::{
    prune_preblur_png_lru, slot_cache_key, try_load_cached_gpu_bitmap,
};

/// Maximum cached pre-blur PNG entries retained on disk.
pub const MAX_PREBLUR_CACHE_ENTRIES: usize = 64;
/// Maximum total disk footprint (`16 MiB`) for pre-blur PNG cache entries.
pub const MAX_PREBLUR_CACHE_BYTES: u64 = 16 * 1024 * 1024;
/// Default physical blur radius applied to wallpaper backdrop crops.
pub const DEFAULT_PREBLUR_RADIUS_PX: u32 = 24;

/// Launches a one-shot `--worker --job preblur:<manifest>` job off the resident host thread.
pub trait PreblurJobLauncher: Send + Sync {
    /// Executes the pre-blur job described by `manifest_path` and returns on exit.
    fn run_preblur_job(&self, manifest_path: &Path) -> Result<(), PlatformError>;
}

struct PendingJob {
    key: String,
    manifest_path: PathBuf,
}

#[derive(Debug, Clone)]
struct MonitorBlurSlot {
    info: MonitorWallpaperInfo,
    cache_key: Option<String>,
    gpu_bitmap: Option<(BitmapId, u64, u32, u32)>,
}

/// Manages per-monitor wallpaper metadata, bounded PNG disk cache, `--worker` spawns, and GPU bitmaps.
pub struct WallpaperBackdropCache {
    cache_dir: PathBuf,
    monitors: Option<Vec<MonitorBlurSlot>>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    failed_keys: HashSet<String>,
    job_tx: Option<Sender<PendingJob>>,
    done_rx: Receiver<(String, bool)>,
    worker_thread: Option<JoinHandle<()>>,
}

impl WallpaperBackdropCache {
    /// Initializes a backdrop cache rooted at `cache_dir` with an optional non-blocking launcher.
    #[must_use]
    pub fn new(
        cache_dir: PathBuf,
        launcher: Option<Arc<dyn PreblurJobLauncher>>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        prune_preblur_cache_dir(
            &cache_dir,
            MAX_PREBLUR_CACHE_ENTRIES,
            MAX_PREBLUR_CACHE_BYTES,
        );
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let (done_tx, done_rx) = mpsc::channel::<(String, bool)>();
        let (job_tx, worker_thread) = if let Some(runner) = launcher {
            let (tx, rx) = mpsc::channel::<PendingJob>();
            let handle = thread::Builder::new()
                .name("deskr-preblur-coord".to_owned())
                .spawn(move || worker_coord_loop(rx, done_tx, &*runner, wakeup.as_deref()))
                .ok();
            (Some(tx), handle)
        } else {
            (None, None)
        };
        Self {
            cache_dir,
            monitors: None,
            in_flight,
            failed_keys: HashSet::new(),
            job_tx,
            done_rx,
            worker_thread,
        }
    }

    /// Drains completed `--worker` pre-blur jobs; returns `true` if any succeeded and needs redraw.
    pub fn drain_completed(&mut self) -> bool {
        let mut any_ok = false;
        while let Ok((key, ok)) = self.done_rx.try_recv() {
            if let Ok(mut set) = self.in_flight.lock() {
                set.remove(&key);
            }
            if ok {
                self.failed_keys.remove(&key);
                any_ok = true;
            } else {
                self.failed_keys.insert(key);
            }
        }
        any_ok
    }

    /// Invalidates cached monitor wallpaper metadata and destroys GPU bitmaps.
    pub fn invalidate_wallpapers(&mut self, renderer: &mut dyn RendererBackend) {
        self.release_gpu_resources(renderer);
        self.monitors = None;
        self.failed_keys.clear();
    }

    /// Immediately releases all GPU `BitmapId`s (zero idle GPU/CPU backdrop overhead).
    pub fn release_gpu_resources(&mut self, renderer: &mut dyn RendererBackend) {
        if let Some(ref mut slots) = self.monitors {
            for slot in slots {
                if let Some((bmp, _, _, _)) = slot.gpu_bitmap.take() {
                    let _ = renderer.destroy_bitmap(bmp);
                }
            }
        }
    }

    /// Resolves a frosted backdrop crop for a box at `box_px`, spawning `--worker` on cache miss.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_box_backdrop(
        &mut self,
        query: &dyn WallpaperQuery,
        codec: &dyn PreblurCodec,
        renderer: &mut dyn RendererBackend,
        box_px: RectI32,
        visible_ratio: f32,
        dpi: u32,
        should_render_glass: bool,
    ) -> Option<BoxBackdropView> {
        if !should_render_glass {
            self.release_gpu_resources(renderer);
            return None;
        }
        self.ensure_monitors_queried(query);
        let slots = self.monitors.as_mut()?;
        let slot_idx = find_slot_for_box(slots, box_px)?;
        let slot = &mut slots[slot_idx];
        let Some(img_path) = slot.info.image_path.clone() else {
            if let Some((bmp, _, _, _)) = slot.gpu_bitmap.take() {
                let _ = renderer.destroy_bitmap(bmp);
            }
            return None;
        };

        let key = slot_cache_key(&slot.info, &img_path, dpi, DEFAULT_PREBLUR_RADIUS_PX);
        let epoch = renderer.bitmap_epoch();
        sync_slot_key_and_gpu(slot, &key, epoch, renderer);
        let png_path = self.cache_dir.join(format!("{key}.png"));
        if slot.gpu_bitmap.is_none() {
            slot.gpu_bitmap = try_load_cached_gpu_bitmap(codec, renderer, &png_path, epoch);
        }
        if let Some((bmp, _, bmp_w, bmp_h)) = slot.gpu_bitmap {
            return Some(compute_box_backdrop_view(
                bmp,
                bmp_w,
                bmp_h,
                slot.info.bounds_px,
                box_px,
                visible_ratio,
            ));
        }

        if !self.failed_keys.contains(&key) {
            submit_preblur_job(
                &self.cache_dir,
                &self.in_flight,
                self.job_tx.as_ref(),
                &key,
                &img_path,
                &png_path,
                &slot.info,
                dpi,
            );
        }
        None
    }

    fn ensure_monitors_queried(&mut self, query: &dyn WallpaperQuery) {
        if self.monitors.is_some() {
            return;
        }
        if let Ok(list) = query.query_monitor_wallpapers() {
            self.monitors = Some(
                list.into_iter()
                    .map(|info| MonitorBlurSlot {
                        info,
                        cache_key: None,
                        gpu_bitmap: None,
                    })
                    .collect(),
            );
        }
    }

    /// Returns number of monitors currently tracked with an uploaded GPU backdrop bitmap.
    #[must_use]
    pub fn gpu_bitmap_count(&self) -> usize {
        self.monitors.as_ref().map_or(0, |list| {
            list.iter().filter(|s| s.gpu_bitmap.is_some()).count()
        })
    }
}

fn sync_slot_key_and_gpu(
    slot: &mut MonitorBlurSlot,
    key: &str,
    epoch: u64,
    renderer: &mut dyn RendererBackend,
) {
    if slot.cache_key.as_deref() != Some(key) {
        if let Some((old_bmp, _, _, _)) = slot.gpu_bitmap.take() {
            let _ = renderer.destroy_bitmap(old_bmp);
        }
        slot.cache_key = Some(key.to_owned());
    } else if slot.gpu_bitmap.is_some_and(|(_, e, _, _)| e != epoch) {
        slot.gpu_bitmap = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn submit_preblur_job(
    cache_dir: &Path,
    in_flight: &Arc<Mutex<HashSet<String>>>,
    job_tx: Option<&Sender<PendingJob>>,
    key: &str,
    wallpaper_path: &Path,
    out_png_path: &Path,
    info: &MonitorWallpaperInfo,
    dpi: u32,
) {
    let Some(tx) = job_tx else {
        return;
    };
    let Ok(mut set) = in_flight.lock() else {
        return;
    };
    if !set.insert(key.to_owned()) {
        return;
    }
    drop(set);

    let manifest_path = cache_dir.join(format!("{key}.job.json"));
    let spec = PreblurJobSpec {
        wallpaper_path: wallpaper_path.to_path_buf(),
        out_png_path: out_png_path.to_path_buf(),
        monitor_bounds_px: info.bounds_px,
        target_rect_px: info.bounds_px,
        dpi: dpi.max(96),
        blur_radius_px: DEFAULT_PREBLUR_RADIUS_PX,
        position: info.position,
        bg_rgb: info.bg_color_rgb,
        max_edge_px: MAX_PREBLUR_EDGE_PX,
    };
    let ok = fs::create_dir_all(cache_dir).is_ok()
        && spec
            .to_json_string()
            .ok()
            .is_some_and(|json| fs::write(&manifest_path, json).is_ok())
        && tx
            .send(PendingJob {
                key: key.to_owned(),
                manifest_path: manifest_path.clone(),
            })
            .is_ok();
    if !ok {
        let _ = fs::remove_file(&manifest_path);
        if let Ok(mut set) = in_flight.lock() {
            set.remove(key);
        }
    } else {
        prune_preblur_png_lru(
            cache_dir,
            MAX_PREBLUR_CACHE_ENTRIES,
            MAX_PREBLUR_CACHE_BYTES,
        );
    }
}

impl Drop for WallpaperBackdropCache {
    fn drop(&mut self) {
        self.job_tx = None;
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
    }
}

fn worker_coord_loop(
    rx: Receiver<PendingJob>,
    done_tx: Sender<(String, bool)>,
    launcher: &dyn PreblurJobLauncher,
    wakeup: Option<&(dyn Fn() + Send + Sync)>,
) {
    while let Ok(job) = rx.recv() {
        let ok = launcher.run_preblur_job(&job.manifest_path).is_ok();
        let _ = fs::remove_file(&job.manifest_path);
        let _ = done_tx.send((job.key, ok));
        if let Some(cb) = wakeup {
            cb();
        }
    }
}

fn find_slot_for_box(slots: &[MonitorBlurSlot], box_px: RectI32) -> Option<usize> {
    if slots.is_empty() {
        return None;
    }
    let cx = box_px.x + box_px.width / 2;
    let cy = box_px.y + box_px.height / 2;
    slots
        .iter()
        .position(|s| {
            let r = s.info.bounds_px;
            cx >= r.x && cx < r.x + r.width && cy >= r.y && cy < r.y + r.height
        })
        .or(Some(0))
}

fn compute_box_backdrop_view(
    bitmap: BitmapId,
    bmp_w: u32,
    bmp_h: u32,
    mon_px: RectI32,
    box_px: RectI32,
    visible_ratio: f32,
) -> BoxBackdropView {
    let mw = mon_px.width.max(1) as f32;
    let mh = mon_px.height.max(1) as f32;
    let sx = (bmp_w.max(1) as f32) / mw;
    let sy = (bmp_h.max(1) as f32) / mh;
    let ratio = visible_ratio.clamp(0.02, 1.0);
    let mx0 = mon_px.x as f32;
    let my0 = mon_px.y as f32;
    let mx1 = mx0 + mw;
    let my1 = my0 + mh;
    let bx0 = box_px.x as f32;
    let by0 = box_px.y as f32;
    let bx1 = bx0 + box_px.width.max(1) as f32;
    let by1 = by0 + box_px.height.max(1) as f32 * ratio;
    let ix0 = bx0.max(mx0).min(mx1);
    let iy0 = by0.max(my0).min(my1);
    let ix1 = bx1.max(ix0).min(mx1);
    let iy1 = by1.max(iy0).min(my1);
    let x = ((ix0 - mx0) * sx).clamp(0.0, (bmp_w.saturating_sub(1)) as f32);
    let y = ((iy0 - my0) * sy).clamp(0.0, (bmp_h.saturating_sub(1)) as f32);
    let w = ((ix1 - ix0) * sx).clamp(1.0, (bmp_w as f32 - x).max(1.0));
    let h = ((iy1 - iy0) * sy).clamp(1.0, (bmp_h as f32 - y).max(1.0));
    BoxBackdropView {
        bitmap,
        src: Some(Rect::new(x, y, w, h)),
    }
}

pub use crate::wallpaper_blur_lru::prune_preblur_cache_dir;

#[cfg(test)]
#[path = "wallpaper_blur_tests.rs"]
mod tests;
