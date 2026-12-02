<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Download from '@lucide/svelte/icons/download';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import MousePointer2 from '@lucide/svelte/icons/mouse-pointer-2';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Upload from '@lucide/svelte/icons/upload';
  import X from '@lucide/svelte/icons/x';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { CursorPackDto } from '../lib/types';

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

  let selectedId = $state<string | null>(null);
  let showRoles = $state(false);

  let packs = $derived(store.data?.catalogs.cursor_packs ?? []);
  let cfg = $derived(store.data?.config.cursors ?? null);
  let selected = $derived<CursorPackDto | null>(
    packs.find((p) => p.id === selectedId) ??
      packs.find((p) => p.id === cfg?.active_pack) ??
      packs[0] ??
      null,
  );

  async function applyPack(pack: CursorPackDto) {
    await store.updateConfig(
      (c) => {
        c.cursors.enabled = true;
        c.cursors.active_pack = pack.id;
      },
      store.l(`Applied cursor pack: ${pack.name}`, `تم تطبيق حزمة المؤشرات: ${pack.name}`),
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
        store.l('Custom cursors disabled in config.toml', 'تم تعطيل المؤشرات المخصصة في config.toml'),
      );
    }
  }

  async function importPack() {
    const paths = await store.pickDialog('cursor_pack');
    if (paths.length === 0) return;
    if (!store.connected) {
      store.notify(store.l('Start Deskr Engine to import cursor packs', 'شغّل المحرك لاستيراد حزم المؤشرات'));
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
      store.l('Active cursor pack exported to data directory', 'تم تصدير حزمة المؤشرات النشطة'),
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

<div class="view-stack">
  {#if selected}
    <section class="panel hero-pack">
      <div class="hero-strip">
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

      <div class="hero-footer">
        <div>
          <h2>{selected.name}</h2>
          <p class="muted">
            <bdi>{selected.author}</bdi> · <bdi>{selected.license}</bdi> ·
            <bdi>{selected.role_count}</bdi>
            {store.l('roles', 'أدوار')}
          </p>
        </div>

        <div class="hero-actions">
          <button type="button" class="btn btn-primary" onclick={() => applyPack(selected)}>
            <Check size={14} strokeWidth={1.6} />
            <span>{store.l('Apply Pack', 'تطبيق الحزمة')}</span>
          </button>
          <button type="button" class="btn" onclick={restoreWindowsDefaults}>
            <RotateCcw size={14} strokeWidth={1.5} />
            <span>{store.l('Restore Windows Defaults', 'استعادة الافتراضي')}</span>
          </button>
          <button type="button" class="btn" onclick={importPack}>
            <Upload size={14} strokeWidth={1.5} />
            <span>{store.l('Import Pack', 'استيراد حزمة')}</span>
          </button>
          <button type="button" class="btn" disabled={!store.connected} onclick={exportPack}>
            <Download size={14} strokeWidth={1.5} />
            <span>{store.l('Export', 'تصدير')}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  <section class="panel">
    <div class="panel-head">
      <h2>
        <MousePointer2 size={15} strokeWidth={1.5} />
        <span>{store.l('Installed Cursor Packs', 'حزم المؤشرات المثبتة')}</span>
      </h2>
      <span class="badge tabular"><bdi>{packs.length}</bdi></span>
    </div>

    <div class="pack-grid">
      {#each packs as pack (pack.id)}
        {@const isActive = cfg?.enabled && cfg?.active_pack === pack.id}
        <button
          type="button"
          class="pack-card"
          class:selected={selected?.id === pack.id}
          onclick={() => (selectedId = pack.id)}
          ondblclick={() => applyPack(pack)}
        >
          <div class="pack-preview">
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
          </div>
          <div class="pack-meta">
            <div class="pack-title-row">
              <span class="pack-title">{pack.name}</span>
              {#if isActive}
                <span class="badge badge-accent">{store.l('Active', 'نشط')}</span>
              {/if}
            </div>
            <span class="pack-sub"><bdi>{pack.author} · {pack.license}</bdi></span>
          </div>
        </button>
      {/each}
    </div>
  </section>

  {#if cfg}
    <section class="panel">
      <div class="panel-head">
        <h2>{store.l('Cursor Behavior & Size', 'سلوك وحجم المؤشر')}</h2>
      </div>

      <Toggle
        checked={cfg.enabled}
        label={store.l('Enable Custom Windows Cursors', 'تفعيل مؤشرات ويندوز المخصصة')}
        description={store.l(
          'Per-user HKCU cursor scheme with automatic crash recovery.',
          'مخطط مؤشرات للمستخدم الحالي مع استعادة تلقائية عند التعطل.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.cursors.enabled = v;
          })}
      />

      <label class="field-label slider-block">
        <span>
          {store.l('Cursor Base Size', 'حجم المؤشر الأساسي')} ·
          <bdi class="mono">{cfg.size_px} px</bdi>
        </span>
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
      </label>

      <Toggle
        checked={cfg.click_ripple_enabled}
        label={store.l('Opt-in Click Ripple', 'تأثير التموج عند النقر')}
        description={store.l(
          'Lightweight visual feedback ring on mouse clicks.',
          'حلقة مرئية خفيفة عند النقر بالماوس.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.cursors.click_ripple_enabled = v;
          })}
      />

      <Toggle
        checked={cfg.spotlight_enabled}
        label={store.l('Opt-in Cursor Spotlight', 'إضاءة موضع المؤشر')}
        description={store.l(
          'Highlights the cursor location on large multi-monitor setups.',
          'تساعد على تحديد موقع المؤشر بسرعة في الشاشات المتعددة.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.cursors.spotlight_enabled = v;
          })}
      />
    </section>

    <section class="panel">
      <div class="panel-head">
        <h2>{store.l('Per-Role Cursor Overrides (17 Roles)', 'تخصيص كل دور على حدة (17 دوراً)')}</h2>
        <button type="button" class="btn btn-sm" onclick={() => (showRoles = !showRoles)}>
          {showRoles ? store.l('Collapse', 'طيّ') : store.l('Configure Roles', 'تعديل الأدوار')}
        </button>
      </div>

      {#if showRoles}
        <div class="roles-list">
          {#each cursorRoles as role (role.key)}
            {@const overridePath = cfg.per_role_overrides[role.key]}
            <div class="role-row">
              <div class="role-name">
                <span>{store.l(role.en, role.ar)}</span>
                <span class="mono muted"><bdi>{role.key}</bdi></span>
              </div>
              <div class="role-path mono muted">
                <bdi>{overridePath ?? store.l('Pack default', 'افتراضي الحزمة')}</bdi>
              </div>
              <div class="role-btns">
                <button
                  type="button"
                  class="btn btn-sm"
                  onclick={() => pickRoleFile(role.key)}
                >
                  <FolderOpen size={12} strokeWidth={1.5} />
                  <span>{store.l('Browse', 'استعراض')}</span>
                </button>
                {#if overridePath}
                  <button
                    type="button"
                    class="btn btn-sm"
                    aria-label={store.l('Clear override', 'مسح التخصيص')}
                    onclick={() => clearRoleFile(role.key)}
                  >
                    <X size={12} strokeWidth={1.5} />
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .hero-pack {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .hero-strip {
    min-height: 92px;
    padding: var(--space-3);
    border-radius: var(--radius-card);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .hero-strip img {
    max-width: 100%;
    height: 76px;
    object-fit: contain;
    display: block;
  }

  .hero-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .hero-footer h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .hero-footer p {
    margin: 3px 0 0;
    font-size: var(--text-xs);
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .pack-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: var(--space-3);
  }

  .pack-card {
    display: flex;
    flex-direction: column;
    text-align: start;
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
    border-radius: var(--radius-card);
    overflow: hidden;
  }

  .pack-card:hover {
    border-color: var(--border-strong);
  }

  .pack-card.selected {
    border-color: var(--accent-interactive);
    box-shadow: 0 0 0 1px var(--accent-interactive);
  }

  .pack-preview {
    height: 68px;
    padding: 8px 12px;
    background: var(--surface-3);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .pack-preview img {
    max-width: 100%;
    max-height: 52px;
    object-fit: contain;
  }

  .pack-meta {
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .pack-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .pack-title {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
  }

  .pack-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .slider-block {
    padding-block: var(--space-2);
  }

  .roles-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .role-row {
    display: grid;
    grid-template-columns: 190px 1fr auto;
    align-items: center;
    gap: var(--space-3);
    padding: 6px 10px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
  }

  .role-name {
    display: flex;
    flex-direction: column;
    font-size: var(--text-xs);
  }

  .role-path {
    font-size: var(--text-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .role-btns {
    display: flex;
    gap: 4px;
  }
</style>
