<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { store } from '../lib/store.svelte';
  import AboutView from '../views/AboutView.svelte';
  import BoxesView from '../views/BoxesView.svelte';
  import CursorsView from '../views/CursorsView.svelte';
  import DiagnosticsView from '../views/DiagnosticsView.svelte';
  import FirstRunWizard from '../views/FirstRunWizard.svelte';
  import SettingsView from '../views/SettingsView.svelte';
  import SnapshotsView from '../views/SnapshotsView.svelte';
  import ThemesView from '../views/ThemesView.svelte';
  import WallpapersView from '../views/WallpapersView.svelte';
  import WidgetsView from '../views/WidgetsView.svelte';

  const sectionTitles: Record<string, { en: string; ar: string }> = {
    boxes: { en: 'Desktop Boxes', ar: 'صناديق سطح المكتب' },
    wallpapers: { en: 'Wallpapers', ar: 'الخلفيات' },
    cursors: { en: 'Cursors', ar: 'المؤشرات' },
    themes: { en: 'Themes', ar: 'السمات' },
    widgets: { en: 'Desktop Widgets', ar: 'الأدوات المصغرة' },
    snapshots: { en: 'Snapshots', ar: 'اللقطات' },
    settings: { en: 'Settings', ar: 'الإعدادات' },
    diagnostics: { en: 'Diagnostics', ar: 'التشخيص' },
    about: { en: 'About Deskr', ar: 'حول Deskr' },
  };

  let activeTitle = $derived(
    store.locale === 'ar'
      ? sectionTitles[store.activeTab]?.ar ?? store.activeTab
      : sectionTitles[store.activeTab]?.en ?? store.activeTab,
  );
</script>

<main class="stage scroll-y">
  {#if store.startupError}
    <div class="alert danger" role="alert">
      <AlertTriangle size={16} strokeWidth={1.5} />
      <div class="alert-body">
        <strong>{store.l('Startup recovery', 'خطأ أثناء التهيئة')}</strong>
        <span>{store.startupError}</span>
      </div>
      <button type="button" class="btn" onclick={() => store.init()}>
        <RefreshCw size={13} strokeWidth={1.5} />
        <span>{store.l('Retry', 'إعادة المحاولة')}</span>
      </button>
    </div>
  {/if}

  {#if !store.connected && !store.loading}
    <div class="alert warn" role="status">
      <AlertTriangle size={16} strokeWidth={1.5} />
      <div class="alert-body">
        <strong>
          {store.l(
            'Engine offline — editing config.toml directly',
            'محرك Deskr غير متصل — وضع تحرير config.toml المباشر',
          )}
        </strong>
        <span class="mono selectable"><bdi>{store.data?.config_path ?? ''}</bdi></span>
      </div>
      <button
        type="button"
        class="btn btn-primary"
        disabled={store.startingEngine}
        onclick={() => store.startEngine()}
      >
        {store.startingEngine
          ? store.l('Starting...', 'جار التشغيل...')
          : store.l('Start Deskr Engine', 'تشغيل محرك Deskr')}
      </button>
    </div>
  {/if}

  {#if store.statusNotice}
    <div class="alert info" role="status">
      <span>{store.statusNotice}</span>
      <button type="button" class="btn btn-sm" onclick={() => (store.statusNotice = null)}>
        {store.l('Dismiss', 'إغلاق')}
      </button>
    </div>
  {/if}

  {#if store.searchQuery.trim().length > 0}
    <section class="search-results">
      <div class="section-head">
        <h1>
          {store.l('Search results', 'نتائج البحث')}
          <span class="count-inline tabular">(<bdi>{store.searchHits.length}</bdi>)</span>
        </h1>
      </div>

      {#if store.searchHits.length === 0}
        <p class="muted">{store.t('center', 'search_no_matches', 'No matching items found')}</p>
      {:else}
        <div class="hit-list">
          {#each store.searchHits as hit (hit.id)}
            <button
              type="button"
              class="hit-row"
              onclick={() => store.selectTab(hit.tab, hit.boxId)}
            >
              <div class="hit-text">
                <span class="hit-title">{hit.title}</span>
                <span class="hit-sub"><bdi>{hit.subtitle}</bdi></span>
              </div>
              <ChevronRight size={15} strokeWidth={1.5} class="icon-dir" />
            </button>
          {/each}
        </div>
      {/if}
    </section>
  {:else}
    <div class="section-head">
      <div>
        <h1>{activeTitle}</h1>
        <p class="subtitle">
          {#if store.connected && store.data?.host_status}
            {store.l('Connected to pure-Rust engine', 'متصل بمحرك Rust الخالص')}
            · <span class="mono"><bdi>PID {store.data.host_status.host_pid}</bdi></span>
            · <span class="mono"><bdi>{store.data.os_build}</bdi></span>
          {:else}
            <span class="mono"><bdi>{store.data?.os_build ?? 'Windows'}</bdi></span>
          {/if}
        </p>
      </div>
      <button type="button" class="btn" onclick={() => store.refresh()}>
        <RefreshCw size={13} strokeWidth={1.5} />
        <span>{store.l('Refresh', 'تحديث')}</span>
      </button>
    </div>

    {#if store.activeTab === 'boxes'}
      <BoxesView />
    {:else if store.activeTab === 'wallpapers'}
      <WallpapersView />
    {:else if store.activeTab === 'cursors'}
      <CursorsView />
    {:else if store.activeTab === 'themes'}
      <ThemesView />
    {:else if store.activeTab === 'widgets'}
      <WidgetsView />
    {:else if store.activeTab === 'snapshots'}
      <SnapshotsView />
    {:else if store.activeTab === 'settings'}
      <SettingsView />
    {:else if store.activeTab === 'diagnostics'}
      <DiagnosticsView />
    {:else if store.activeTab === 'about'}
      <AboutView />
    {/if}
  {/if}
</main>

<FirstRunWizard />

<style>
  .stage {
    flex: 1;
    min-width: 0;
    padding: var(--space-5) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .alert {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-card);
    border: 1px solid var(--border-strong);
    font-size: var(--text-sm);
  }

  .alert.warn {
    background: var(--status-warning-bg);
    color: var(--text-primary);
  }

  .alert.danger {
    background: var(--status-danger-bg);
    color: var(--text-primary);
  }

  .alert.info {
    background: var(--surface-2);
    justify-content: space-between;
  }

  .alert-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .alert-body span {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .section-head h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: var(--leading-tight);
  }

  .count-inline {
    font-size: var(--text-md);
    font-weight: 500;
    color: var(--text-muted);
    margin-inline-start: 6px;
  }

  .subtitle {
    margin: 4px 0 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .hit-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: var(--space-3);
  }

  .hit-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background: var(--surface-2);
    border: 1px solid var(--border-hairline);
    text-align: start;
  }

  .hit-row:hover {
    background: var(--surface-3);
    border-color: var(--border-strong);
  }

  .hit-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .hit-title {
    font-size: var(--text-base);
    font-weight: 500;
  }

  .hit-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
