<script lang="ts">
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import UpdateStatusPanel from '../components/UpdateStatusPanel.svelte';
  import { store } from '../lib/store.svelte';

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let cursorPacks = $derived(store.data?.catalogs.cursor_packs ?? []);
  let isStorePackaged = $derived(store.data?.os_compat?.is_store_packaged ?? false);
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
          <h1>Deskr <span class="ver mono"><bdi>v1.0.2</bdi></span></h1>
          <p class="secondary">
            {store.l(
              'Pure-Rust Windows desktop engine paired with an ephemeral Control Center.',
              'محرك سطح مكتب بلغة Rust الخالصة مقترن بمركز تحكم عابر.',
            )}
          </p>
        </div>
      </div>

      {#if !isStorePackaged}
        <button
          type="button"
          class="btn check-updates-btn"
          disabled={store.checkingUpdates || store.updating}
          onclick={() => store.runUpdateCheck()}
        >
          <span class="refresh-icon" class:spinning={store.checkingUpdates} aria-hidden="true">
            <RefreshCw size={14} strokeWidth={1.7} />
          </span>
          <span>
            {store.checkingUpdates
              ? store.t('center', 'updates_checking', store.l('Checking for updates...', 'جاري التحقق من التحديثات...'))
              : store.l('Check for Updates', 'التحقق من التحديثات')}
          </span>
        </button>
      {/if}
    </div>

    <UpdateStatusPanel />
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
    flex-wrap: nowrap;
  }

  @media (max-width: 560px) {
    .brand-top {
      flex-wrap: wrap;
    }
  }

  .brand-ident {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
    flex: 1;
  }

  .check-updates-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    white-space: nowrap;
    flex-shrink: 0;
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

  .refresh-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    flex-shrink: 0;
    line-height: 0;
    transform-origin: center;
  }

  .refresh-icon.spinning {
    animation: about-spin 900ms linear infinite;
  }

  @keyframes about-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .attr-sheet {
    max-height: 400px;
  }
</style>
