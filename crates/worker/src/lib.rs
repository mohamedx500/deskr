#![forbid(unsafe_code)]
//! Short-lived `--worker` mode entrypoint for heavy one-off background tasks.

use std::fs;
use std::path::Path;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{CursorRasterJobSpec, PreblurJobSpec, parse_svg_cursor, rasterize_svg_to_cur};
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{PlatformError, PreblurCodec};
use thiserror::Error;

/// Prefix for `--worker --job preblur:<manifest_json_path>` jobs.
pub const PREBLUR_JOB_PREFIX: &str = "preblur:";
/// Prefix for `--worker --job cursor-svg:<manifest_json_path>` jobs (`M2.3`).
pub const CURSOR_SVG_JOB_PREFIX: &str = "cursor-svg:";

/// Errors raised by `--worker` task execution.
#[derive(Debug, Error)]
pub enum WorkerError {
    /// Missing or unknown job descriptor.
    #[error("unknown worker job: {0}")]
    UnknownJob(String),
    /// Invalid or unreadable job manifest file.
    #[error("invalid worker job manifest: {0}")]
    InvalidManifest(String),
    /// Platform error while executing job.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Runs a short-lived `--worker` task stub when no platform codec is needed (`noop`).
pub fn run(job: Option<&str>) -> Result<(), WorkerError> {
    let job_name = job.unwrap_or("noop");
    if job_name.trim().is_empty() {
        return Err(WorkerError::UnknownJob(job_name.to_owned()));
    }
    if job_name != "noop" {
        return Err(WorkerError::UnknownJob(job_name.to_owned()));
    }
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        job = job_name,
        "initialized worker mode"
    );
    Ok(())
}

/// Executes a short-lived `--worker` job using the provided platform [`PreblurCodec`] and exits.
pub fn run_with_codec(job: Option<&str>, codec: &dyn PreblurCodec) -> Result<(), WorkerError> {
    let job_name = job.unwrap_or("noop");
    if job_name.trim().is_empty() {
        return Err(WorkerError::UnknownJob(job_name.to_owned()));
    }
    if job_name == "noop" {
        return run(Some("noop"));
    }
    if let Some(manifest_path) = job_name.strip_prefix(CURSOR_SVG_JOB_PREFIX) {
        let trimmed = manifest_path.trim();
        if trimmed.is_empty() {
            return Err(WorkerError::InvalidManifest(
                "missing cursor-svg manifest path".into(),
            ));
        }
        return run_cursor_svg_manifest(Path::new(trimmed));
    }
    if let Some(manifest_path) = job_name.strip_prefix(PREBLUR_JOB_PREFIX) {
        let trimmed = manifest_path.trim();
        if trimmed.is_empty() {
            return Err(WorkerError::InvalidManifest(
                "missing preblur manifest path".into(),
            ));
        }
        return run_preblur_manifest(Path::new(trimmed), codec);
    }
    Err(WorkerError::UnknownJob(job_name.to_owned()))
}

fn run_preblur_manifest(path: &Path, codec: &dyn PreblurCodec) -> Result<(), WorkerError> {
    let raw = fs::read_to_string(path).map_err(|err| {
        WorkerError::InvalidManifest(format!("failed to read {}: {err}", path.display()))
    })?;
    let spec = PreblurJobSpec::from_json_str(&raw)
        .map_err(|err| WorkerError::InvalidManifest(format!("bad preblur JSON: {err}")))?;
    codec.build_blurred_cache_png(&spec)?;
    let _ = fs::remove_file(path);
    tracing::info!(
        product = PRODUCT_NAME,
        out = %spec.out_png_path.display(),
        "completed preblur worker job"
    );
    Ok(())
}

fn run_cursor_svg_manifest(path: &Path) -> Result<(), WorkerError> {
    let raw = fs::read_to_string(path).map_err(|err| {
        WorkerError::InvalidManifest(format!("failed to read {}: {err}", path.display()))
    })?;
    let spec = CursorRasterJobSpec::from_json_str(&raw)
        .map_err(|err| WorkerError::InvalidManifest(format!("bad cursor-svg JSON: {err}")))?;
    for entry in &spec.entries {
        let svg_text = fs::read_to_string(&entry.svg_path).map_err(|err| {
            WorkerError::InvalidManifest(format!(
                "failed to read SVG {}: {err}",
                entry.svg_path.display()
            ))
        })?;
        let doc = parse_svg_cursor(&svg_text)
            .map_err(|err| WorkerError::InvalidManifest(format!("invalid SVG cursor: {err}")))?;
        let cur_bytes = rasterize_svg_to_cur(&doc, &spec.sizes_px, entry.hotspot_norm)
            .map_err(|err| WorkerError::InvalidManifest(format!("SVG rasterize failed: {err}")))?;
        if let Some(parent) = entry.out_cur_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| {
                PlatformError::OperationFailed(format!("mkdir {}: {err}", parent.display()))
            })?;
        }
        let tmp = entry.out_cur_path.with_extension("cur.tmp");
        fs::write(&tmp, &cur_bytes).map_err(|err| {
            PlatformError::OperationFailed(format!("write {}: {err}", tmp.display()))
        })?;
        if entry.out_cur_path.exists() {
            let _ = fs::remove_file(&entry.out_cur_path);
        }
        fs::rename(&tmp, &entry.out_cur_path).map_err(|err| {
            PlatformError::OperationFailed(format!(
                "rename {} -> {}: {err}",
                tmp.display(),
                entry.out_cur_path.display()
            ))
        })?;
    }
    let _ = fs::remove_file(path);
    tracing::info!(
        product = PRODUCT_NAME,
        count = spec.entries.len(),
        "completed cursor-svg worker job"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    use deskr_core::{RectI32, WallpaperPosition};
    use deskr_platform::DecodedBitmap;

    use super::*;

    struct MockCodec {
        seen: Mutex<Vec<PreblurJobSpec>>,
    }

    impl PreblurCodec for MockCodec {
        fn build_blurred_cache_png(&self, spec: &PreblurJobSpec) -> Result<(), PlatformError> {
            self.seen.lock().expect("lock").push(spec.clone());
            Ok(())
        }

        fn decode_cached_png_bgra(&self, _png_path: &Path) -> Result<DecodedBitmap, PlatformError> {
            Err(PlatformError::Unsupported("mock"))
        }
    }

    #[test]
    fn worker_rejects_empty_and_unknown_jobs_and_executes_preblur_manifest() {
        let codec = MockCodec {
            seen: Mutex::new(Vec::new()),
        };
        assert!(run(None).is_ok());
        assert!(run_with_codec(None, &codec).is_ok());
        assert!(matches!(run(Some("  ")), Err(WorkerError::UnknownJob(_))));
        assert!(matches!(
            run_with_codec(Some("unknown"), &codec),
            Err(WorkerError::UnknownJob(_))
        ));
        assert!(matches!(
            run_with_codec(Some("preblur:   "), &codec),
            Err(WorkerError::InvalidManifest(_))
        ));

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let manifest = std::env::temp_dir().join(format!(
            "deskr_worker_manifest_{}_{stamp}.json",
            std::process::id()
        ));
        let spec = PreblurJobSpec {
            wallpaper_path: Path::new("c:/wall.jpg").to_path_buf(),
            out_png_path: Path::new("c:/cache/out.png").to_path_buf(),
            monitor_bounds_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            target_rect_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            dpi: 96,
            blur_radius_px: 16,
            position: WallpaperPosition::Fill,
            bg_rgb: 0,
            max_edge_px: 960,
        };
        fs::write(&manifest, spec.to_json_string().expect("json")).expect("write manifest");

        let arg = format!("preblur:{}", manifest.display());
        run_with_codec(Some(&arg), &codec).expect("preblur job");
        assert_eq!(codec.seen.lock().expect("lock").as_slice(), &[spec]);
        assert!(!manifest.exists());
    }
}
