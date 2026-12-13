<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import Download from '@lucide/svelte/icons/download';
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { store } from '../lib/store.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  let isStorePackaged = $derived(store.data?.os_compat?.is_store_packaged ?? false);
  let updatePct = $derived.by(() => {
    const p = store.updateProgress;
    if (!p || p.total_bytes <= 0) return 0;
    return Math.min(100, Math.round((p.bytes_downloaded / p.total_bytes) * 100));
  });
  let showPanel = $derived(
    isStorePackaged ||
      store.checkingUpdates ||
      Boolean(store.updateError) ||
      Boolean(store.updateResult) ||
      Boolean(store.updateProgress),
  );
</script>

{#if showPanel}
  <div class="update-panel" class:compact>
    {#if isStorePackaged}
      <p class="static-note">
        {store.l(
          'Updates are managed by the Microsoft Store.',
          'تتم إدارة التحديثات عبر متجر مايكروسوفت.',
        )}
      </p>
    {:else if store.checkingUpdates}
      <div class="status-inline">
        <span class="spin-wrap" aria-hidden="true">
          <RefreshCw size={13} strokeWidth={1.7} />
        </span>
        <span>{store.l('Checking for updates...', 'جاري التحقق من التحديثات...')}</span>
      </div>
    {:else if store.updateError}
      <div class="status-row error-row">
        <div class="status-inline error-copy">
          <CircleAlert size={14} strokeWidth={1.7} />
          <span>{store.updateError}</span>
        </div>
        <button
          type="button"
          class="btn btn-sm"
          disabled={store.checkingUpdates || store.updating}
          onclick={() => store.runUpdateCheck()}
        >
          <RefreshCw size={12.5} strokeWidth={1.7} />
          <span>{store.l('Retry', 'إعادة المحاولة')}</span>
        </button>
      </div>
    {:else if store.updateResult}
      {#if store.updateResult.status === 'managed_by_store'}
        <p class="static-note">
          {store.l(
            'Updates are managed by the Microsoft Store.',
            'تتم إدارة التحديثات عبر متجر مايكروسوفت.',
          )}
        </p>
      {:else if store.updateResult.status === 'up_to_date'}
        <div class="status-inline up-to-date">
          <Check size={13.5} strokeWidth={2} />
          <span>
            {store.l(
              `You are on the latest version (v${store.updateResult.current_version})`,
              `أنت تستخدم أحدث إصدار (v${store.updateResult.current_version})`,
            )}
          </span>
        </div>
      {:else if store.updateResult.status === 'update_available'}
        {@const release = store.updateResult}
        <div class="status-row">
          <div class="release-copy">
            <strong>
              {store.l(
                `Update available: v${release.version}`,
                `يتوفر تحديث جديد: v${release.version}`,
              )}
            </strong>
            {#if release.notes}
              <p class="release-notes">{release.notes}</p>
            {/if}
          </div>
          {#if release.verified_signed}
            <button
              type="button"
              class="btn btn-cta btn-sm"
              disabled={store.updating}
              onclick={() => store.installUpdate()}
            >
              <Download size={13.5} strokeWidth={1.8} />
              <span>
                {store.updating
                  ? store.l('Updating...', 'جاري التحديث...')
                  : store.l('Download & Install Update', 'تنزيل وتثبيت التحديث')}
              </span>
            </button>
          {:else}
            <button
              type="button"
              class="btn btn-cta btn-sm"
              onclick={() => store.openUpdateReleasePage(release.release_url)}
            >
              <ExternalLink size={13.5} strokeWidth={1.8} />
              <span>{store.l('Open Release Page', 'فتح صفحة الإصدار')}</span>
            </button>
          {/if}
        </div>
      {/if}
    {/if}

    {#if !isStorePackaged && store.updateProgress}
      <div class="update-progress">
        <div class="progress-head">
          <span>{store.updateProgress.message}</span>
          {#if store.updateProgress.total_bytes > 0}
            <span class="mono">{updatePct}%</span>
          {/if}
        </div>
        <div class="progress-track">
          <div
            class="progress-fill"
            style:width={store.updateProgress.phase === 'downloading' ? `${updatePct}%` : '100%'}
          ></div>
        </div>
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
  }

  .update-panel.compact {
    margin-top: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--hairline);
    background: var(--surface-subtle, rgba(255, 255, 255, 0.02));
  }

  .static-note {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
  }

  .up-to-date {
    color: var(--text-primary);
  }

  .status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
  }

  .error-copy {
    color: var(--text-primary);
    flex: 1;
    min-width: 180px;
  }

  .release-copy {
    flex: 1;
    min-width: 200px;
  }

  .release-copy strong {
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .release-notes {
    margin: 4px 0 0;
    color: var(--text-secondary);
    white-space: pre-wrap;
    max-height: 92px;
    overflow-y: auto;
  }

  .spin-wrap {
    display: inline-flex;
    animation: deskr-spin 900ms linear infinite;
  }

  @keyframes deskr-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .update-progress {
    margin-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .progress-head {
    display: flex;
    justify-content: space-between;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .progress-track {
    height: 5px;
    border-radius: 999px;
    background: var(--surface-interactive);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--text-primary);
    transition: width 120ms ease;
  }
</style>
