<script lang="ts">
  import ClipboardCopy from '@lucide/svelte/icons/clipboard-copy';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { store } from '../lib/store.svelte';

  let host = $derived(store.data?.host_status ?? null);
  let diag = $derived(store.data?.diagnostics ?? null);
  let xaml = $derived(diag?.xaml_styler ?? null);
  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let xamlDisabled = $derived(Boolean(xaml?.safe_disabled || pers?.xaml_styler_safe_disabled));
  let xamlDisableReason = $derived(
    xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null,
  );

  async function reenableXamlStyler() {
    if (store.connected) {
      await store.runIpc(
        'ReenableXamlStyler',
        store.l('Re-enabled Windows 11 XAML Styler', 'تمت إعادة تفعيل منسّق واجهة ويندوز 11'),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.themes.personalization.xaml_styler_safe_disabled = false;
          c.themes.personalization.xaml_styler_disable_reason = null;
        },
        store.l('Cleared XAML Styler safe-disable flag', 'تم مسح حالة الإيقاف الآمن'),
      );
    }
  }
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
          disabled={store.exitingSafeMode}
          onclick={() => store.exitSafeModeAndRestart()}
        >
          {store.exitingSafeMode
            ? store.l('Restarting...', 'جارٍ إعادة التشغيل...')
            : store.l('Exit Safe Mode & Restart', 'إنهاء الوضع الآمن وإعادة التشغيل')}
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

  <div class="diag-grid">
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

      {#if store.data?.last_host_error}
        <div class="path-row">
          <span class="setting-desc">{store.l('Last Engine Error', 'آخر خطأ في المحرك')}</span>
          <span class="tag tag-danger selectable">{store.data.last_host_error}</span>
        </div>
      {/if}
    </div>
  </section>

  <section>
    <p class="group-label">{store.l('Windows 11 XAML Shell Styler', 'منسّق شريط المهام وقائمة ابدأ (XAML)')}</p>
    <div class="sheet">
      <div class="setting-row">
        <span class="setting-title">{store.l('Circuit Breaker (30s / 2-Crash Guard)', 'حماية الأعطال التلقائية')}</span>
        <div class="xaml-right">
          {#if xamlDisabled}
            <span class="tag tag-danger">{store.l('Safe-Disabled', 'متوقف بأمان')}</span>
            <button type="button" class="btn btn-accent btn-sm" onclick={reenableXamlStyler}>
              {store.l('Re-enable XAML Styler', 'إعادة التفعيل')}
            </button>
          {:else}
            <span class="tag tag-live">{store.l('Healthy', 'سليم')}</span>
          {/if}
        </div>
      </div>

      {#if xamlDisableReason}
        <div class="path-row">
          <span class="setting-desc">{store.l('Disable Reason', 'سبب الإيقاف الآمن')}</span>
          <span class="tag tag-warn">{xamlDisableReason}</span>
        </div>
      {/if}

      <div class="setting-row">
        <span class="setting-title">{store.l('Taskbar (explorer.exe)', 'شريط المهام (explorer.exe)')}</span>
        <span class="mono secondary">
          <bdi>
            {xaml?.attached_taskbar ? store.l('Attached', 'متصل') : store.l('Standby', 'في الانتظار')}
            {' · '}
            {xaml?.active_taskbar_preset || pers?.taskbar_style || 'initial_setting'}
          </bdi>
        </span>
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Start Menu (StartMenuExperienceHost)', 'قائمة ابدأ الأصلية')}</span>
        <span class="mono secondary">
          <bdi>
            {xaml?.attached_start_menu ? store.l('Attached', 'متصل') : store.l('Standby', 'في الانتظار')}
            {' · '}
            {xaml?.active_start_preset || pers?.start_menu_style || 'initial_setting'}
          </bdi>
        </span>
      </div>

      <div class="setting-row">
        <span class="setting-title">{store.l('Matched Build Profile', 'ملف الإصدار المطابق')}</span>
        <span class="mono secondary">
          <bdi>
            Build {xaml?.os_build_number || store.data?.os_build_number || '—'}
            {' · '}
            {store.data?.taskbar_presets.length ?? 0} TB / {store.data?.start_menu_presets.length ?? 0} Start
          </bdi>
        </span>
      </div>

      {#if xaml && xaml.warnings.length > 0}
        <div class="path-row">
          <span class="setting-desc">{store.l('Gracefully Skipped Rules', 'القواعد المتخطاة بأمان')}</span>
          <div class="warn-list">
            {#each xaml.warnings as w, idx (idx)}
              <code class="mono">{w}</code>
            {/each}
          </div>
        </div>
      {/if}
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
        <code class="mono selectable"><bdi>{diag?.data_dir ?? store.data?.data_dir ?? '—'}</bdi></code>
      </div>
      <div class="path-row">
        <span class="setting-desc">{store.l('Logs Directory', 'مجلد السجلات')}</span>
        <code class="mono selectable"><bdi>{diag?.logs_dir ?? store.data?.logs_dir ?? '—'}</bdi></code>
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
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .diag-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 18px;
    align-items: start;
  }

  .diag-grid > section:last-child {
    grid-column: 1 / -1;
  }

  @media (max-width: 1180px) {
    .diag-grid {
      grid-template-columns: 1fr;
    }
  }

  .page-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .page-sub {
    margin: 4px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .xaml-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .warn-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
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
