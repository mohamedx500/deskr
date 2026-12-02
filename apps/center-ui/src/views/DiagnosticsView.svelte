<script lang="ts">
  import Activity from '@lucide/svelte/icons/activity';
  import ClipboardCopy from '@lucide/svelte/icons/clipboard-copy';
  import ShieldAlert from '@lucide/svelte/icons/shield-alert';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import { store } from '../lib/store.svelte';

  let host = $derived(store.data?.host_status ?? null);
  let diag = $derived(store.data?.diagnostics ?? null);
</script>

<div class="view-stack">
  <section class="panel">
    <div class="panel-head">
      <h2>
        {#if host?.safe_mode}
          <ShieldAlert size={15} strokeWidth={1.5} />
        {:else}
          <ShieldCheck size={15} strokeWidth={1.5} />
        {/if}
        <span>{store.l('Engine Health & Safe Mode', 'حالة المحرك والوضع الآمن')}</span>
      </h2>
      <div class="head-actions">
        {#if host?.safe_mode}
          <button
            type="button"
            class="btn btn-primary btn-sm"
            onclick={() =>
              store.runIpc('ClearSafeMode', store.l('Safe Mode cleared', 'تم إنهاء الوضع الآمن'))}
          >
            {store.l('Exit Safe Mode', 'إنهاء الوضع الآمن')}
          </button>
        {/if}
        <button type="button" class="btn btn-sm" onclick={() => store.copyDiagnostics()}>
          <ClipboardCopy size={13} strokeWidth={1.5} />
          <span>{store.l('Copy Sanitized Report', 'نسخ تقرير التشخيص')}</span>
        </button>
      </div>
    </div>

    <div class="kv-grid">
      <div class="kv">
        <span class="kv-label">{store.l('IPC Link', 'اتصال المحرك')}</span>
        <span class="kv-val">
          {#if store.connected}
            <span class="badge badge-positive">{store.l('Connected', 'متصل')}</span>
          {:else}
            <span class="badge badge-warn">{store.l('Offline (config.toml)', 'غير متصل')}</span>
          {/if}
        </span>
      </div>

      <div class="kv">
        <span class="kv-label">{store.l('Host PID', 'معرّف عملية المحرك')}</span>
        <span class="kv-val mono"><bdi>{host?.host_pid ?? '—'}</bdi></span>
      </div>

      <div class="kv">
        <span class="kv-label">{store.l('Storage Mode', 'وضع التخزين')}</span>
        <span class="kv-val">
          {store.data?.is_portable
            ? store.l('Portable (exe/data)', 'محمول')
            : store.l('Installed (%LOCALAPPDATA%)', 'مثبّت')}
        </span>
      </div>

      <div class="kv">
        <span class="kv-label">{store.l('Windows Build', 'إصدار ويندوز')}</span>
        <span class="kv-val mono"><bdi>{store.data?.os_build ?? '—'}</bdi></span>
      </div>

      <div class="kv">
        <span class="kv-label">{store.l('Recent Crash Count', 'عدد التعطلات الأخيرة')}</span>
        <span class="kv-val mono"><bdi>{host?.recent_crash_count ?? 0}</bdi></span>
      </div>

      <div class="kv">
        <span class="kv-label">{store.l('Safe Mode', 'الوضع الآمن')}</span>
        <span class="kv-val">
          {#if host?.safe_mode}
            <span class="badge badge-danger">{host.safe_mode_reason ?? 'Active'}</span>
          {:else}
            <span class="badge badge-positive">{store.l('Healthy', 'سليم')}</span>
          {/if}
        </span>
      </div>
    </div>
  </section>

  <section class="panel">
    <div class="panel-head">
      <h2>
        <Activity size={15} strokeWidth={1.5} />
        <span>{store.l('Resolved Paths & Notices', 'المسارات والملاحظات')}</span>
      </h2>
    </div>

    <div class="path-list">
      <div class="path-row">
        <span class="kv-label">{store.l('Config File', 'ملف الإعدادات')}</span>
        <code class="mono selectable"><bdi>{store.data?.config_path ?? '—'}</bdi></code>
      </div>
      <div class="path-row">
        <span class="kv-label">{store.l('Data Directory', 'مجلد البيانات')}</span>
        <code class="mono selectable"><bdi>{diag?.data_dir ?? '—'}</bdi></code>
      </div>
      <div class="path-row">
        <span class="kv-label">{store.l('Logs Directory', 'مجلد السجلات')}</span>
        <code class="mono selectable"><bdi>{diag?.logs_dir ?? '—'}</bdi></code>
      </div>
      {#if diag?.last_config_error}
        <div class="path-row">
          <span class="kv-label">{store.l('Last Config Warning', 'آخر تحذير إعدادات')}</span>
          <span class="badge badge-warn">{diag.last_config_error}</span>
        </div>
      {/if}
      {#if diag?.last_store_notice}
        <div class="path-row">
          <span class="kv-label">{store.l('Store Notice', 'ملاحظة التخزين')}</span>
          <span class="muted">{diag.last_store_notice}</span>
        </div>
      {/if}
    </div>
  </section>
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .head-actions {
    display: flex;
    gap: var(--space-2);
  }

  .kv-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: var(--space-3);
  }

  .kv {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .kv-label {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .kv-val {
    font-size: var(--text-sm);
    font-weight: 500;
  }

  .path-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .path-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 10px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
  }

  code {
    font-size: var(--text-xs);
    word-break: break-all;
  }
</style>
