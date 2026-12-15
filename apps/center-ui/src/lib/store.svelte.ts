/** Reactive Svelte 5 Control Center state store (IPC + offline fallback + live locale/theme/search). */

import {
  cancelUpdateDownload,
  checkForUpdates,
  copyToClipboard,
  downloadCatalogAsset,
  getAutostartStatus,
  getBootstrapState,
  getLocaleCatalog,
  installVerifiedUpdate,
  openMicrosoftStorePage,
  openReleasePage,
  openWindowsStartupSettings,
  pickNativeDialog,
  refreshCatalogs,
  saveConfig,
  sendIpc,
  setWindowsAutostart,
  startDeskrEngine,
  subscribeHostEvents,
} from './ipc';
import type {
  BootstrapStateDto,
  BoxDetailsInfo,
  CatalogDownloadProgress,
  DeskrConfig,
  LaunchTarget,
  NativeDialogKind,
  NavTabId,
  PersonalizationConfig,
  PersonalizationSubTab,
  ThemeMode,
  UpdateCheckDto,
  UpdateInstallProgressDto,
} from './types';

export interface SearchHit {
  kind: 'section' | 'box' | 'wallpaper' | 'cursor' | 'theme';
  tab: NavTabId;
  title: string;
  subtitle: string;
  id: string;
  boxId?: number;
}

class CenterStore {
  data = $state<BootstrapStateDto | null>(null);
  loading = $state(true);
  startingEngine = $state(false);
  exitingSafeMode = $state(false);
  busy = $state(false);
  startupError = $state<string | null>(null);
  statusNotice = $state<string | null>(null);
  configSyncing = $state(false);
  updateResult = $state<UpdateCheckDto | null>(null);
  updateProgress = $state<UpdateInstallProgressDto | null>(null);
  checkingUpdates = $state(false);
  updateError = $state<string | null>(null);
  updating = $state(false);
  cancellingUpdate = $state(false);
  wizardDismissed = $state(false);
  downloads = $state<Record<string, CatalogDownloadProgress>>({});

  activeTab = $state<NavTabId>('boxes');
  personalizationSubTab = $state<PersonalizationSubTab>('themes');
  activeBoxId = $state<number | null>(null);
  searchQuery = $state('');
  commandPaletteOpen = $state(false);
  windowFocused = $state(true);

  private unsubEvents: (() => void) | null = null;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;
  private configInFlight = false;
  private configDrainPromise: Promise<boolean> | null = null;
  private configGen = 0;
  private lastConfirmedConfig: DeskrConfig | null = null;
  private pendingConfig: {
    cfg: DeskrConfig;
    skipRefresh: boolean;
    refreshAfterMs?: number;
    notice?: string;
  } | null = null;
  private configDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  private refreshDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  private refreshInFlight: Promise<void> | null = null;
  private refreshQueued = false;

  connected = $derived(this.data?.connected ?? false);
  safeMode = $derived(Boolean(this.data?.host_status?.safe_mode));
  safeModeReason = $derived(this.data?.host_status?.safe_mode_reason ?? null);
  isElevated = $derived(Boolean(this.data?.os_compat?.is_elevated));
  locale = $derived(this.data?.locale_bundle.locale ?? 'en');
  direction = $derived<'ltr' | 'rtl'>(this.data?.locale_bundle.direction ?? 'ltr');
  reducedMotion = $derived(this.data?.os_prefs.reduced_motion ?? false);
  showWizard = $derived(
    !this.loading &&
      !this.wizardDismissed &&
      this.data !== null &&
      !this.data.config.general.first_run_completed,
  );

  resolvedTheme = $derived<'dark' | 'light' | 'high_contrast'>(this.computeResolvedTheme());

  private computeResolvedTheme(): 'dark' | 'light' | 'high_contrast' {
    const mode: ThemeMode = this.data?.config.appearance.theme_mode ?? 'dark';
    const os = this.data?.os_prefs;
    if (mode === 'high_contrast' || os?.high_contrast) {
      return 'high_contrast';
    }
    if (mode === 'light') return 'light';
    if (mode === 'dark') return 'dark';
    return os?.dark_mode === false ? 'light' : 'dark';
  }

  t(
    section: 'center' | 'wizard' | 'widgets' | 'tray' | 'box_ui' | 'box_menu',
    key: string,
    fallback: string,
  ): string {
    return this.data?.locale_bundle.strings[section]?.[key] ?? fallback;
  }

  l(en: string, ar: string): string {
    return this.locale === 'ar' ? ar : en;
  }

  notify(msg: string): void {
    this.statusNotice = msg;
    if (this.noticeTimer) clearTimeout(this.noticeTimer);
    this.noticeTimer = setTimeout(() => {
      if (this.statusNotice === msg) this.statusNotice = null;
    }, 4500);
  }

  searchHits = $derived.by((): SearchHit[] => {
    const q = this.searchQuery.trim().toLowerCase();
    if (!q || !this.data) return [];
    const hits: SearchHit[] = [];

    const sections: Array<{ id: NavTabId; label: string; keywords: string }> = [
      { id: 'boxes', label: this.t('center', 'nav_boxes', 'Boxes'), keywords: 'boxes desktop layout tabs rules opacity freeze' },
      { id: 'wallpapers', label: this.t('center', 'nav_wallpapers', 'Wallpapers'), keywords: 'wallpapers background slideshow day night live video 4k cc0 autopause' },
      { id: 'personalization', label: this.l('Personalization', 'التخصيص'), keywords: 'personalization themes taskbar dock acrylic bubbles squircle start menu everblush desktop icons apple samsung circular mouse cursors accent oklab' },
      { id: 'widgets', label: this.t('center', 'nav_widgets', 'Widgets'), keywords: 'widgets clock calendar notes pomodoro ics' },
      { id: 'snapshots', label: this.t('center', 'snapshots_heading', 'Snapshots'), keywords: 'snapshots backup restore history' },
      { id: 'settings', label: this.t('center', 'nav_settings', 'Settings'), keywords: 'settings general hotkeys autostart language arabic rtl hide icons restore' },
      { id: 'diagnostics', label: this.l('Diagnostics', 'التشخيص'), keywords: 'diagnostics logs safe mode journal recovery report' },
      { id: 'about', label: this.l('About', 'حول البرنامج'), keywords: 'about version license updates open source bibata' },
    ];
    for (const s of sections) {
      if (s.label.toLowerCase().includes(q) || s.keywords.includes(q)) {
        hits.push({ kind: 'section', tab: s.id, title: s.label, subtitle: s.id, id: `sec:${s.id}` });
      }
    }
    for (const b of this.data.boxes) {
      if (b.title.toLowerCase().includes(q)) {
        hits.push({
          kind: 'box',
          tab: 'boxes',
          title: b.title,
          subtitle: `${b.item_count} ${this.l('items', 'عناصر')}`,
          id: `box:${b.id}`,
          boxId: b.id,
        });
      }
    }
    for (const w of this.data.catalogs.wallpapers) {
      if (w.title.toLowerCase().includes(q) || w.author.toLowerCase().includes(q) || w.tone.includes(q)) {
        hits.push({
          kind: 'wallpaper',
          tab: 'wallpapers',
          title: w.title,
          subtitle: `${w.author} · ${w.license}`,
          id: `wp:${w.id}`,
        });
      }
    }
    for (const c of this.data.catalogs.cursor_packs) {
      if (
        c.name.toLowerCase().includes(q) ||
        c.author.toLowerCase().includes(q) ||
        c.license.toLowerCase().includes(q)
      ) {
        hits.push({
          kind: 'cursor',
          tab: 'cursors',
          title: c.name,
          subtitle: `${c.author} · ${c.license}`,
          id: `cur:${c.id}`,
        });
      }
    }
    for (const th of this.data.catalogs.themes) {
      if (th.name.toLowerCase().includes(q) || th.id.includes(q)) {
        hits.push({
          kind: 'theme',
          tab: 'themes',
          title: th.name,
          subtitle: `${th.theme_mode} · ${th.cursor_pack_id}`,
          id: `th:${th.id}`,
        });
      }
    }
    return hits.slice(0, 14);
  });

  async init(): Promise<void> {
    this.loading = true;
    this.startupError = null;
    try {
      const state = await getBootstrapState();
      this.data = state;
      this.startingEngine = state.engine_starting;
      this.lastConfirmedConfig = JSON.parse(JSON.stringify(state.config)) as DeskrConfig;
      this.activeBoxId = state.selected_box?.id ?? state.boxes[0]?.id ?? null;
      this.applyLaunchTarget(state.launch_target);
      this.syncDocumentAttributes();

      this.unsubEvents?.();
      this.unsubEvents = await subscribeHostEvents({
        onConnectionChanged: (connected, starting) => {
          const wasStarting = this.startingEngine;
          this.startingEngine = !connected && starting;
          if (this.data) {
            this.data = { ...this.data, connected, engine_starting: this.startingEngine };
          }
          if (connected || (wasStarting && !starting)) {
            void this.refresh();
          }
        },
        onHostEvent: () => {
          this.scheduleRefresh(140);
        },
        onNavigate: (target) => {
          this.applyLaunchTarget(target);
        },
        onCatalogsReady: (catalogs) => {
          if (this.data) {
            this.data = { ...this.data, catalogs, catalogs_ready: true };
          }
        },
        onCatalogDownload: (progress) => {
          this.downloads = { ...this.downloads, [progress.asset_id]: progress };
        },
        onUpdateProgress: (progress) => {
          if (progress.phase === 'cancelled') {
            this.updating = false;
            this.cancellingUpdate = false;
            this.updateProgress = null;
            this.updateError = null;
            return;
          }
          if (progress.phase === 'failed') {
            this.updating = false;
            this.cancellingUpdate = false;
          }
          this.updateProgress = progress;
        },
      });
      if (state.os_compat?.is_store_packaged) {
        this.updateResult = { status: 'managed_by_store' };
      } else if (state.config.general.check_for_updates) {
        void checkForUpdates(true)
          .then((res) => {
            this.updateResult = res;
            if (res.status === 'update_available') {
              this.notify(
                this.l(
                  `Deskr ${res.version} is available — open About to install`,
                  `يتوفر تحديث Deskr ${res.version} — افتح "حول البرنامج" للتثبيت`,
                ),
              );
            }
          })
          .catch(() => {});
      }
      if (!state.catalogs_ready) {
        void refreshCatalogs()
          .then((catalogs) => {
            if (this.data && !this.data.catalogs_ready) {
              this.data = { ...this.data, catalogs, catalogs_ready: true };
            }
          })
          .catch(() => {});
      }
    } catch (err) {
      this.startupError = err instanceof Error ? err.message : String(err);
    } finally {
      this.loading = false;
    }
  }

  scheduleRefresh(delayMs = 120): void {
    if (this.refreshDebounceTimer) clearTimeout(this.refreshDebounceTimer);
    this.refreshDebounceTimer = setTimeout(() => {
      this.refreshDebounceTimer = null;
      if (!this.configInFlight && this.pendingConfig === null) {
        void this.refresh();
      }
    }, delayMs);
  }

  async refresh(): Promise<void> {
    if (this.refreshInFlight) {
      this.refreshQueued = true;
      return this.refreshInFlight;
    }
    this.refreshInFlight = this.doRefresh();
    try {
      await this.refreshInFlight;
    } finally {
      this.refreshInFlight = null;
      if (this.refreshQueued) {
        this.refreshQueued = false;
        void this.refresh();
      }
    }
  }

  private async doRefresh(): Promise<void> {
    try {
      const prev = this.data;
      const prevBox = this.activeBoxId;
      const startGen = this.configGen;
      const next = await getBootstrapState();
      if (prev?.catalogs_ready && !next.catalogs_ready) {
        next.catalogs = prev.catalogs;
        next.catalogs_ready = true;
      } else if (
        prev?.catalogs_ready &&
        next.catalogs_ready &&
        prev.catalogs.wallpapers.length === next.catalogs.wallpapers.length &&
        prev.catalogs.live_wallpapers.length === next.catalogs.live_wallpapers.length &&
        prev.catalogs.cursor_packs.length === next.catalogs.cursor_packs.length &&
        prev.catalogs.themes.length === next.catalogs.themes.length &&
        prev.catalogs.online_catalog.length === next.catalogs.online_catalog.length
      ) {
        // Keep stable object identity across status refreshes so MediaImage cards never re-evaluate.
        next.catalogs = prev.catalogs;
      }
      // Never let a stale refresh overwrite newer optimistic local preset/slider changes.
      if (
        this.data &&
        (this.configInFlight || this.pendingConfig !== null || this.configGen !== startGen)
      ) {
        next.config = this.data.config;
        next.locale_bundle = this.data.locale_bundle;
      } else {
        this.lastConfirmedConfig = JSON.parse(JSON.stringify(next.config)) as DeskrConfig;
      }
      this.data = next;
      this.startingEngine = !next.connected && next.engine_starting;
      if (prevBox !== null && next.boxes.some((b) => b.id === prevBox)) {
        this.activeBoxId = prevBox;
        if (next.connected && next.selected_box?.id !== prevBox) {
          await this.loadBoxDetails(prevBox);
        }
      } else {
        this.activeBoxId = next.selected_box?.id ?? next.boxes[0]?.id ?? null;
      }
      this.syncDocumentAttributes();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async loadBoxDetails(boxId: number): Promise<void> {
    this.activeBoxId = boxId;
    if (!this.connected) return;
    try {
      const resp = await sendIpc<{ BoxDetails?: BoxDetailsInfo }>({ GetBoxDetails: boxId });
      if (resp?.BoxDetails && this.data) {
        this.data = { ...this.data, selected_box: resp.BoxDetails };
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  applyOptimisticConfig(
    mutator: (cfg: DeskrConfig) => void,
    activeThemeId?: string | null,
  ): void {
    if (!this.data) return;
    const next = JSON.parse(JSON.stringify(this.data.config)) as DeskrConfig;
    mutator(next);
    this.configGen += 1;
    const nextThemeStatus =
      activeThemeId !== undefined && this.data.theme_status
        ? { ...this.data.theme_status, active_theme_id: activeThemeId }
        : this.data.theme_status;
    this.data = { ...this.data, config: next, theme_status: nextThemeStatus };
    this.syncDocumentAttributes();
  }

  async runIpc<T = unknown>(
    request: unknown,
    successNotice?: string,
    opts?: { deferRefresh?: boolean },
  ): Promise<T | null> {
    const deferRefresh = opts?.deferRefresh ?? false;
    if (!deferRefresh) this.busy = true;
    try {
      const resp = await sendIpc<T>(request);
      if (resp && typeof resp === 'object' && 'Error' in resp) {
        const msg = (resp as { Error: { message?: string } }).Error?.message ?? 'Host returned error';
        this.notify(msg);
        return null;
      }
      if (successNotice) this.notify(successNotice);
      if (deferRefresh) {
        this.scheduleRefresh(150);
      } else {
        await this.refresh();
      }
      return resp;
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      if (!deferRefresh) this.busy = false;
    }
  }

  async updateConfig(
    mutator: (cfg: DeskrConfig) => void,
    successNotice?: string,
    opts?: { debounceMs?: number; skipRefresh?: boolean; refreshAfterMs?: number },
  ): Promise<boolean> {
    if (!this.data) return false;
    if (this.lastConfirmedConfig === null) {
      this.lastConfirmedConfig = JSON.parse(JSON.stringify(this.data.config)) as DeskrConfig;
    }
    const next = JSON.parse(JSON.stringify(this.data.config)) as DeskrConfig;
    mutator(next);
    this.configGen += 1;
    try {
      const prevLocale = this.data.config.general.locale;
      const nextLocale = next.general.locale;
      const localeBundle =
        nextLocale !== prevLocale ? await getLocaleCatalog(nextLocale) : this.data.locale_bundle;
      // Optimistic immediate UI update, reconciled/rolled back if saveConfig fails.
      this.data = { ...this.data, config: next, locale_bundle: localeBundle };
      this.syncDocumentAttributes();

      // Single-flight latest-wins slot: overwrites any superseded pending edit (never FIFO queued!).
      const skipRefresh = opts?.skipRefresh ?? false;
      const prevPending = this.pendingConfig;
      const refreshAfterMs = opts?.refreshAfterMs ?? prevPending?.refreshAfterMs;
      this.pendingConfig = {
        cfg: next,
        skipRefresh: skipRefresh && (prevPending?.skipRefresh ?? true),
        refreshAfterMs,
        notice: successNotice ?? prevPending?.notice,
      };

      const debounceMs = opts?.debounceMs ?? 0;
      if (debounceMs > 0) {
        // Coalesced throttle: if a drain is already running it will pick up `this.pendingConfig`
        // right after the in-flight save completes; otherwise arm ONE timer without resetting it
        // on continuous 60-144Hz drags so live opacity updates smoothly while dragging.
        if (!this.configDrainPromise && this.configDebounceTimer === null) {
          this.configDebounceTimer = setTimeout(() => {
            this.configDebounceTimer = null;
            void this.drainConfigCoalesced();
          }, debounceMs);
        }
        return true;
      }
      this.clearConfigDebounceTimer();
      return await this.drainConfigCoalesced();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  private clearConfigDebounceTimer(): void {
    if (this.configDebounceTimer !== null) {
      clearTimeout(this.configDebounceTimer);
      this.configDebounceTimer = null;
    }
  }

  private drainConfigCoalesced(): Promise<boolean> {
    if (this.configDrainPromise) {
      return this.configDrainPromise;
    }
    if (this.pendingConfig === null) {
      return Promise.resolve(true);
    }
    this.configInFlight = true;
    this.configSyncing = true;
    // Clear `this.configDrainPromise` only in an async `.then` handler so it always runs strictly
    // after `this.configDrainPromise = drain` is assigned (preventing a zero-await drain from
    // permanently locking `configDrainPromise` to a resolved Promise).
    const drain: Promise<boolean> = this.runConfigDrain().then(
      (result) => this.finishConfigDrain(drain, result),
      () =>
        this.finishConfigDrain(drain, {
          ok: false,
          lastConnected: this.connected,
          shouldRefresh: false,
        }),
    );
    this.configDrainPromise = drain;
    return drain;
  }

  private async runConfigDrain(): Promise<{
    ok: boolean;
    lastConnected: boolean;
    shouldRefresh: boolean;
    refreshAfterMs?: number;
    finalNotice?: string;
  }> {
    let ok = true;
    let shouldRefresh = false;
    let refreshAfterMs: number | undefined;
    let finalNotice: string | undefined;
    let lastConnected = this.connected;
    try {
      while (this.pendingConfig !== null) {
        this.clearConfigDebounceTimer();
        const latest = this.pendingConfig;
        this.pendingConfig = null;
        const isConnected = await saveConfig(latest.cfg);
        lastConnected = isConnected;
        if (this.data && this.data.connected !== isConnected) {
          this.data = { ...this.data, connected: isConnected };
        }
        this.lastConfirmedConfig = JSON.parse(JSON.stringify(latest.cfg)) as DeskrConfig;
        if (latest.notice) {
          finalNotice = latest.notice;
        }
        if (!latest.skipRefresh) {
          shouldRefresh = true;
        }
        if (latest.refreshAfterMs !== undefined) {
          refreshAfterMs = latest.refreshAfterMs;
        }
      }
    } catch (err) {
      ok = false;
      // Revert unconfirmed optimistic state so UI Active badges always match real host state.
      if (this.data && this.lastConfirmedConfig && this.pendingConfig === null) {
        this.data = {
          ...this.data,
          config: JSON.parse(JSON.stringify(this.lastConfirmedConfig)) as DeskrConfig,
        };
        this.syncDocumentAttributes();
      }
      this.notify(err instanceof Error ? err.message : String(err));
      this.scheduleRefresh(80);
    }
    return { ok, lastConnected, shouldRefresh, refreshAfterMs, finalNotice };
  }

  private finishConfigDrain(
    drain: Promise<boolean>,
    result: {
      ok: boolean;
      lastConnected: boolean;
      shouldRefresh: boolean;
      refreshAfterMs?: number;
      finalNotice?: string;
    },
  ): Promise<boolean> | boolean {
    if (this.configDrainPromise === drain) {
      this.configDrainPromise = null;
    }
    this.configInFlight = false;
    this.configSyncing = false;
    if (result.ok && result.finalNotice) {
      if (result.lastConnected) {
        this.notify(result.finalNotice);
      } else {
        this.notify(
          this.l(
            'Saved offline — start Deskr Engine to apply live taskbar changes.',
            'تم الحفظ دون اتصال — شغّل محرك Deskr لتطبيق التغييرات مباشرة.',
          ),
        );
      }
    }
    if (this.pendingConfig !== null && this.configDebounceTimer === null) {
      if (result.shouldRefresh) {
        this.pendingConfig.skipRefresh = false;
      } else if (
        result.refreshAfterMs !== undefined &&
        this.pendingConfig.refreshAfterMs === undefined
      ) {
        this.pendingConfig.refreshAfterMs = result.refreshAfterMs;
      }
      return this.drainConfigCoalesced();
    }
    if (result.ok && result.lastConnected) {
      if (result.shouldRefresh) {
        this.scheduleRefresh(100);
      } else if (result.refreshAfterMs !== undefined) {
        this.scheduleRefresh(result.refreshAfterMs);
      }
    }
    return result.ok;
  }

  async reloadCatalogs(): Promise<void> {
    try {
      const catalogs = await refreshCatalogs();
      if (this.data) {
        this.data = { ...this.data, catalogs, catalogs_ready: true };
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async downloadFromCatalog(entryId: string, label: string): Promise<CatalogDownloadProgress | null> {
    this.downloads = {
      ...this.downloads,
      [entryId]: {
        asset_id: entryId,
        phase: 'queued',
        bytes_downloaded: 0,
        total_bytes: 0,
        installed_path: null,
        error: null,
      },
    };
    try {
      const result = await downloadCatalogAsset(entryId);
      this.downloads = { ...this.downloads, [entryId]: result };
      this.notify(this.l(`Installed ${label}`, `تم تثبيت ${label}`));
      return result;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.notify(msg);
      return null;
    }
  }

  async pickDialog(kind: NativeDialogKind): Promise<string[]> {
    try {
      return await pickNativeDialog(kind);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async copyDiagnostics(): Promise<void> {
    try {
      let text = '';
      if (this.connected) {
        const resp = await sendIpc<{ DiagnosticReport?: { text: string } }>('GetDiagnosticReport');
        text = resp?.DiagnosticReport?.text ?? '';
      }
      if (!text && this.data) {
        text = [
          `Deskr Control Center v1.0.5`,
          `OS: ${this.data.os_build}`,
          `Mode: ${this.data.is_portable ? 'Portable' : 'Installed'}`,
          `Engine: ${this.connected ? 'Connected' : 'Offline'}`,
          `Config: ${this.data.config_path}`,
        ].join('\n');
      }
      await copyToClipboard(text);
      this.notify(this.t('center', 'copied_diagnostics', 'Diagnostics copied to clipboard'));
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async refreshAutostartStatus(): Promise<void> {
    if (!this.data) return;
    try {
      const status = await getAutostartStatus();
      if (!this.data) return;
      const prev = this.data.autostart_status;
      if (
        prev.enabled !== status.enabled ||
        prev.disabled_by_user !== status.disabled_by_user ||
        prev.disabled_by_policy !== status.disabled_by_policy ||
        this.data.config.general.autostart !== status.enabled
      ) {
        const nextCfg = JSON.parse(JSON.stringify(this.data.config)) as DeskrConfig;
        nextCfg.general.autostart = status.enabled;
        this.data = { ...this.data, autostart_status: status, config: nextCfg };
      }
    } catch {
      // Quietly ignore focus-probe errors.
    }
  }

  async setAutostart(enabled: boolean): Promise<void> {
    if (!this.data) return;
    this.busy = true;
    try {
      const status = await setWindowsAutostart(enabled);
      if (this.data) {
        const nextCfg = JSON.parse(JSON.stringify(this.data.config)) as DeskrConfig;
        nextCfg.general.autostart = status.enabled;
        this.data = { ...this.data, autostart_status: status, config: nextCfg };
      }
      if (enabled && !status.enabled && status.disabled_by_user) {
        this.notify(
          this.l(
            'Deskr startup was disabled in Windows Task Manager — re-enable it in Windows Startup Apps.',
            'تم تعطيل بدء تشغيل Deskr من مدير مهام ويندوز — أعد تفعيله من إعدادات بدء التشغيل.',
          ),
        );
      } else if (enabled && !status.enabled && status.disabled_by_policy) {
        this.notify(
          this.l(
            'Startup apps are managed by your organization policy.',
            'يتم التحكم في تطبيقات بدء التشغيل بواسطة سياسة المؤسسة.',
          ),
        );
      } else {
        this.notify(
          status.enabled
            ? this.l('Deskr will start automatically with Windows', 'سيعمل Deskr تلقائياً عند بدء ويندوز')
            : this.l('Windows startup disabled', 'تم إيقاف التشغيل التلقائي مع ويندوز'),
        );
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    } finally {
      this.busy = false;
    }
  }

  async openStartupSettings(): Promise<void> {
    try {
      await openWindowsStartupSettings();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async runUpdateCheck(): Promise<void> {
    if (!this.data || this.checkingUpdates || this.updating) return;
    if (this.data.os_compat?.is_store_packaged) {
      this.updateResult = { status: 'managed_by_store' };
      this.updateError = null;
      return;
    }
    this.checkingUpdates = true;
    this.updateError = null;
    this.updateProgress = null;
    try {
      // Explicit user-triggered check always opts in for this single check.
      this.updateResult = await checkForUpdates(true);
    } catch (err) {
      const raw = err instanceof Error ? err.message : String(err);
      this.updateError = raw.replace(/^operation failed:\s*/i, '').trim() || raw;
      this.updateResult = null;
    } finally {
      this.checkingUpdates = false;
    }
  }

  async openUpdateReleasePage(url: string): Promise<void> {
    if (!this.data || this.data.os_compat?.is_store_packaged) return;
    try {
      await openReleasePage(url);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async openMicrosoftStore(): Promise<void> {
    try {
      await openMicrosoftStorePage();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async installUpdate(): Promise<void> {
    if (!this.data || this.data.os_compat?.is_store_packaged || this.updating) return;
    const expectedTotal =
      this.updateResult?.status === 'update_available'
        ? this.updateResult.artifact_size_bytes
        : 0;
    this.updating = true;
    this.cancellingUpdate = false;
    this.updateError = null;
    this.updateProgress = {
      phase: 'fetching_checksums',
      bytes_downloaded: 0,
      total_bytes: expectedTotal,
      bytes_per_sec: 0,
      message: this.t(
        'center',
        'updates_fetching_checksums',
        this.l('Verifying release checksums...', 'جاري التحقق من بصمات الإصدار...'),
      ),
    };
    try {
      await installVerifiedUpdate();
    } catch (err) {
      const raw = err instanceof Error ? err.message : String(err);
      const cleaned = raw.replace(/^operation failed:\s*/i, '').trim() || raw;
      this.updating = false;
      this.cancellingUpdate = false;
      if (/cancelled/i.test(cleaned)) {
        this.updateProgress = null;
        this.updateError = null;
        this.notify(this.l('Update download cancelled', 'تم إلغاء تنزيل التحديث'));
      } else {
        this.updateProgress = null;
        this.updateError = cleaned;
      }
    }
  }

  async cancelUpdate(): Promise<void> {
    if (!this.updating || this.cancellingUpdate) return;
    this.cancellingUpdate = true;
    try {
      await cancelUpdateDownload();
    } catch (err) {
      this.cancellingUpdate = false;
      this.notify(err instanceof Error ? err.message : String(err));
    }
  }

  async exitSafeModeAndRestart(): Promise<void> {
    if (this.exitingSafeMode) return;
    this.exitingSafeMode = true;
    this.busy = true;
    try {
      await sendIpc('ClearSafeMode');
      if (this.connected) {
        try {
          await sendIpc('Shutdown');
        } catch {
          // Host may close the pipe immediately while shutting down cleanly.
        }
        await new Promise((resolve) => setTimeout(resolve, 350));
      }
      const started = await startDeskrEngine();
      await this.refresh();
      if (started) {
        this.notify(
          this.l(
            'Exited Safe Mode — Deskr Engine restarted cleanly',
            'تم إنهاء الوضع الآمن وإعادة تشغيل محرك Deskr بنجاح',
          ),
        );
      } else {
        this.notify(
          this.l(
            'Safe Mode cleared — click Start Engine if it did not reconnect yet',
            'تم مسح الوضع الآمن — اضغط تشغيل المحرك إذا لم يتصل بعد',
          ),
        );
      }
    } catch (err) {
      await this.refresh();
      this.notify(err instanceof Error ? err.message : String(err));
    } finally {
      this.exitingSafeMode = false;
      this.busy = false;
    }
  }

  async startEngine(): Promise<void> {
    if (this.startingEngine) return;
    this.startingEngine = true;
    this.statusNotice = null;
    try {
      const ok = await startDeskrEngine();
      if (ok) {
        await this.refresh();
      } else {
        await this.refresh();
        this.notify(
          this.l(
            'Deskr Engine did not respond within 6 seconds — check Diagnostics for details',
            'تعذر الاتصال بالمحرك خلال المهلة المحددة — تحقق من التشخيص',
          ),
        );
      }
    } catch (err) {
      await this.refresh();
      this.notify(err instanceof Error ? err.message : String(err));
    } finally {
      this.startingEngine = false;
    }
  }

  async toggleLocale(): Promise<void> {
    if (!this.data) return;
    const nextLocale = this.locale === 'ar' ? 'en' : 'ar';
    await this.updateConfig((c) => {
      c.general.locale = nextLocale;
    });
  }

  async cycleThemeMode(): Promise<void> {
    if (!this.data) return;
    const order: ThemeMode[] = ['dark', 'light', 'system'];
    const cur = this.data.config.appearance.theme_mode;
    const nextMode = order[(order.indexOf(cur) + 1) % order.length];
    await this.updateConfig((c) => {
      c.appearance.theme_mode = nextMode;
    });
  }

  async updatePersonalization(
    mutator: (p: PersonalizationConfig, cfg: DeskrConfig) => void,
    successNotice?: string,
    opts?: { debounceMs?: number; refreshAfterMs?: number },
  ): Promise<boolean> {
    return this.updateConfig(
      (cfg) => {
        cfg.themes.personalization.enabled = true;
        mutator(cfg.themes.personalization, cfg);
      },
      successNotice,
      { skipRefresh: true, debounceMs: opts?.debounceMs, refreshAfterMs: opts?.refreshAfterMs },
    );
  }

  selectTab(tab: NavTabId, boxId?: number): void {
    if (tab === 'themes') {
      this.activeTab = 'personalization';
      this.personalizationSubTab = 'themes';
    } else if (tab === 'cursors') {
      this.activeTab = 'personalization';
      this.personalizationSubTab = 'mouse';
    } else {
      this.activeTab = tab;
    }
    this.searchQuery = '';
    this.commandPaletteOpen = false;
    if (boxId !== undefined) {
      void this.loadBoxDetails(boxId);
    }
  }

  openCommandPalette(): void {
    this.commandPaletteOpen = true;
  }

  closeCommandPalette(): void {
    this.commandPaletteOpen = false;
    this.searchQuery = '';
  }

  private applyLaunchTarget(target: LaunchTarget): void {
    if (target.tab) {
      this.selectTab(target.tab, target.box_id ?? undefined);
      return;
    }
    if (target.box_id !== null) {
      void this.loadBoxDetails(target.box_id);
    }
  }

  syncDocumentAttributes(): void {
    if (typeof document === 'undefined') return;
    const root = document.documentElement;
    root.lang = this.locale;
    root.dir = this.direction;
    root.dataset.theme = this.resolvedTheme;
  }

  destroy(): void {
    if (this.noticeTimer) clearTimeout(this.noticeTimer);
    if (this.configDebounceTimer) clearTimeout(this.configDebounceTimer);
    if (this.refreshDebounceTimer) clearTimeout(this.refreshDebounceTimer);
    this.unsubEvents?.();
    this.unsubEvents = null;
  }
}

export const store = new CenterStore();
