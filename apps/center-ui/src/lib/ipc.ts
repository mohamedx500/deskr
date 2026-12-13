/** Typed Tauri 2 invoke & event bridge (zero direct fs/shell/http access). */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AssetCatalogsDto,
  AutostartStatusDto,
  BootstrapStateDto,
  CatalogDownloadProgress,
  DeskrConfig,
  DesktopWallpaperDto,
  LaunchTarget,
  LocaleBundleDto,
  NativeDialogKind,
  UpdateCheckDto,
  UpdateInstallProgressDto,
} from './types';

export function markReadyAndShow(): Promise<void> {
  return invoke<void>('mark_ready_and_show');
}

export function getBootstrapState(): Promise<BootstrapStateDto> {
  return invoke<BootstrapStateDto>('get_bootstrap_state');
}

export function getLocaleCatalog(locale: string): Promise<LocaleBundleDto> {
  return invoke<LocaleBundleDto>('get_locale_catalog', { locale });
}

export function sendIpc<T = unknown>(request: unknown): Promise<T> {
  return invoke<T>('send_ipc', { request });
}

export function saveConfig(config: DeskrConfig): Promise<boolean> {
  return invoke<boolean>('save_config', { config });
}

export function startDeskrEngine(): Promise<boolean> {
  return invoke<boolean>('start_deskr_engine');
}

export function refreshCatalogs(): Promise<AssetCatalogsDto> {
  return invoke<AssetCatalogsDto>('refresh_catalogs');
}

export function downloadCatalogAsset(entryId: string): Promise<CatalogDownloadProgress> {
  return invoke<CatalogDownloadProgress>('download_catalog_asset', { entryId });
}

export function copyToClipboard(text: string): Promise<void> {
  return invoke<void>('copy_to_clipboard', { text });
}

export function checkForUpdates(optIn: boolean): Promise<UpdateCheckDto> {
  return invoke<UpdateCheckDto>('check_for_updates', { optIn });
}

export function installVerifiedUpdate(): Promise<void> {
  return invoke<void>('install_verified_update');
}

export function cancelUpdateDownload(): Promise<void> {
  return invoke<void>('cancel_update_download');
}

export function openReleasePage(url: string): Promise<void> {
  return invoke<void>('open_release_page', { url });
}

export function openMicrosoftStorePage(): Promise<void> {
  return invoke<void>('open_microsoft_store_page');
}

export function getCurrentDesktopWallpaper(): Promise<DesktopWallpaperDto> {
  return invoke<DesktopWallpaperDto>('get_current_desktop_wallpaper');
}

export function pickNativeDialog(kind: NativeDialogKind): Promise<string[]> {
  return invoke<string[]>('pick_native_dialog', { kind });
}

export function getAutostartStatus(): Promise<AutostartStatusDto> {
  return invoke<AutostartStatusDto>('get_autostart_status');
}

export function setWindowsAutostart(enabled: boolean): Promise<AutostartStatusDto> {
  return invoke<AutostartStatusDto>('set_windows_autostart', { enabled });
}

export function openWindowsStartupSettings(): Promise<void> {
  return invoke<void>('open_windows_startup_settings');
}

export async function subscribeHostEvents(handlers: {
  onConnectionChanged: (connected: boolean, starting: boolean) => void;
  onHostEvent: (event: unknown) => void;
  onNavigate: (target: LaunchTarget) => void;
  onCatalogsReady: (catalogs: AssetCatalogsDto) => void;
  onCatalogDownload?: (progress: CatalogDownloadProgress) => void;
  onUpdateProgress?: (progress: UpdateInstallProgressDto) => void;
}): Promise<() => void> {
  const unsubs: UnlistenFn[] = [];
  unsubs.push(
    await listen<{ connected: boolean; starting?: boolean }>('deskr://connection-changed', (ev) => {
      handlers.onConnectionChanged(ev.payload.connected, ev.payload.starting ?? false);
    }),
  );
  unsubs.push(
    await listen<unknown>('deskr://host-event', (ev) => {
      handlers.onHostEvent(ev.payload);
    }),
  );
  unsubs.push(
    await listen<LaunchTarget>('deskr://navigate', (ev) => {
      handlers.onNavigate(ev.payload);
    }),
  );
  unsubs.push(
    await listen<AssetCatalogsDto>('deskr://catalogs-ready', (ev) => {
      handlers.onCatalogsReady(ev.payload);
    }),
  );
  if (handlers.onCatalogDownload) {
    const cb = handlers.onCatalogDownload;
    unsubs.push(
      await listen<CatalogDownloadProgress>('deskr://catalog-download', (ev) => {
        cb(ev.payload);
      }),
    );
  }
  if (handlers.onUpdateProgress) {
    const cb = handlers.onUpdateProgress;
    unsubs.push(
      await listen<UpdateInstallProgressDto>('deskr://update-progress', (ev) => {
        cb(ev.payload);
      }),
    );
  }
  return () => {
    for (const unsub of unsubs) {
      unsub();
    }
  };
}
