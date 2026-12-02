<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Download from '@lucide/svelte/icons/download';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Upload from '@lucide/svelte/icons/upload';
  import InspectorDrawer from '../components/ui/InspectorDrawer.svelte';
  import MediaImage from '../components/ui/MediaImage.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { TaskbarAlignment, ThemeDto } from '../lib/types';

  let selectedId = $state<string | null>(null);
  let persOpen = $state(false);

  let allThemes = $derived(store.data?.catalogs.themes ?? []);
  let curatedThemes = $derived(allThemes.filter((t) => !t.is_builtin));
  let themes = $derived(curatedThemes.length > 0 ? curatedThemes : allThemes);
  let cursorPackNames = $derived(
    new Map((store.data?.catalogs.cursor_packs ?? []).map((p) => [p.id, p.name])),
  );
  let themeStatus = $derived(store.data?.theme_status ?? null);

  function formatThemeMode(mode: string): string {
    if (mode === 'dark') return store.l('Dark', 'داكن');
    if (mode === 'light') return store.l('Light', 'فاتح');
    if (mode === 'high_contrast') return store.l('High Contrast', 'تباين عالٍ');
    return store.l('System', 'النظام');
  }

  function cursorLabel(id: string): string {
    return cursorPackNames.get(id) ?? id.replace(/_/g, ' ');
  }
  let activeThemeId = $derived(
    themeStatus?.active_theme_id ?? store.data?.config.themes.active_theme_id ?? null,
  );
  let pers = $derived(store.data?.config.themes.personalization ?? null);

  let selected = $derived<ThemeDto | null>(
    themes.find((t) => t.id === selectedId) ??
      themes.find((t) => t.id === activeThemeId) ??
      themes[0] ??
      null,
  );

  function hex(rgb: number): string {
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  async function applyTheme(th: ThemeDto) {
    if (store.connected) {
      await store.runIpc(
        { ApplyTheme: { theme_id: th.id } },
        store.l(`Applied ${th.name}`, `تم تطبيق ${th.name}`),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.themes.active_theme_id = th.id;
          c.appearance.theme_mode = th.theme_mode;
          c.appearance.custom_accent_rgb = th.accent_rgb;
          if (th.wallpaper_path) {
            c.wallpaper.default_image = th.wallpaper_path;
            c.wallpaper.mode = 'static_per_monitor';
          }
          if (th.cursor_pack_id) {
            c.cursors.active_pack = th.cursor_pack_id;
          }
        },
        store.l(`Saved theme ${th.name}`, `تم حفظ السمة ${th.name}`),
      );
    }
  }

  async function revertTheme() {
    if (!store.connected) return;
    await store.runIpc(
      'RevertTheme',
      store.l('Reverted to previous theme', 'تم التراجع إلى السمة السابقة'),
    );
  }

  async function importTheme() {
    const paths = await store.pickDialog('theme_bundle');
    if (paths.length === 0) return;
    if (!store.connected) {
      store.notify(store.l('Start Engine to import .deskrtheme bundles', 'شغّل المحرك لاستيراد حزم السمات'));
      return;
    }
    await store.runIpc(
      { ImportThemeBundle: { path: paths[0] } },
      store.l('Theme bundle imported', 'تم استيراد حزمة السمة'),
    );
    await store.reloadCatalogs();
  }

  async function exportTheme() {
    if (!store.connected) return;
    await store.runIpc(
      { ExportThemeBundle: { out_path: '' } },
      store.l('Exported current setup as .deskrtheme', 'تم تصدير الإعداد الحالي'),
    );
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{store.l('Themes', 'السمات')}</h1>
      <p class="page-sub">
        {store.l(
          'Cohesive wallpaper, cursor, and surface bundles with instant one-click revert.',
          'حزم متكاملة من الخلفيات والمؤشرات والألوان مع إمكانية التراجع بنقرة واحدة.',
        )}
      </p>
    </div>

    <div class="head-actions">
      {#if themeStatus?.can_revert}
        <button type="button" class="btn btn-ghost" onclick={revertTheme}>
          <RotateCcw size={14} strokeWidth={1.6} />
          <span>{store.l('Revert', 'تراجع')}</span>
        </button>
      {/if}
      <button
        type="button"
        class="btn btn-icon"
        title={store.l('Import .deskrtheme', 'استيراد حزمة سمة')}
        aria-label={store.l('Import .deskrtheme', 'استيراد حزمة سمة')}
        onclick={importTheme}
      >
        <Upload size={16} strokeWidth={1.6} />
      </button>
      <button
        type="button"
        class="btn btn-icon"
        title={store.l('Export current setup', 'تصدير الإعداد الحالي')}
        aria-label={store.l('Export current setup', 'تصدير الإعداد الحالي')}
        disabled={!store.connected}
        onclick={exportTheme}
      >
        <Download size={16} strokeWidth={1.6} />
      </button>
      <button type="button" class="btn" onclick={() => (persOpen = true)}>
        <SlidersHorizontal size={14} strokeWidth={1.6} />
        <span>{store.l('Personalization', 'التخصيص')}</span>
      </button>
    </div>
  </div>

  {#if selected}
    <section class="hero-card sheet">
      <div class="hero-visual">
        {#if selected.thumb_url}
          <MediaImage src={selected.thumb_url} alt={selected.name} ratio="16 / 9" eager={true} />
        {:else}
          <div
            class="palette-hero"
            style:background={`radial-gradient(circle at 25% 25%, ${hex(selected.accent_rgb)}, #090a0d 82%)`}
          ></div>
        {/if}
      </div>

      <div class="hero-details">
        <div class="hero-tags">
          <span class="tag">
            <span class="dot" style:background={hex(selected.accent_rgb)}></span>
            <bdi class="mono">{hex(selected.accent_rgb)}</bdi>
          </span>
          <span class="tag"><bdi>{formatThemeMode(selected.theme_mode)}</bdi></span>
        </div>

        <h2>{selected.name}</h2>
        <p class="secondary">
          {store.l('Paired cursors:', 'المؤشرات المقترنة:')}
          <bdi>{cursorLabel(selected.cursor_pack_id)}</bdi>
        </p>

        <div class="hero-cta">
          <button type="button" class="btn btn-cta" onclick={() => applyTheme(selected)}>
            <Check size={14} strokeWidth={2} />
            <span>{store.l('Apply Theme', 'تطبيق السمة')}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  <div class="theme-grid">
    {#each themes as th (th.id)}
      {@const isActive = activeThemeId === th.id}
      {@const isSelected = selected?.id === th.id}
      <div class="theme-tile" class:selected={isSelected}>
        <button
          type="button"
          class="theme-thumb"
          onclick={() => (selectedId = th.id)}
          ondblclick={() => applyTheme(th)}
          aria-label={th.name}
        >
          {#if th.thumb_url}
            <MediaImage src={th.thumb_url} alt={th.name} ratio="16 / 9" />
          {:else}
            <div
              class="palette-tile"
              style:background={`radial-gradient(circle at 30% 30%, ${hex(th.accent_rgb)}, #0d1016 80%)`}
            ></div>
          {/if}
          {#if isActive}
            <span class="active-badge">
              <Check size={11} strokeWidth={2.5} />
              <span>{store.l('Active', 'نشط')}</span>
            </span>
          {/if}
        </button>

        <button type="button" class="quick-apply" onclick={() => applyTheme(th)}>
          {store.l('Apply', 'تطبيق')}
        </button>

        <div class="theme-caption">
          <div class="caption-top">
            <span class="theme-name">{th.name}</span>
            <span class="dot" style:background={hex(th.accent_rgb)}></span>
          </div>
          <span class="theme-sub"><bdi>{formatThemeMode(th.theme_mode)} · {cursorLabel(th.cursor_pack_id)}</bdi></span>
        </div>
      </div>
    {/each}
  </div>
</div>

<InspectorDrawer
  open={persOpen && pers !== null}
  title={store.l('Windows Personalization', 'تخصيص ويندوز')}
  subtitle={store.l('Opt-in user-mode HKCU settings with journal restore', 'إعدادات آمنة للمستخدم مع استعادة كاملة')}
  onclose={() => (persOpen = false)}
>
  {#if pers}
    <div class="sheet">
      <Toggle
        checked={pers.enabled}
        label={store.l('Sync Windows Personalization', 'مزامنة تخصيص ويندوز')}
        description={store.l(
          'Applies documented user-mode settings only.',
          'تُطبق إعدادات المستخدم الموثقة فقط.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.themes.personalization.enabled = v;
          })}
      />

      {#if pers.enabled}
        <div class="setting-row">
          <span class="setting-title">{store.l('Taskbar Alignment', 'محاذاة شريط المهام')}</span>
          <SegmentedControl
            ariaLabel={store.l('Taskbar alignment', 'محاذاة شريط المهام')}
            value={pers.taskbar_alignment ?? 'center'}
            options={[
              { value: 'left', label: store.l('Left', 'يسار') },
              { value: 'center', label: store.l('Center', 'وسط') },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.themes.personalization.taskbar_alignment = v as TaskbarAlignment;
              })}
          />
        </div>

        <Toggle
          checked={pers.taskbar_auto_hide ?? false}
          label={store.l('Auto-Hide Taskbar', 'إخفاء شريط المهام تلقائياً')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.themes.personalization.taskbar_auto_hide = v;
            })}
        />

        <Toggle
          checked={pers.taskbar_transparency ?? true}
          label={store.l('Transparency Effects', 'تأثيرات الشفافية')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.themes.personalization.taskbar_transparency = v;
            })}
        />
      {/if}
    </div>
  {/if}
</InspectorDrawer>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 20px;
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

  .hero-card {
    display: grid;
    grid-template-columns: minmax(260px, 380px) 1fr;
    align-items: center;
  }

  @media (max-width: 780px) {
    .hero-card {
      grid-template-columns: 1fr;
    }
  }

  .hero-visual {
    height: 100%;
    background: var(--bg-void);
  }

  .palette-hero,
  .palette-tile {
    width: 100%;
    aspect-ratio: 16 / 9;
  }

  .hero-details {
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .hero-tags {
    display: flex;
    gap: 6px;
  }

  .hero-details h2 {
    margin: 2px 0 0;
    font-size: var(--text-lg);
    font-weight: 650;
  }

  .hero-details p {
    margin: 0;
    font-size: var(--text-xs);
  }

  .hero-cta {
    margin-top: 10px;
  }

  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex-shrink: 0;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.25);
  }

  .theme-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 16px;
  }

  .theme-tile {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .theme-thumb {
    position: relative;
    width: 100%;
    border-radius: var(--radius-md);
    overflow: hidden;
    transition:
      transform var(--dur-fast) var(--ease-spring),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .theme-tile:hover .theme-thumb {
    transform: translateY(-2px);
    box-shadow: var(--shadow-card-hover);
  }

  .theme-thumb:active {
    transform: scale(0.98);
  }

  .theme-tile.selected .theme-thumb {
    box-shadow:
      0 0 0 2px var(--bg-canvas),
      0 0 0 3.5px var(--accent-bright);
  }

  .active-badge {
    position: absolute;
    top: 8px;
    inset-inline-start: 8px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding-inline: 8px;
    border-radius: var(--radius-pill);
    background: rgba(9, 10, 13, 0.78);
    color: var(--status-live);
    font-size: 10.5px;
    font-weight: 600;
  }

  .quick-apply {
    position: absolute;
    top: 8px;
    inset-inline-end: 8px;
    height: 26px;
    padding-inline: 11px;
    border-radius: var(--radius-pill);
    background: var(--cta-bg);
    color: var(--cta-text);
    font-size: 11px;
    font-weight: 600;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-spring);
  }

  .theme-tile:hover .quick-apply,
  .quick-apply:focus-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .theme-caption {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
    gap: 2px;
  }

  .caption-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .theme-name {
    font-size: var(--text-sm);
    font-weight: 550;
  }

  .theme-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
