<script lang="ts">
  import Info from '@lucide/svelte/icons/info';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import { store } from '../lib/store.svelte';

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let cursorPacks = $derived(store.data?.catalogs.cursor_packs ?? []);
  let optInUpdates = $derived(store.data?.config.general.check_for_updates ?? false);
</script>

<div class="view-stack">
  <section class="panel">
    <div class="panel-head">
      <h2>
        <Info size={15} strokeWidth={1.5} />
        <span>Deskr · <bdi class="mono">v1.0.0</bdi></span>
      </h2>
      <button
        type="button"
        class="btn btn-sm"
        disabled={store.busy}
        onclick={() => store.runUpdateCheck()}
      >
        <RefreshCw size={13} strokeWidth={1.5} />
        <span>{store.l('Check for Updates', 'التحقق من التحديثات')}</span>
      </button>
    </div>

    <p class="about-copy">
      {store.l(
        'Hybrid desktop architecture: a 100% pure-Rust background engine (deskr.exe) with zero WebView2 runtime overhead paired with this ephemeral Tauri 2 Control Center that launches on demand and exits cleanly on close.',
        'بنية هجينة متقدمة: محرك خلفية بلغة Rust الخالصة (deskr.exe) دون أي استهلاك لـ WebView2، مقترن بمركز تحكم عابر يُفتح عند الطلب ويُغلق بالكامل عند الإغلاق.',
      )}
    </p>

    {#if store.updateResult}
      <div class="update-box">
        {#if store.updateResult.status === 'opt_in_disabled'}
          <span>
            {store.l(
              'Update checks are disabled in Settings (zero-network privacy default). Enable opt-in updates in Settings to query signed releases.',
              'التحقق من التحديثات معطّل افتراضياً لحماية الخصوصية. يمكنك تفعيله من صفحة الإعدادات.',
            )}
          </span>
        {:else if store.updateResult.status === 'up_to_date'}
          <span class="badge badge-positive">
            {store.l('Up to date', 'محدّث بالكامل')} · <bdi class="mono">{store.updateResult.current_version}</bdi>
          </span>
        {:else}
          <span>
            {store.l('Signed release available:', 'يتوفر إصدار موقّع:')}
            <bdi class="mono">{store.updateResult.version}</bdi>
            (<bdi class="mono">{store.updateResult.sha256.slice(0, 12)}...</bdi>)
          </span>
        {/if}
      </div>
    {:else if !optInUpdates}
      <p class="muted opt-hint">
        {store.l(
          'Zero-network default active: no outbound connections are made unless you enable update checks in Settings.',
          'الوضع الصامت افتراضياً: لا تُجرى أي اتصالات خارجية إلا عند تفعيل التحقق من التحديثات.',
        )}
      </p>
    {/if}
  </section>

  <section class="panel">
    <div class="panel-head">
      <h2>
        <ShieldCheck size={15} strokeWidth={1.5} />
        <span>{store.l('External Open-Source Asset Attribution', 'تراخيص وإسناد الأصول مفتوحة المصدر')}</span>
      </h2>
      <span class="badge tabular">
        <bdi>{wallpapers.length + cursorPacks.length}</bdi>
      </span>
    </div>

    <div class="license-table">
      {#each cursorPacks as p (p.id)}
        <div class="lic-row">
          <div class="lic-main">
            <span class="lic-name">{p.name}</span>
            <span class="lic-meta"><bdi>{p.author} · {p.attribution || p.source_url}</bdi></span>
          </div>
          <span class="badge mono"><bdi>{p.license}</bdi></span>
        </div>
      {/each}

      {#each wallpapers as w (w.id)}
        <div class="lic-row">
          <div class="lic-main">
            <span class="lic-name">{w.title}</span>
            <span class="lic-meta"><bdi>{w.author} · {w.width}x{w.height} WebP</bdi></span>
          </div>
          <span class="badge mono"><bdi>{w.license}</bdi></span>
        </div>
      {/each}
    </div>
  </section>
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .about-copy {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: var(--leading-normal);
  }

  .opt-hint {
    margin: var(--space-2) 0 0;
    font-size: var(--text-xs);
  }

  .update-box {
    margin-top: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
    font-size: var(--text-xs);
  }

  .license-table {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 360px;
    overflow-y: auto;
  }

  .lic-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 7px 10px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
  }

  .lic-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .lic-name {
    font-size: var(--text-sm);
    font-weight: 500;
  }

  .lic-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
