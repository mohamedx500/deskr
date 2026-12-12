//! Host-side verified on-demand online catalog download orchestration (`Phase 2`).

use std::sync::Arc;
use std::thread;

use deskr_core::{CatalogDownloadPhase, CatalogDownloadProgress};
use deskr_features::asset_library_live::discover_online_catalog;
use deskr_features::online_catalog_manager::{
    CatalogDownloadTracker, download_and_install_catalog_entry,
};
use deskr_ipc::{IpcErrorCode, IpcRequest, IpcResponse};
use deskr_platform::CatalogDownloader;

use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

/// Resident `--host` on-demand online catalog download state (`0` threads until requested).
#[derive(Default)]
pub struct HostCatalogRuntime {
    /// Shared live progress map for in-flight and completed catalog downloads.
    pub tracker: CatalogDownloadTracker,
    /// Hardened HTTPS catalog downloader (e.g. `WindowsCatalogDownloader`).
    pub downloader: Option<Arc<dyn CatalogDownloader>>,
}

/// Dispatches online catalog download/status IPC requests, returning `None` for other variants.
pub(crate) fn try_handle_catalog_ipc(
    ctx: &mut HostRuntimeContext,
    req: &IpcRequest,
) -> Option<IpcResponse> {
    match req {
        IpcRequest::GetCatalogDownloadStatus => Some(IpcResponse::CatalogDownloads(
            ctx.catalog.tracker.snapshot(),
        )),
        IpcRequest::DownloadOnlineCatalogAsset { asset_id } => {
            Some(start_online_catalog_download(ctx, asset_id))
        }
        _ => None,
    }
}

fn start_online_catalog_download(ctx: &mut HostRuntimeContext, asset_id: &str) -> IpcResponse {
    let Some(downloader) = ctx.catalog.downloader.clone() else {
        return err_resp(
            IpcErrorCode::Internal,
            "online catalog downloader unavailable on this platform",
        );
    };
    let Some(item) = discover_online_catalog()
        .into_iter()
        .find(|it| it.entry.id == asset_id)
    else {
        return err_resp(
            IpcErrorCode::NotFound,
            "requested asset_id was not found in verified online catalog",
        );
    };
    if let Some(cur) = ctx.catalog.tracker.get(asset_id)
        && matches!(
            cur.phase,
            CatalogDownloadPhase::Queued
                | CatalogDownloadPhase::Downloading
                | CatalogDownloadPhase::Verifying
                | CatalogDownloadPhase::Installing
        )
    {
        return IpcResponse::CatalogDownloads(ctx.catalog.tracker.snapshot());
    }
    let entry = item.entry;
    ctx.catalog.tracker.set(CatalogDownloadProgress {
        asset_id: entry.id.clone(),
        phase: CatalogDownloadPhase::Queued,
        bytes_downloaded: 0,
        total_bytes: entry.file_size_bytes,
        installed_path: None,
        error: None,
    });
    let paths = ctx.paths.clone();
    let tracker = ctx.catalog.tracker.clone();
    let _ = thread::Builder::new()
        .name(format!("deskr-dl-{}", entry.id))
        .spawn(move || {
            let _ =
                download_and_install_catalog_entry(&entry, &paths, downloader.as_ref(), &tracker);
        });
    IpcResponse::CatalogDownloads(ctx.catalog.tracker.snapshot())
}
