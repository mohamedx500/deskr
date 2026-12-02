<script lang="ts">
  import ClipboardCopy from '@lucide/svelte/icons/clipboard-copy';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { store } from '../lib/store.svelte';

  let host = $derived(store.data?.host_status ?? null);
  let diag = $derived(store.data?.diagnostics ?? null);
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{store.l('Diagnostics', 'التشخيص')}</h1>
      <p class="page-sub">
        {store.l(
          'Engine runtime telemetry, OS build details, and resolved storage paths.',
          'حالة محرك الخلفية وتفاصيل النظام ومسارات التخزين.',
        )}
      </p>
    </div>

    <div class="head-actions">
      {#if host?.safe_mode}
        <button
          type="button"
          class="btn btn-accent btn-sm"
          onclick={() =>
            store.runIpc('ClearSafeMode', store.l('Safe Mode cleared', 'تم إنهاء الوضع الآمن'))}
        >
          {store.l('Exit Safe Mode', 'إنهاء الوضع الآمن')}
        </button>
      {/if}
      <button type="button" class="btn btn-icon" title={store.l('Refresh', 'تحديث')} onclick={() => store.refresh()}>
        <RefreshCw size={15} strokeWidth={1.6} />
      </button>
      <button type="button" class="btn btn-cta" onclick={() => store.copyDiagnostics()}>
        <ClipboardCopy size={14} strokeWidth={1.8} />
        <span>{store.l('Copy Report', 'نسخ التقرير')}</span>
      </button>
    </div>
  </div>

  <section>
    <p class="group-label">{store.l('Runtime Status', 'حالة التشغيل')}</p>
    <div class="sheet">
      <div class="setting-row">
        <span class="setting-title">{store.l('Engine Link', 'اتصال المحرك')}</span>
        {#if store.connected}
          <span class="tag tag-live">{store.l('Connected', 'متصل')}</span>
        {:else}
          <span class="tag tag-warn">{store.l('Offline', 'غير متصل')}</span>
        {/if}
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Host Process ID', 'معرّف عملية المحرك')}</span>
        <span class="mono secondary"><bdi>{host?.host_pid ?? '—'}</bdi></span>
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Windows Build', 'إصدار ويندوز')}</span>
        <span class="mono secondary"><bdi>{store.data?.os_build ?? '—'}</bdi></span>
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Storage Mode', 'وضع التخزين')}</span>
        <span class="secondary">
          {store.data?.is_portable
            ? store.l('Portable', 'محمول')
            : store.l('Installed (Per-User)', 'مثبّت للمستخدم')}
        </span>
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Safe Mode & Recent Crashes', 'الوضع الآمن والتعطلات')}</span>
        {#if host?.safe_mode}
          <span class="tag tag-danger">{host.safe_mode_reason ?? 'Active'}</span>
        {:else}
          <span class="tag tag-live">
            {store.l('Healthy', 'سليم')} · <bdi class="mono">{host?.recent_crash_count ?? 0}</bdi>
          </span>
        {/if}
      </div>
    </div>
  </section>

  <section>
    <p class="group-label">{store.l('Resolved Paths', 'المسارات المعتمدة')}</p>
    <div class="sheet">
      <div class="path-row">
        <span class="setting-desc">{store.l('Configuration', 'ملف الإعدادات')}</span>
        <code class="mono selectable"><bdi>{store.data?.config_path ?? '—'}</bdi></code>
      </div>
      <div class="path-row">
        <span class="setting-desc">{store.l('Data Directory', 'مجلد البيانات')}</span>
        <code class="mono selectable"><bdi>{diag?.data_dir ?? '—'}</bdi></code>
      </div>
      <div class="path-row">
        <span class="setting-desc">{store.l('Logs Directory', 'مجلد السجلات')}</span>
        <code class="mono selectable"><bdi>{diag?.logs_dir ?? '—'}</bdi></code>
      </div>
      {#if diag?.last_config_error}
        <div class="path-row">
          <span class="setting-desc">{store.l('Last Config Notice', 'آخر تحذير إعدادات')}</span>
          <span class="tag tag-warn">{diag.last_config_error}</span>
        </div>
      {/if}
      {#if diag?.last_store_notice}
        <div class="path-row">
          <span class="setting-desc">{store.l('Store Notice', 'ملاحظة التخزين')}</span>
          <span class="secondary">{diag.last_store_notice}</span>
        </div>
      {/if}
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

  .page-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .page-sub {
    margin: 5px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .path-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 13px var(--space-5);
    position: relative;
  }

  .path-row + .path-row::before {
    content: '';
    position: absolute;
    top: 0;
    inset-inline: var(--space-5);
    height: 1px;
    background: var(--hairline);
  }

  code {
    font-size: var(--text-xs);
    color: var(--text-primary);
    word-break: break-all;
  }
</style>
