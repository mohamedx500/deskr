<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Download from '@lucide/svelte/icons/download';
  import Palette from '@lucide/svelte/icons/palette';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Upload from '@lucide/svelte/icons/upload';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { TaskbarAlignment, ThemeDto } from '../lib/types';

  let selectedId = $state<string | null>(null);

  let themes = $derived(store.data?.catalogs.themes ?? []);
  let themeStatus = $derived(store.data?.theme_status ?? null);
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
        store.l(`Applied theme: ${th.name}`, `تم تطبيق السمة: ${th.name}`),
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
        store.l(`Saved theme in config.toml: ${th.name}`, `تم حفظ السمة في config.toml: ${th.name}`),
      );
    }
  }

  async function revertTheme() {
    if (!store.connected) return;
    await store.runIpc(
      'RevertTheme',
      store.l('Reverted to previous theme state', 'تم التراجع إلى السمة السابقة'),
    );
  }

  async function importTheme() {
    const paths = await store.pickDialog('theme_bundle');
    if (paths.length === 0) return;
    if (!store.connected) {
      store.notify(store.l('Start Deskr Engine to import .deskrtheme bundles', 'شغّل المحرك لاستيراد حزم السمات'));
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
      store.l('Exported current setup as .deskrtheme', 'تم تصدير الإعداد الحالي كملف .deskrtheme'),
    );
  }
</script>

<div class="view-stack">
  {#if selected}
    <section class="panel theme-hero">
      <div class="theme-preview-box">
        {#if selected.thumb_url}
          <img
            src={selected.thumb_url}
            alt={selected.name}
            width="640"
            height="360"
            decoding="async"
          />
        {:else}
          <div class="swatch-stage" style:background={hex(selected.accent_rgb)}></div>
        {/if}
        <span class="swatch-pill">
          <span class="swatch-dot" style:background={hex(selected.accent_rgb)}></span>
          <bdi class="mono">{hex(selected.accent_rgb)}</bdi>
        </span>
      </div>

      <div class="theme-hero-body">
        <div>
          <h2>{selected.name}</h2>
          <p class="muted">
            <bdi>{selected.theme_mode}</bdi> ·
            {store.l('Cursors:', 'المؤشرات:')} <bdi class="mono">{selected.cursor_pack_id}</bdi> ·
            <bdi>{selected.license}</bdi>
          </p>
        </div>

        <div class="hero-actions">
          <button type="button" class="btn btn-primary" onclick={() => applyTheme(selected)}>
            <Check size={14} strokeWidth={1.6} />
            <span>{store.l('Apply Theme', 'تطبيق السمة')}</span>
          </button>
          {#if themeStatus?.can_revert}
            <button type="button" class="btn" onclick={revertTheme}>
              <RotateCcw size={14} strokeWidth={1.5} />
              <span>{store.l('One-Click Revert', 'تراجع فوري')}</span>
            </button>
          {/if}
          <button type="button" class="btn" onclick={importTheme}>
            <Upload size={14} strokeWidth={1.5} />
            <span>{store.l('Import .deskrtheme', 'استيراد سمة')}</span>
          </button>
          <button type="button" class="btn" disabled={!store.connected} onclick={exportTheme}>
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
        <Palette size={15} strokeWidth={1.5} />
        <span>{store.l('Curated Themes & Bundles', 'السمات والحزم المنسّقة')}</span>
      </h2>
      <span class="badge tabular"><bdi>{themes.length}</bdi></span>
    </div>

    <div class="theme-grid">
      {#each themes as th (th.id)}
        {@const isActive = activeThemeId === th.id}
        <button
          type="button"
          class="theme-card"
          class:selected={selected?.id === th.id}
          onclick={() => (selectedId = th.id)}
          ondblclick={() => applyTheme(th)}
        >
          <div class="theme-thumb">
            {#if th.thumb_url}
              <img
                src={th.thumb_url}
                alt={th.name}
                width="480"
                height="270"
                loading="lazy"
                decoding="async"
              />
            {:else}
              <div class="swatch-stage" style:background={hex(th.accent_rgb)}></div>
            {/if}
            {#if isActive}
              <span class="active-pill">{store.l('Active', 'نشط')}</span>
            {/if}
          </div>
          <div class="theme-meta">
            <div class="theme-row">
              <span class="theme-name">{th.name}</span>
              <span class="swatch-dot" style:background={hex(th.accent_rgb)}></span>
            </div>
            <span class="theme-sub"><bdi>{th.theme_mode} · {th.cursor_pack_id}</bdi></span>
          </div>
        </button>
      {/each}
    </div>
  </section>

  {#if pers}
    <section class="panel">
      <div class="panel-head">
        <h2>{store.l('Opt-in Windows Personalization', 'تخصيص ويندوز الاختياري (وضع المستخدم)')}</h2>
        <span class="badge">{store.l('Safe HKCU Only', 'مفاتيح المستخدم فقط')}</span>
      </div>

      <Toggle
        checked={pers.enabled}
        label={store.l('Enable Windows Personalization Sync', 'تفعيل مزامنة تخصيص ويندوز')}
        description={store.l(
          'Applies documented user-mode settings only, with full OS journal restore.',
          'يطبق إعدادات ويندوز الموثقة للمستخدم فقط مع إمكانية الاستعادة الكاملة.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.themes.personalization.enabled = v;
          })}
      />

      {#if pers.enabled}
        <div class="pers-grid">
          <div class="field-label">
            <span>{store.l('Taskbar Alignment', 'محاذاة شريط المهام')}</span>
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
            label={store.l('Windows Transparency Effects', 'تأثيرات شفافية ويندوز')}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.themes.personalization.taskbar_transparency = v;
              })}
          />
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

  .theme-hero {
    display: grid;
    grid-template-columns: 280px 1fr;
    gap: var(--space-4);
    align-items: center;
  }

  @media (max-width: 800px) {
    .theme-hero {
      grid-template-columns: 1fr;
    }
  }

  .theme-preview-box {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-card);
    overflow: hidden;
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .theme-preview-box img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .swatch-stage {
    width: 100%;
    height: 100%;
    opacity: 0.72;
  }

  .swatch-pill {
    position: absolute;
    inset-block-end: 8px;
    inset-inline-start: 8px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border-radius: var(--radius-pill);
    background: rgba(17, 19, 23, 0.86);
    color: #eef0f4;
    font-size: var(--text-xs);
  }

  .swatch-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.25);
    flex-shrink: 0;
  }

  .theme-hero-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .theme-hero-body h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }

  .theme-hero-body p {
    margin: 4px 0 0;
    font-size: var(--text-xs);
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .theme-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: var(--space-3);
  }

  .theme-card {
    display: flex;
    flex-direction: column;
    text-align: start;
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
    border-radius: var(--radius-card);
    overflow: hidden;
  }

  .theme-card:hover {
    border-color: var(--border-strong);
  }

  .theme-card.selected {
    border-color: var(--accent-interactive);
    box-shadow: 0 0 0 1px var(--accent-interactive);
  }

  .theme-thumb {
    position: relative;
    aspect-ratio: 16 / 9;
    background: var(--surface-3);
    overflow: hidden;
  }

  .theme-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .active-pill {
    position: absolute;
    inset-block-end: 6px;
    inset-inline-start: 6px;
    padding: 2px 7px;
    border-radius: var(--radius-pill);
    background: var(--accent-primary);
    color: var(--text-on-accent);
    font-size: 10px;
    font-weight: 600;
  }

  .theme-meta {
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .theme-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .theme-name {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
  }

  .theme-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .pers-grid {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-hairline);
  }
</style>
