<script lang="ts">
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { store } from '../lib/store.svelte';

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let cursorPacks = $derived(store.data?.catalogs.cursor_packs ?? []);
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

      <button type="button" class="btn" disabled={store.busy} onclick={() => store.runUpdateCheck()}>
        <RefreshCw size={13.5} strokeWidth={1.6} />
        <span>{store.l('Check Updates', 'التحقق من التحديثات')}</span>
      </button>
    </div>

    {#if store.updateResult}
      <div class="update-note">
        {#if store.updateResult.status === 'opt_in_disabled'}
          {store.l(
            'Signed update checks are disabled in Settings (zero-network privacy default).',
            'التحقق من التحديثات معطّل في الإعدادات (الوضع الصامت افتراضياً).',
          )}
        {:else if store.updateResult.status === 'up_to_date'}
          <span class="tag tag-live">
            {store.l('Up to date', 'أحدث إصدار')} · <bdi class="mono">{store.updateResult.current_version}</bdi>
          </span>
        {:else}
          {store.l('Signed release available:', 'يتوفر إصدار موقّع:')}
          <bdi class="mono">{store.updateResult.version}</bdi>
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
    gap: 24px;
    max-width: 780px;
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

  .update-note {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--hairline);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .attr-sheet {
    max-height: 400px;
  }
</style>
