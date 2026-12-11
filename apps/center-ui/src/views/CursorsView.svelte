<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import CloudDownload from '@lucide/svelte/icons/cloud-download';
  import Download from '@lucide/svelte/icons/download';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Globe from '@lucide/svelte/icons/globe';
  import MousePointer from '@lucide/svelte/icons/mouse-pointer';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Upload from '@lucide/svelte/icons/upload';
  import X from '@lucide/svelte/icons/x';
  import InspectorDrawer from '../components/ui/InspectorDrawer.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { CursorPackDto, OnlineCatalogDto } from '../lib/types';

  let { embedded = false }: { embedded?: boolean } = $props();

  const cursorRoles: Array<{ key: string; en: string; ar: string }> = [
    { key: 'arrow', en: 'Normal Select', ar: 'التحديد العادي' },
    { key: 'hand', en: 'Link Select', ar: 'تحديد الرابط' },
    { key: 'ibeam', en: 'Text Select', ar: 'تحديد النص' },
    { key: 'app_starting', en: 'Working in Background', ar: 'العمل في الخلفية' },
    { key: 'wait', en: 'Busy', ar: 'مشغول' },
    { key: 'crosshair', en: 'Precision Select', ar: 'تحديد دقيق' },
    { key: 'help', en: 'Help Select', ar: 'مساعدة' },
    { key: 'no', en: 'Unavailable', ar: 'غير متاح' },
    { key: 'size_ns', en: 'Vertical Resize', ar: 'تغيير الحجم عمودياً' },
    { key: 'size_we', en: 'Horizontal Resize', ar: 'تغيير الحجم أفقياً' },
    { key: 'size_nwse', en: 'Diagonal Resize 1', ar: 'تغيير الحجم قطرياً 1' },
    { key: 'size_nesw', en: 'Diagonal Resize 2', ar: 'تغيير الحجم قطرياً 2' },
    { key: 'size_all', en: 'Move', ar: 'تحريك' },
    { key: 'nw_pen', en: 'Handwriting', ar: 'كتابة يدوية' },
    { key: 'up_arrow', en: 'Alternate Select', ar: 'تحديد بديل' },
    { key: 'pin', en: 'Location Select', ar: 'تحديد الموقع' },
    { key: 'person', en: 'Person Select', ar: 'تحديد شخص' },
  ];

  let activeTab = $state<'installed' | 'online'>('installed');
  let selectedId = $state<string | null>(null);
  let customizeOpen = $state(false);

  let packs = $derived(store.data?.catalogs.cursor_packs ?? []);
  let onlineCursors = $derived(
    (store.data?.catalogs.online_catalog ?? []).filter((e) => e.kind === 'cursor_pack'),
  );
  let cfg = $derived(store.data?.config.cursors ?? null);
  let selected = $derived<CursorPackDto | null>(
    packs.find((p) => p.id === selectedId) ??
      packs.find((p) => p.id === cfg?.active_pack) ??
      packs[0] ??
      null,
  );

  async function downloadAndApplyCursor(item: OnlineCatalogDto) {
    if (item.installed) {
      const local = packs.find((p) => p.id === item.id);
      if (local) await applyPack(local);
      return;
    }
    const done = await store.downloadFromCatalog(item.id, item.title);
    if (!done) return;
    await store.updateConfig(
      (c) => {
        c.cursors.enabled = true;
        c.cursors.active_pack = item.id;
      },
      store.l(`Applied ${item.title}`, `تم تطبيق ${item.title}`),
    );
  }

  async function applyPack(pack: CursorPackDto) {
    await store.updateConfig(
      (c) => {
        c.cursors.enabled = true;
        c.cursors.active_pack = pack.id;
      },
      store.l(`Applied ${pack.name}`, `تم تطبيق ${pack.name}`),
    );
  }

  async function restoreWindowsDefaults() {
    if (store.connected) {
      await store.runIpc(
        'RestoreDefaultCursors',
        store.l('Windows default cursors restored', 'تمت استعادة مؤشرات ويندوز الافتراضية'),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.cursors.enabled = false;
          c.cursors.per_role_overrides = {};
        },
        store.l('Custom cursors disabled', 'تم تعطيل المؤشرات المخصصة'),
      );
    }
  }

  async function importPack() {
    const paths = await store.pickDialog('cursor_pack');
    if (paths.length === 0) return;
    if (!store.connected) {
      store.notify(store.l('Start Engine to import cursor packs', 'شغّل المحرك لاستيراد حزم المؤشرات'));
      return;
    }
    await store.runIpc(
      { ImportCursorPack: { path: paths[0] } },
      store.l('Cursor pack imported', 'تم استيراد حزمة المؤشرات'),
    );
    await store.reloadCatalogs();
  }

  async function exportPack() {
    if (!store.connected) return;
    await store.runIpc(
      { ExportCursorPack: { dest_dir: '' } },
      store.l('Active cursor pack exported', 'تم تصدير حزمة المؤشرات النشطة'),
    );
  }

  async function pickRoleFile(roleKey: string) {
    const paths = await store.pickDialog('cursor_file');
    if (paths.length === 0) return;
    await store.updateConfig((c) => {
      c.cursors.per_role_overrides[roleKey] = paths[0];
    });
  }

  async function clearRoleFile(roleKey: string) {
    await store.updateConfig((c) => {
      delete c.cursors.per_role_overrides[roleKey];
    });
  }
</script>

<div class="page">
  <div class="page-head">
    {#if !embedded}
      <div>
        <h1>{store.l('Cursors', 'المؤشرات')}</h1>
        <p class="page-sub">
          {store.l(
            'Real Windows .cur & .ani packs applied per-user with automatic crash restoration.',
            'حزم مؤشرات حقيقية تُطبق للمستخدم الحالي مع استعادة تلقائية كاملة.',
          )}
        </p>
      </div>
    {:else}
      <div>
        <strong class="sub-head-title">{store.l('Mouse Cursors & Pointer Effects', 'مؤشرات الفأرة وتأثيرات المؤشر')}</strong>
        <p class="page-sub">
          {store.l(
            'Real Windows .cur & .ani packs with per-role overrides and automatic crash restoration.',
            'حزم مؤشرات حقيقية مع تخصيص كل دور واستعادة تلقائية كاملة.',
          )}
        </p>
      </div>
    {/if}

    <div class="head-actions">
      <button type="button" class="btn btn-ghost" onclick={restoreWindowsDefaults}>
        <RotateCcw size={14} strokeWidth={1.6} />
        <span>{store.l('Restore Defaults', 'استعادة الافتراضي')}</span>
      </button>
      <button
        type="button"
        class="btn btn-icon"
        title={store.l('Import cursor pack', 'استيراد حزمة مؤشرات')}
        aria-label={store.l('Import cursor pack', 'استيراد حزمة مؤشرات')}
        onclick={importPack}
      >
        <Upload size={16} strokeWidth={1.6} />
      </button>
      <button
        type="button"
        class="btn btn-icon"
        title={store.l('Export active pack', 'تصدير الحزمة النشطة')}
        aria-label={store.l('Export active pack', 'تصدير الحزمة النشطة')}
        disabled={!store.connected}
        onclick={exportPack}
      >
        <Download size={16} strokeWidth={1.6} />
      </button>
      <button type="button" class="btn" onclick={() => (customizeOpen = true)}>
        <SlidersHorizontal size={14} strokeWidth={1.6} />
        <span>{store.l('Customize', 'تخصيص')}</span>
      </button>
    </div>
  </div>

  <div class="mode-tabs" role="tablist">
    <button
      type="button"
      role="tab"
      class="mode-tab"
      class:active={activeTab === 'installed'}
      aria-selected={activeTab === 'installed'}
      onclick={() => (activeTab = 'installed')}
    >
      <MousePointer size={14} strokeWidth={1.7} />
      <span>{store.l('Installed Packs', 'الحزم المثبتة')}</span>
      <span class="tab-count">{packs.length}</span>
    </button>
    <button
      type="button"
      role="tab"
      class="mode-tab"
      class:active={activeTab === 'online'}
      aria-selected={activeTab === 'online'}
      onclick={() => (activeTab = 'online')}
    >
      <Globe size={14} strokeWidth={1.7} />
      <span>{store.l('Online Catalog', 'المكتبة عبر الإنترنت')}</span>
      <span class="tab-count">{onlineCursors.length}</span>
    </button>
  </div>

  {#if activeTab === 'installed'}
    {#if selected}
      <section class="hero-stage sheet">
        <div class="cursor-canvas">
          {#if selected.preview_url}
            <img
              src={selected.preview_url}
              alt={selected.name}
              width="480"
              height="96"
              decoding="async"
            />
          {/if}
        </div>

        <div class="hero-bar">
          <div class="hero-copy">
            <h2>{selected.name}</h2>
            <p>
              <bdi>{selected.author}</bdi> · <bdi>{selected.license}</bdi> ·
              <bdi>{selected.role_count}</bdi> {store.l('roles', 'أدوار')}
            </p>
          </div>

          <button type="button" class="btn btn-cta" onclick={() => applyPack(selected)}>
            <Check size={14} strokeWidth={2} />
            <span>{store.l('Apply Pack', 'تطبيق الحزمة')}</span>
          </button>
        </div>
      </section>
    {/if}

    <div class="pack-grid">
      {#each packs as pack (pack.id)}
        {@const isActive = cfg?.enabled && cfg?.active_pack === pack.id}
        {@const isSelected = selected?.id === pack.id}
        <button
          type="button"
          class="pack-card"
          class:selected={isSelected}
          onclick={() => (selectedId = pack.id)}
          ondblclick={() => applyPack(pack)}
        >
          <div class="pack-stage">
            {#if pack.preview_url}
              <img
                src={pack.preview_url}
                alt={pack.name}
                width="480"
                height="96"
                loading="lazy"
                decoding="async"
              />
            {/if}
            {#if isActive}
              <span class="active-dot" title={store.l('Active', 'نشط')}></span>
            {/if}
          </div>
          <div class="pack-info">
            <div class="pack-top">
              <span class="pack-name">{pack.name}</span>
              <span class="tag"><bdi>{pack.license}</bdi></span>
            </div>
            <span class="pack-sub"><bdi>{pack.author}</bdi></span>
          </div>
        </button>
      {/each}
    </div>
  {:else}
    <div class="pack-grid">
      {#each onlineCursors as item (item.id)}
        {@const dl = store.downloads[item.id]}
        {@const isBusy = dl && (dl.phase === 'queued' || dl.phase === 'downloading' || dl.phase === 'verifying' || dl.phase === 'installing')}
        <div class="pack-card">
          <div class="pack-stage">
            {#if item.preview_url}
              <img
                src={item.preview_url}
                alt={item.title}
                width="480"
                height="96"
                loading="lazy"
                decoding="async"
              />
            {/if}
          </div>
          <div class="pack-info">
            <div class="pack-top">
              <span class="pack-name">{item.title}</span>
              <span class="tag"><bdi>{item.license}</bdi></span>
            </div>
            <div class="pack-bottom">
              <span class="pack-sub"><bdi>{item.author}</bdi></span>
              <button
                type="button"
                class="btn btn-cta btn-xs"
                disabled={isBusy}
                onclick={() => downloadAndApplyCursor(item)}
              >
                {#if isBusy}
                  <span>{store.l('Installing…', 'جاري التثبيت…')}</span>
                {:else if item.installed}
                  <Check size={12} strokeWidth={2.2} />
                  <span>{store.l('Apply', 'تطبيق')}</span>
                {:else}
                  <CloudDownload size={12} strokeWidth={2} />
                  <span>{store.l('Install', 'تثبيت')}</span>
                {/if}
              </button>
            </div>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

<InspectorDrawer
  open={customizeOpen && cfg !== null}
  title={store.l('Cursor Customization', 'تخصيص المؤشرات')}
  subtitle={store.l('Size, visual effects & 17-role overrides', 'الحجم والتأثيرات وتخصيص 17 دوراً')}
  onclose={() => (customizeOpen = false)}
>
  {#if cfg}
    <section>
      <p class="group-label">{store.l('Behavior', 'السلوك')}</p>
      <div class="sheet">
        <Toggle
          checked={cfg.enabled}
          label={store.l('Enable Custom Cursors', 'تفعيل المؤشرات المخصصة')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.cursors.enabled = v;
            })}
        />

        <div class="drawer-block">
          <div class="range-head">
            <span class="setting-title">{store.l('Base Size', 'الحجم الأساسي')}</span>
            <span class="mono muted"><bdi>{cfg.size_px} px</bdi></span>
          </div>
          <input
            class="field-range"
            type="range"
            min="24"
            max="128"
            step="4"
            value={cfg.size_px}
            onchange={(e) => {
              const px = Number((e.target as HTMLInputElement).value);
              void store.updateConfig((c) => {
                c.cursors.size_px = px;
              });
            }}
          />
        </div>

        <Toggle
          checked={cfg.click_ripple_enabled}
          label={store.l('Click Ripple', 'تموج النقر')}
          description={store.l('Subtle visual ring on pointer clicks.', 'حلقة خفيفة عند النقر.')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.cursors.click_ripple_enabled = v;
            })}
        />

        <Toggle
          checked={cfg.spotlight_enabled}
          label={store.l('Cursor Spotlight', 'إضاءة المؤشر')}
          description={store.l('Quickly locate the pointer on wide displays.', 'تحديد سريع لموقع المؤشر.')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.cursors.spotlight_enabled = v;
            })}
        />
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Per-Role Overrides', 'تخصيص الأدوار')}</p>
      <div class="sheet">
        {#each cursorRoles as role (role.key)}
          {@const overridePath = cfg.per_role_overrides[role.key]}
          <div class="setting-row role-row">
            <div class="setting-copy">
              <span class="setting-title">{store.l(role.en, role.ar)}</span>
              <span class="setting-desc mono">
                <bdi>{overridePath ? overridePath.split(/[\\/]/).pop() : store.l('Pack default', 'افتراضي الحزمة')}</bdi>
              </span>
            </div>
            <div class="role-actions">
              <button
                type="button"
                class="btn btn-icon"
                title={store.l('Browse .cur/.ani', 'اختيار ملف مؤشر')}
                aria-label={store.l('Browse', 'استعراض')}
                onclick={() => pickRoleFile(role.key)}
              >
                <FolderOpen size={14} strokeWidth={1.6} />
              </button>
              {#if overridePath}
                <button
                  type="button"
                  class="btn btn-icon"
                  aria-label={store.l('Clear override', 'مسح التخصيص')}
                  onclick={() => clearRoleFile(role.key)}
                >
                  <X size={14} strokeWidth={1.6} />
                </button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</InspectorDrawer>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .page-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .sub-head-title {
    display: block;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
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

  .cursor-canvas {
    min-height: 96px;
    padding: 14px 20px;
    background: radial-gradient(circle at 50% 0%, rgba(255, 255, 255, 0.04), transparent 72%),
      var(--bg-void);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cursor-canvas img {
    max-width: 100%;
    height: 68px;
    object-fit: contain;
    display: block;
  }

  .hero-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 12px 16px;
  }

  .hero-copy h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .hero-copy p {
    margin: 3px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .pack-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: 18px;
  }

  .pack-card {
    display: flex;
    flex-direction: column;
    text-align: start;
    border-radius: var(--radius-lg);
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    transition:
      transform var(--dur-fast) var(--ease-spring),
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .pack-card:hover {
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    transform: translateY(-2px);
    box-shadow: var(--shadow-card-hover);
  }

  .pack-card:active {
    transform: scale(0.98);
  }

  .pack-card.selected {
    border-color: var(--accent-bright);
    box-shadow: 0 0 0 1px var(--accent-bright);
  }

  .pack-stage {
    position: relative;
    height: 88px;
    padding: 14px 18px;
    background: var(--bg-void);
    border-bottom: 1px solid var(--hairline-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .pack-stage img {
    max-width: 100%;
    max-height: 60px;
    object-fit: contain;
  }

  .active-dot {
    position: absolute;
    top: 12px;
    inset-inline-end: 12px;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--status-live);
    box-shadow: 0 0 0 3px var(--status-live-soft);
  }

  .pack-info {
    padding: 13px 16px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pack-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .pack-name {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .pack-sub {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .mode-tabs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: var(--surface-elevated);
    align-self: flex-start;
  }

  .mode-tab {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding-inline: 15px;
    border-radius: calc(var(--radius-md) - 3px);
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-secondary);
  }

  .mode-tab.active {
    background: var(--surface-interactive);
    color: var(--text-primary);
    font-weight: 600;
  }

  .tab-count {
    font-size: 12px;
    padding: 1.5px 8px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .pack-bottom {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-top: 4px;
  }

  .btn-xs {
    height: 26px;
    padding-inline: 10px;
    font-size: 11px;
  }

  .drawer-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px var(--space-5);
    position: relative;
  }

  .drawer-block::before {
    content: '';
    position: absolute;
    top: 0;
    inset-inline: var(--space-5);
    height: 1px;
    background: var(--hairline);
  }

  .range-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: var(--text-xs);
  }

  .role-row {
    min-height: 46px;
    padding-block: 8px;
  }

  .role-actions {
    display: flex;
    gap: 2px;
  }
</style>
