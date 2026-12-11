<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Download from '@lucide/svelte/icons/download';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Upload from '@lucide/svelte/icons/upload';
  import MediaImage from '../../components/ui/MediaImage.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { store } from '../../lib/store.svelte';
  import type { DesktopIconStylePreset, TaskbarStylePreset, ThemeDto } from '../../lib/types';

  let allThemes = $derived(store.data?.catalogs.themes ?? []);
  let curatedThemes = $derived(allThemes.filter((t) => !t.is_builtin));
  let themes = $derived(curatedThemes.length > 0 ? curatedThemes : allThemes);
  let cursorPackNames = $derived(
    new Map((store.data?.catalogs.cursor_packs ?? []).map((p) => [p.id, p.name])),
  );
  let themeStatus = $derived(store.data?.theme_status ?? null);
  let activeThemeId = $derived(
    themeStatus?.active_theme_id ?? store.data?.config.themes.active_theme_id ?? null,
  );
  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let activeAccent = $derived(
    pers?.os_accent_rgb ?? store.data?.config.appearance.custom_accent_rgb ?? 0x0078d4,
  );

  function hex(rgb: number): string {
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  function cursorLabel(id: string): string {
    return cursorPackNames.get(id) ?? id.replace(/_/g, ' ');
  }

  function taskbarLabel(id: string | null): string | null {
    if (!id) return null;
    const match = (store.data?.taskbar_presets ?? []).find((p) => p.id === id);
    if (match) return store.l(match.name_en, match.name_ar);
    return id.replace(/_/g, ' ');
  }

  async function applyTheme(th: ThemeDto) {
    if (store.connected) {
      store.applyOptimisticConfig((c) => {
        c.themes.active_theme_id = th.id;
        c.appearance.theme_mode = th.theme_mode;
        c.appearance.custom_accent_rgb = th.accent_rgb;
        c.themes.personalization.enabled = true;
        c.themes.personalization.os_theme_mode = th.theme_mode;
        c.themes.personalization.os_accent_rgb = th.accent_rgb;
        c.themes.personalization.auto_match_wallpaper_accent = false;
        if (th.paired_taskbar_style) {
          c.themes.personalization.taskbar_style = th.paired_taskbar_style as TaskbarStylePreset;
        }
        if (th.paired_icon_style) {
          c.themes.personalization.desktop_icon_style.preset = th.paired_icon_style as DesktopIconStylePreset;
        }
      }, th.id);
      await store.runIpc(
        { ApplyTheme: { theme_id: th.id } },
        store.l(`Applied ${th.name}`, `تم تطبيق ${th.name}`),
        { deferRefresh: true },
      );
    } else {
      await store.updatePersonalization(
        (p, c) => {
          c.themes.active_theme_id = th.id;
          c.appearance.theme_mode = th.theme_mode;
          c.appearance.custom_accent_rgb = th.accent_rgb;
          p.os_theme_mode = th.theme_mode;
          p.os_accent_rgb = th.accent_rgb;
          p.auto_match_wallpaper_accent = false;
          if (th.paired_taskbar_style) {
            p.taskbar_style = th.paired_taskbar_style as TaskbarStylePreset;
          }
          if (th.paired_icon_style) {
            p.desktop_icon_style.preset = th.paired_icon_style as DesktopIconStylePreset;
          }
          if (th.wallpaper_path) {
            c.wallpaper.default_image = th.wallpaper_path;
            c.wallpaper.mode = 'static_per_monitor';
          }
          if (th.cursor_pack_id) {
            c.cursors.enabled = true;
            c.cursors.active_pack = th.cursor_pack_id;
          }
        },
        store.l(`Saved theme ${th.name}`, `تم حفظ السمة ${th.name}`),
      );
    }
  }

  async function applyInitialTheme() {
    if (store.connected) {
      store.applyOptimisticConfig((c) => {
        c.themes.active_theme_id = null;
        c.appearance.use_system_accent = true;
        c.themes.personalization.enabled = false;
        c.themes.personalization.os_theme_mode = null;
        c.themes.personalization.os_accent_rgb = null;
        c.themes.personalization.auto_match_wallpaper_accent = false;
        c.themes.personalization.taskbar_style = 'initial_setting';
        c.themes.personalization.start_menu_style = 'initial_setting';
        c.themes.personalization.desktop_icon_style.preset = 'initial_setting';
      }, null);
      await store.runIpc(
        'ResetPersonalizationInitial',
        store.l('Restored native Windows theme, taskbar & accent', 'تمت استعادة سمة وشريط مهام ويندوز الأصليين'),
        { deferRefresh: true },
      );
    } else {
      await store.updateConfig((c) => {
        c.themes.active_theme_id = null;
        c.appearance.use_system_accent = true;
        c.themes.personalization.enabled = false;
        c.themes.personalization.os_theme_mode = null;
        c.themes.personalization.os_accent_rgb = null;
        c.themes.personalization.auto_match_wallpaper_accent = false;
        c.themes.personalization.taskbar_style = 'initial_setting';
        c.themes.personalization.start_menu_style = 'initial_setting';
        c.themes.personalization.desktop_icon_style.preset = 'initial_setting';
      });
    }
  }

  async function toggleAutoMatch(checked: boolean) {
    await store.updatePersonalization(
      (p) => {
        p.auto_match_wallpaper_accent = checked;
      },
      checked
        ? store.l('Auto-Match Wallpaper Accent enabled', 'تم تفعيل مطابقة اللون التلقائية مع الخلفية')
        : store.l('Auto-Match Wallpaper Accent off', 'تم إيقاف المطابقة التلقائية'),
    );
    if (checked && store.connected) {
      await store.runIpc('ExtractWallpaperAccent');
    }
  }

  async function extractNow() {
    if (!store.connected) {
      store.notify(store.l('Start Engine to extract wallpaper OKLab accent', 'شغّل المحرك لاستخراج لون الخلفية'));
      return;
    }
    await store.runIpc(
      'ExtractWallpaperAccent',
      store.l('Matched Windows accent & mode to active wallpaper', 'تمت مطابقة لون ونمط ويندوز مع الخلفية النشطة'),
    );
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

<section class="adaptive-bar sheet">
  <div class="adaptive-left">
    <span class="swatch-ring" style:background={hex(activeAccent)}>
      <Sparkles size={13} strokeWidth={1.8} />
    </span>
    <div>
      <strong>{store.l('Auto-Match Wallpaper Accent', 'مطابقة لون النظام مع الخلفية تلقائياً')}</strong>
      <p>
        {store.l(
          'Uses perceptual OKLab color extraction to coordinate Windows Accent, DWM palette, and Light/Dark mode with your active wallpaper.',
          'يستخرج اللون السائد بتحليل OKLab لتنسيق لون التمييز ونمط النظام مع خلفيتك النشطة.',
        )}
      </p>
    </div>
  </div>
  <div class="adaptive-actions">
    <button type="button" class="btn btn-sm" onclick={extractNow}>
      <Sparkles size={12} strokeWidth={1.7} />
      <span>{store.l('Match Now', 'مطابقة الآن')}</span>
    </button>
    <Toggle
      compact={true}
      checked={pers?.auto_match_wallpaper_accent ?? false}
      label={store.l('Auto-Match', 'تلقائي')}
      onchange={toggleAutoMatch}
    />
  </div>
</section>

<div class="toolbar">
  <span class="section-label">
    {store.l('System Themes', 'سمات النظام')}
    <span class="count-chip tabular">{themes.length}</span>
  </span>
  <div class="tool-btns">
    {#if themeStatus?.can_revert}
      <button type="button" class="btn btn-ghost btn-sm" onclick={revertTheme}>
        <RotateCcw size={13} strokeWidth={1.6} />
        <span>{store.l('Revert', 'تراجع')}</span>
      </button>
    {/if}
    <button type="button" class="btn btn-sm" onclick={importTheme}>
      <Upload size={13} strokeWidth={1.6} />
      <span>{store.l('Import', 'استيراد')}</span>
    </button>
    <button type="button" class="btn btn-sm" disabled={!store.connected} onclick={exportTheme}>
      <Download size={13} strokeWidth={1.6} />
      <span>{store.l('Export', 'تصدير')}</span>
    </button>
  </div>
</div>

<section class="theme-grid">
  <!-- Initial Setting Reset Card -->
  <div class="theme-card" class:active={!activeThemeId && !pers?.os_theme_mode && !pers?.os_accent_rgb}>
    <div class="card-media initial-media">
      <div class="mini-win dark">
        <div class="mini-bar"><span class="mini-dot" style:background="#0078d4"></span></div>
        <div class="mini-dock"></div>
      </div>
      {#if !activeThemeId && !pers?.os_theme_mode && !pers?.os_accent_rgb}
        <span class="badge active-badge">
          <Check size={11} strokeWidth={2.4} />
          <span>{store.l('Active', 'نشط')}</span>
        </span>
      {:else}
        <button type="button" class="hover-apply" onclick={applyInitialTheme}>
          {store.l('Apply', 'تطبيق')}
        </button>
      {/if}
    </div>
    <div class="card-foot">
      <div class="foot-text">
        <strong>{store.l('Initial Setting', 'الإعداد الافتراضي')}</strong>
        <span class="meta">{store.l('Native Windows theme & accent', 'سمة ولون ويندوز الأصلي')}</span>
      </div>
      <span class="accent-dot" style:background="#0078d4"></span>
    </div>
  </div>

  {#each themes as th (th.id)}
    {@const isActive = activeThemeId === th.id}
    {@const isLight = th.theme_mode === 'light'}
    <div class="theme-card" class:active={isActive}>
      <div class="card-media">
        {#if th.thumb_url}
          <MediaImage src={th.thumb_url} alt={th.name} ratio="16 / 9" />
        {:else}
          <div
            class="fallback-grad"
            style:background={`radial-gradient(circle at 25% 25%, ${hex(th.accent_rgb)}, #0b0e14 82%)`}
          ></div>
        {/if}

        <!-- Bottom-right miniature Windows Theme Swatch Badge -->
        <div class="win-swatch" class:light={isLight} aria-hidden="true">
          <div class="sw-win">
            <span class="sw-accent" style:background={hex(th.accent_rgb)}></span>
            <span class="sw-lines"></span>
          </div>
          <div class="sw-bar">
            <span class="sw-pill" style:background={hex(th.accent_rgb)}></span>
          </div>
        </div>

        {#if isActive}
          <span class="badge active-badge">
            <Check size={11} strokeWidth={2.4} />
            <span>{store.l('Active', 'نشط')}</span>
          </span>
        {:else}
          <button type="button" class="hover-apply" onclick={() => applyTheme(th)}>
            {store.l('Apply', 'تطبيق')}
          </button>
        {/if}
      </div>

      <div class="card-foot">
        <div class="foot-text">
          <strong>{th.name}</strong>
          <span class="meta">
            {isLight ? store.l('Light', 'فاتح') : store.l('Dark', 'داكن')}
            {#if taskbarLabel(th.paired_taskbar_style)}
              {' · '}{taskbarLabel(th.paired_taskbar_style)}
            {/if}
            {' · '}{cursorLabel(th.cursor_pack_id)}
          </span>
        </div>
        <span class="accent-dot" style:background={hex(th.accent_rgb)}></span>
      </div>
    </div>
  {/each}
</section>

<style>
  .adaptive-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 20px;
    border-radius: var(--radius-lg);
    background: var(--surface-glass);
    backdrop-filter: blur(18px) saturate(140%);
    flex-wrap: wrap;
  }

  .adaptive-left {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: 1;
    min-width: 240px;
  }

  .adaptive-left strong {
    font-size: var(--text-base);
    font-weight: 600;
  }

  .adaptive-left p {
    margin: 3px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .swatch-ring {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #fff;
    flex-shrink: 0;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.28);
  }

  .adaptive-actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .section-label {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  .count-chip {
    padding: 2px 9px;
    border-radius: var(--radius-pill);
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-secondary);
  }

  .tool-btns {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .theme-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(335px, 1fr));
    gap: 20px;
  }

  .theme-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    border-radius: var(--radius-lg);
    transition: transform var(--dur-fast) var(--ease-press);
  }

  .theme-card:hover {
    transform: translateY(-2px);
  }

  .card-media {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background: var(--surface-elevated);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .theme-card.active .card-media {
    box-shadow: 0 0 0 2px var(--accent-bright);
  }

  .initial-media {
    background: linear-gradient(135deg, #161b26 0%, #1e293b 52%, #0f172a 100%);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-win {
    width: 58%;
    height: 58%;
    border-radius: 8px;
    background: rgba(20, 24, 34, 0.85);
    border: 1px solid rgba(255, 255, 255, 0.16);
    padding: 8px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
  }

  .mini-bar {
    display: flex;
    gap: 4px;
  }

  .mini-dot {
    width: 14px;
    height: 4px;
    border-radius: 3px;
  }

  .mini-dock {
    height: 7px;
    width: 100%;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.14);
  }

  .fallback-grad {
    width: 100%;
    height: 100%;
  }

  .win-swatch {
    position: absolute;
    inset-inline-end: 9px;
    bottom: 9px;
    width: 48px;
    height: 34px;
    border-radius: 7px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    background: rgba(16, 20, 28, 0.88);
    border: 1px solid rgba(255, 255, 255, 0.22);
    backdrop-filter: blur(8px);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.38);
    pointer-events: none;
  }

  .win-swatch.light {
    background: rgba(248, 250, 252, 0.92);
    border-color: rgba(15, 23, 42, 0.18);
  }

  .sw-win {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .sw-accent {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    flex-shrink: 0;
  }

  .sw-lines {
    flex: 1;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.3);
  }

  .win-swatch.light .sw-lines {
    background: rgba(15, 23, 42, 0.22);
  }

  .sw-bar {
    height: 6px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.14);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .win-swatch.light .sw-bar {
    background: rgba(15, 23, 42, 0.12);
  }

  .sw-pill {
    width: 16px;
    height: 3px;
    border-radius: 2px;
  }

  .active-badge {
    position: absolute;
    top: 12px;
    inset-inline-start: 12px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 12px;
    border-radius: var(--radius-pill);
    background: rgba(16, 185, 129, 0.92);
    color: #fff;
    font-size: 13.5px;
    font-weight: 600;
  }

  .hover-apply {
    position: absolute;
    top: 12px;
    inset-inline-end: 12px;
    padding: 7px 15px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.95);
    color: #0b0e14;
    font-size: 14px;
    font-weight: 600;
    opacity: 0;
    transform: translateY(-2px);
    transition: opacity var(--dur-fast) ease, transform var(--dur-fast) ease;
  }

  .theme-card:hover .hover-apply,
  .hover-apply:focus-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .card-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-inline: 2px;
  }

  .foot-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .card-foot strong {
    font-size: 16.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .accent-dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    flex-shrink: 0;
  }
</style>
