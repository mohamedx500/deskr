<script lang="ts">
  import Download from '@lucide/svelte/icons/download';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import { store } from '../lib/store.svelte';

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let cursorPacks = $derived(store.data?.catalogs.cursor_packs ?? []);
  let isStorePackaged = $derived(store.data?.os_compat?.is_store_packaged ?? false);
  let updatePct = $derived.by(() => {
    const p = store.updateProgress;
    if (!p || p.total_bytes <= 0) return 0;
    return Math.min(100, Math.round((p.bytes_downloaded / p.total_bytes) * 100));
  });
</script>

<div class="page">
  <section class="brand-card sheet-pad">
    <div class="brand-top">
      <div class="brand-ident">
        <div class="logo-box" aria-hidden="true">
          <svg width="24" height="24" viewBox="0 0 16 16">
            <rect x="1" y="1" width="6" height="6" rx="1.8" fill="var(--text-primary)" />
            <rect x="9" y="1" width="6" height="6" rx="1.8" fill="var(--text-secondary)" opacity="0.45" />
            <rect x="1" y="9" width="6" height="6" rx="1.8" fill="var(--text-secondary)" opacity="0.28" />
            <rect x="9" y="9" width="6" height="6" rx="1.8" fill="var(--accent-bright)" />
          </svg>
        </div>
        <div>
          <h1>Deskr <span class="ver mono"><bdi>1.0.0</bdi></span></h1>
          <p class="secondary">
            {store.l(
              'Pure-Rust Windows desktop engine paired with an ephemeral Control Center.',
              'محرك سطح مكتب بلغة Rust الخالصة مقترن بمركز تحكم عابر.',
            )}
          </p>
        </div>
      </div>

      {#if isStorePackaged}
        <span class="tag tag-live store-badge">
          <ShieldCheck size={13} strokeWidth={1.8} />
          <span>{store.l('Managed by Microsoft Store', 'التحديثات عبر متجر مايكروسوفت')}</span>
        </span>
      {:else}
        <button
          type="button"
          class="btn"
          disabled={store.busy || store.updating}
          onclick={() => store.runUpdateCheck()}
        >
          <RefreshCw size={13.5} strokeWidth={1.6} />
          <span>{store.l('Check Updates', 'التحقق من التحديثات')}</span>
        </button>
      {/if}
    </div>

    {#if isStorePackaged}
      <div class="update-note">
        {store.l(
          'This copy of Deskr is packaged for Microsoft Store. Updates are verified and delivered automatically by Windows & Microsoft Store.',
          'هذه النسخة من Deskr محزّمة لمتجر مايكروسوفت. تتم إدارة التحديثات والتحقق منها تلقائياً عبر ويندوز ومتجر مايكروسوفت.',
        )}
      </div>
    {:else if store.updateResult}
      <div class="update-note">
        {#if store.updateResult.status === 'managed_by_store'}
          {store.l(
            'Updates are managed automatically by Microsoft Store.',
            'تتم إدارة التحديثات تلقائياً عبر متجر مايكروسوفت.',
          )}
        {:else if store.updateResult.status === 'opt_in_disabled'}
          {store.l(
            'Automatic signed update checks are disabled in Settings (zero-network privacy default). Enable them in Settings to check for new releases.',
            'التحقق من التحديثات معطّل في الإعدادات (الوضع الصامت افتراضياً). فعّله من الإعدادات للتحقق من الإصدارات الجديدة.',
          )}
        {:else if store.updateResult.status === 'up_to_date'}
          <span class="tag tag-live">
            {store.l('Up to date', 'أحدث إصدار')} · <bdi class="mono">{store.updateResult.current_version}</bdi>
          </span>
        {:else}
          <div class="update-ready">
            <div class="update-ready-copy">
              <strong>
                {store.l('Signed release available:', 'يتوفر إصدار موقّع:')}
                <bdi class="mono">{store.updateResult.version}</bdi>
              </strong>
              {#if store.updateResult.notes}
                <p class="update-notes">{store.updateResult.notes}</p>
              {/if}
            </div>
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
          </div>
        {/if}

        {#if store.updateProgress}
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
  </section>

  <section>
    <p class="group-label">{store.l('Open-Source Asset Attribution', 'إسناد الأصول مفتوحة المصدر')}</p>
    <div class="sheet attr-sheet scroll-y">
      {#each cursorPacks as p (p.id)}
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-title">{p.name}</span>
            <span class="setting-desc"><bdi>{p.author} · {p.attribution || p.source_url}</bdi></span>
          </div>
          <span class="tag mono"><bdi>{p.license}</bdi></span>
        </div>
      {/each}

      {#each wallpapers as w (w.id)}
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-title">{w.title}</span>
            <span class="setting-desc"><bdi>{w.author} · {w.width}×{w.height} WebP</bdi></span>
          </div>
          <span class="tag mono"><bdi>{w.license}</bdi></span>
        </div>
      {/each}
    </div>
  </section>
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .brand-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .brand-ident {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .logo-box {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    background: var(--surface-interactive);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  h1 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 650;
  }

  .ver {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
    margin-inline-start: 6px;
  }

  .brand-ident p {
    margin: 3px 0 0;
    font-size: var(--text-sm);
  }

  .store-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .update-note {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--hairline);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .update-ready {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
  }

  .update-ready-copy strong {
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .update-notes {
    margin: 4px 0 0;
    color: var(--text-secondary);
    white-space: pre-wrap;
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
    height: 6px;
    border-radius: 999px;
    background: var(--surface-interactive);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent-bright);
    transition: width 120ms ease;
  }

  .attr-sheet {
    max-height: 400px;
  }
</style>
