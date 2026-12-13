<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import Download from '@lucide/svelte/icons/download';
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Store from '@lucide/svelte/icons/store';
  import X from '@lucide/svelte/icons/x';
  import ReleaseNotes from './ReleaseNotes.svelte';
  import { store } from '../lib/store.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  let isStorePackaged = $derived(store.data?.os_compat?.is_store_packaged ?? false);

  let updatePct = $derived.by(() => {
    const p = store.updateProgress;
    if (!p || p.total_bytes <= 0) return 0;
    return Math.min(100, Math.round((p.bytes_downloaded / p.total_bytes) * 100));
  });

  let isIndeterminate = $derived.by(() => {
    const p = store.updateProgress;
    if (!p) return false;
    return (
      p.phase === 'fetching_checksums' ||
      p.phase === 'verifying' ||
      p.phase === 'staging' ||
      p.phase === 'applying' ||
      (p.phase === 'downloading' && p.total_bytes <= 0)
    );
  });

  let canCancel = $derived.by(() => {
    const p = store.updateProgress;
    return Boolean(
      store.updating &&
        p &&
        (p.phase === 'fetching_checksums' || p.phase === 'downloading'),
    );
  });

  let showPanel = $derived(
    isStorePackaged ||
      Boolean(store.updateError) ||
      Boolean(store.updateResult) ||
      Boolean(store.updateProgress),
  );

  function formatMb(bytes: number): string {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function formatSpeed(bytesPerSec: number): string {
    if (bytesPerSec <= 0) return '';
    if (bytesPerSec >= 1024 * 1024) {
      return `${(bytesPerSec / (1024 * 1024)).toFixed(1)} MB/s`;
    }
    return `${Math.max(1, Math.round(bytesPerSec / 1024))} KB/s`;
  }

  function phaseLabel(phase: string, fallback: string): string {
    switch (phase) {
      case 'fetching_checksums':
        return store.t(
          'center',
          'updates_fetching_checksums',
          store.l('Verifying release checksums...', 'جاري التحقق من بصمات الإصدار...'),
        );
      case 'downloading':
        return store.t(
          'center',
          'updates_downloading',
          store.l('Downloading update...', 'جاري تنزيل التحديث...'),
        );
      case 'verifying':
        return store.t(
          'center',
          'updates_verifying',
          store.l('SHA-256 checksum verified.', 'تم التحقق من سلامة SHA-256 بنجاح.'),
        );
      case 'staging':
        return store.t(
          'center',
          'updates_staging',
          store.l(
            'Stopping Deskr Engine and preparing upgrade...',
            'جاري إيقاف المحرك وتجهيز الترقية...',
          ),
        );
      case 'applying':
        return store.t(
          'center',
          'updates_applying',
          store.l(
            'Installing update and restarting Deskr...',
            'جاري تثبيت التحديث وإعادة تشغيل Deskr...',
          ),
        );
      default:
        return fallback;
    }
  }

  function retryLastAction(): void {
    if (
      store.updateResult?.status === 'update_available' &&
      store.updateResult.can_in_app_update
    ) {
      void store.installUpdate();
    } else {
      void store.runUpdateCheck();
    }
  }
</script>

{#if showPanel}
  <div class="update-panel" class:compact>
    {#if isStorePackaged || store.updateResult?.status === 'managed_by_store'}
      <div class="status-row">
        <div class="status-inline store-copy">
          <Store size={14} strokeWidth={1.7} />
          <span>
            {store.t(
              'center',
              'updates_managed_by_store',
              store.l('Managed by Microsoft Store', 'تتم إدارة التحديثات عبر متجر مايكروسوفت'),
            )}
          </span>
        </div>
        <button
          type="button"
          class="btn btn-sm action-btn"
          onclick={() => store.openMicrosoftStore()}
        >
          <ExternalLink size={13} strokeWidth={1.7} />
          <span>
            {store.t(
              'center',
              'updates_open_store',
              store.l('Open in Microsoft Store', 'فتح في متجر مايكروسوفت'),
            )}
          </span>
        </button>
      </div>
    {:else if store.updateResult?.status === 'up_to_date' && !store.updateError}
      <div class="status-inline up-to-date">
        <Check size={13.5} strokeWidth={2} />
        <span>
          {store.l(
            `You are on the latest version (v${store.updateResult.current_version})`,
            `أنت تستخدم أحدث إصدار (v${store.updateResult.current_version})`,
          )}
        </span>
      </div>
    {:else if store.updateResult?.status === 'update_available'}
      {@const release = store.updateResult}
      <div class="release-card">
        <div class="release-head">
          <div class="release-meta">
            <strong class="release-title">
              {store.l('Update available', 'يتوفر تحديث جديد')}
            </strong>
            <span class="ver-badge mono"><bdi>v{release.version}</bdi></span>
            {#if release.install_mode === 'portable'}
              <span class="mode-badge">{store.l('Portable', 'نسخة محمولة')}</span>
            {:else if release.install_mode === 'installed'}
              <span class="mode-badge">{store.l('Installer', 'مثبّت')}</span>
            {/if}
            {#if release.artifact_size_bytes > 0}
              <span class="size-badge mono"><bdi>{formatMb(release.artifact_size_bytes)}</bdi></span>
            {/if}
          </div>

          <div class="release-actions">
            {#if release.can_in_app_update}
              <button
                type="button"
                class="btn btn-cta btn-sm action-btn"
                disabled={store.updating}
                onclick={() => store.installUpdate()}
              >
                <Download size={13.5} strokeWidth={1.8} />
                <span>
                  {store.updating
                    ? store.l('Updating...', 'جاري التحديث...')
                    : `${store.t('center', 'updates_download_install', store.l('Download & Install', 'تنزيل وتثبيت'))} v${release.version}`}
                </span>
              </button>
              <button
                type="button"
                class="btn btn-sm action-btn"
                onclick={() => store.openUpdateReleasePage(release.release_url)}
              >
                <ExternalLink size={13} strokeWidth={1.7} />
                <span>
                  {store.t(
                    'center',
                    'updates_view_github',
                    store.l('View on GitHub', 'عرض على GitHub'),
                  )}
                </span>
              </button>
            {:else}
              <button
                type="button"
                class="btn btn-cta btn-sm action-btn"
                onclick={() => store.openUpdateReleasePage(release.release_url)}
              >
                <ExternalLink size={13.5} strokeWidth={1.8} />
                <span>
                  {store.t(
                    'center',
                    'updates_view_github',
                    store.l('View on GitHub', 'عرض على GitHub'),
                  )}
                </span>
              </button>
            {/if}
          </div>
        </div>

        {#if release.notes}
          <ReleaseNotes notes={release.notes} />
        {/if}
      </div>
    {/if}

    {#if !isStorePackaged && store.updateProgress && store.updateProgress.phase !== 'failed' && store.updateProgress.phase !== 'cancelled'}
      {@const prog = store.updateProgress}
      <div class="update-progress">
        <div class="progress-head">
          <div class="progress-copy">
            <span class="progress-label">{phaseLabel(prog.phase, prog.message)}</span>
            <span class="progress-stats mono">
              {#if prog.phase === 'downloading' && prog.total_bytes > 0}
                <bdi>{formatMb(prog.bytes_downloaded)} / {formatMb(prog.total_bytes)}</bdi>
                {#if prog.bytes_per_sec > 0}
                  <span class="sep">·</span>
                  <bdi>{formatSpeed(prog.bytes_per_sec)}</bdi>
                {/if}
                <span class="sep">·</span>
                <bdi>{updatePct}%</bdi>
              {:else if prog.phase === 'downloading' && prog.bytes_downloaded > 0}
                <bdi>{formatMb(prog.bytes_downloaded)}</bdi>
              {/if}
            </span>
          </div>

          {#if canCancel}
            <button
              type="button"
              class="btn btn-sm action-btn cancel-btn"
              disabled={store.cancellingUpdate}
              onclick={() => store.cancelUpdate()}
            >
              <X size={12.5} strokeWidth={1.8} />
              <span>
                {store.t('center', 'updates_cancel', store.l('Cancel', 'إلغاء'))}
              </span>
            </button>
          {/if}
        </div>

        <div class="progress-track">
          <div
            class="progress-fill"
            class:indeterminate={isIndeterminate}
            style:width={isIndeterminate ? '38%' : `${updatePct}%`}
          ></div>
        </div>
      </div>
    {/if}

    {#if !isStorePackaged && store.updateError}
      <div class="status-row error-row">
        <div class="status-inline error-copy">
          <CircleAlert size={14} strokeWidth={1.7} />
          <span>{store.updateError}</span>
        </div>
        <button
          type="button"
          class="btn btn-sm action-btn"
          disabled={store.checkingUpdates || store.updating}
          onclick={retryLastAction}
        >
          <RefreshCw size={12.5} strokeWidth={1.7} />
          <span>{store.t('center', 'updates_retry', store.l('Retry', 'إعادة المحاولة'))}</span>
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .update-panel {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--hairline);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .update-panel.compact {
    margin-top: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--hairline);
    background: var(--surface-subtle, rgba(255, 255, 255, 0.02));
  }

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
  }

  .store-copy {
    color: var(--text-secondary);
  }

  .up-to-date {
    color: var(--text-primary);
  }

  .status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .error-row {
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: rgba(239, 68, 68, 0.08);
    border: 1px solid rgba(239, 68, 68, 0.24);
  }

  .error-copy {
    color: var(--text-primary);
    flex: 1;
    min-width: 180px;
  }

  .release-card {
    display: flex;
    flex-direction: column;
  }

  .release-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .release-meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .release-title {
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 620;
  }

  .ver-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
  }

  .mode-badge,
  .size-badge {
    font-size: 11px;
    color: var(--text-muted);
  }

  .release-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .update-progress {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--surface-subtle, rgba(255, 255, 255, 0.025));
    border: 1px solid var(--hairline);
  }

  .progress-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .progress-copy {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    min-width: 0;
    flex: 1;
  }

  .progress-label {
    color: var(--text-primary);
    font-weight: 530;
  }

  .progress-stats {
    color: var(--text-muted);
    font-size: 11.5px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .sep {
    opacity: 0.5;
  }

  .cancel-btn {
    height: 28px;
    padding-inline: 10px;
  }

  .progress-track {
    position: relative;
    height: 5px;
    border-radius: 999px;
    background: var(--surface-interactive);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent-bright, var(--text-primary));
    transition: width 140ms ease;
  }

  .progress-fill.indeterminate {
    position: relative;
    animation: update-slide 1.15s ease-in-out infinite;
  }

  @keyframes update-slide {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(300%);
    }
  }
</style>
