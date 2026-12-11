<script lang="ts">
  import Pipette from '@lucide/svelte/icons/pipette';
  import Power from '@lucide/svelte/icons/power';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Search from '@lucide/svelte/icons/search';
  import Wifi from '@lucide/svelte/icons/wifi';
  import Volume2 from '@lucide/svelte/icons/volume-2';
  import X from '@lucide/svelte/icons/x';
  import { getCurrentDesktopWallpaper } from '../../lib/ipc';
  import { DESKTOP_PREVIEW_ICONS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type {
    DesktopWallpaperDto,
    StartMenuStylePreset,
    TaskbarAlignment,
    TaskbarStylePreset,
  } from '../../lib/types';

  interface Props {
    open: boolean;
    kind: 'taskbar' | 'start_menu';
    presetId: TaskbarStylePreset | StartMenuStylePreset;
    presetName: string;
    opacityPct: number;
    tintRgb: number | null;
    supportsOpacity?: boolean;
    supportsTint?: boolean;
    alignment?: TaskbarAlignment;
    onOpacityChange: (pct: number, immediate: boolean) => void;
    onTintChange: (rgb: number | null, immediate: boolean) => void;
    onReset: () => void;
    onclose: () => void;
  }

  let {
    open,
    kind,
    presetId,
    presetName,
    opacityPct,
    tintRgb,
    supportsOpacity = true,
    supportsTint = true,
    alignment = 'center',
    onOpacityChange,
    onTintChange,
    onReset,
    onclose,
  }: Props = $props();

  const TINT_SWATCHES: Array<{ rgb: number | null; labelEn: string; labelAr: string; css: string }> = [
    { rgb: null, labelEn: 'Auto', labelAr: 'تلقائي', css: 'conic-gradient(#38bdf8, #a855f7, #f43f5e, #38bdf8)' },
    { rgb: 0x0f172a, labelEn: 'Obsidian', labelAr: 'سبج داكن', css: '#0f172a' },
    { rgb: 0x1d4ed8, labelEn: 'Cobalt', labelAr: 'أزرق كوبالت', css: '#1d4ed8' },
    { rgb: 0x0f766e, labelEn: 'Teal', labelAr: 'أخضر بحري', css: '#0f766e' },
    { rgb: 0x7c3aed, labelEn: 'Violet', labelAr: 'بنفسجي', css: '#7c3aed' },
    { rgb: 0xbe123c, labelEn: 'Crimson', labelAr: 'قرمزي', css: '#be123c' },
    { rgb: 0x15803d, labelEn: 'Emerald', labelAr: 'زمردي', css: '#15803d' },
    { rgb: 0xd97706, labelEn: 'Amber', labelAr: 'كهرماني', css: '#d97706' },
    { rgb: 0xf1f5f9, labelEn: 'Porcelain', labelAr: 'أبيض ثلجي', css: '#f1f5f9' },
  ];

  let wallpaper = $state<DesktopWallpaperDto | null>(null);
  let wallpaperFailed = $state(false);
  let colorInputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (!open) return;
    let cancelled = false;
    wallpaperFailed = false;
    void getCurrentDesktopWallpaper()
      .then((dto) => {
        if (!cancelled) {
          wallpaper = dto;
        }
      })
      .catch(() => {
        if (!cancelled) {
          wallpaper = { url: null, bg_color_hex: '#0c1018', fit: 'fill' };
        }
      });
    return () => {
      cancelled = true;
    };
  });

  function onKeyDown(ev: KeyboardEvent) {
    if (open && ev.key === 'Escape') {
      ev.stopPropagation();
      onclose();
    }
  }

  function rgbToHex(rgb: number): string {
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  function hexToRgb(hex: string): number {
    const clean = hex.replace('#', '');
    const parsed = Number.parseInt(clean, 16);
    return Number.isFinite(parsed) ? parsed & 0xffffff : 0x1d4ed8;
  }

  function unpackRgb(rgb: number): [number, number, number] {
    return [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
  }

  function baseRgbForPreset(): [number, number, number] {
    if (tintRgb !== null) {
      return unpackRgb(tintRgb);
    }
    const osAccent = store.data?.os_prefs.accent_rgb ?? 0x2563eb;
    switch (presetId) {
      case 'transparent_white':
      case 'acrylic_white':
        return [244, 247, 252];
      case 'transparent_accented':
      case 'acrylic_accented':
        return unpackRgb(osAccent);
      case 'transparent_black':
      case 'acrylic_black':
        return [10, 13, 20];
      case 'window_glass':
      case 'down_aero':
        return [48, 118, 192];
      case 'everblush':
        return [20, 27, 30];
      case 'liquid_glass':
        return [32, 42, 62];
      case 'acrylic_clear':
      case 'translucent':
        return [24, 30, 44];
      default:
        return [18, 22, 32];
    }
  }

  let liveVisual = $derived.by(() => {
    const [r, g, b] = baseRgbForPreset();
    const t = Math.max(0, Math.min(1, opacityPct / 100));
    const isTransparentFamily = presetId.startsWith('transparent_');
    const isGlassAero = presetId === 'window_glass' || presetId === 'down_aero';
    const isLiquid = presetId === 'liquid_glass';
    const isEverblush = presetId === 'everblush';
    const isFluent2 = presetId === 'fluent2_inspired';

    const alpha = isTransparentFamily
      ? Number((t * 0.78).toFixed(3))
      : isLiquid
        ? Number((0.08 + t * 0.68).toFixed(3))
        : Number((0.04 + t * 0.92).toFixed(3));

    const blurPx = isTransparentFamily
      ? Math.round(t * 4)
      : isLiquid
        ? Math.round(14 + t * 14)
        : Math.round(10 + t * 14);

    const lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
    const darkInk = lum > 0.62 && alpha > 0.34;

    const surfaceBg = isGlassAero
      ? `linear-gradient(180deg, rgba(${Math.min(255, r + 96)}, ${Math.min(255, g + 96)}, ${Math.min(255, b + 96)}, ${Math.min(0.95, alpha * 0.72).toFixed(3)}) 0%, rgba(${r}, ${g}, ${b}, ${alpha}) 52%, rgba(${Math.max(0, r - 24)}, ${Math.max(0, g - 24)}, ${Math.max(0, b - 24)}, ${Math.min(0.98, alpha + 0.08).toFixed(3)}) 100%)`
      : isLiquid
        ? `linear-gradient(145deg, rgba(255, 255, 255, ${(0.12 + t * 0.14).toFixed(3)}) 0%, rgba(${r}, ${g}, ${b}, ${alpha}) 48%, rgba(${Math.max(0, r - 12)}, ${Math.max(0, g - 12)}, ${Math.max(0, b - 12)}, ${Math.min(0.94, alpha + 0.08).toFixed(3)}) 100%)`
        : `rgba(${r}, ${g}, ${b}, ${alpha})`;

    const borderColor = isEverblush
      ? 'rgba(140, 207, 126, 0.58)'
      : isGlassAero
        ? 'rgba(205, 236, 255, 0.62)'
        : isLiquid
          ? 'rgba(226, 244, 255, 0.56)'
          : isFluent2
            ? 'rgba(96, 165, 250, 0.52)'
            : darkInk
              ? 'rgba(15, 23, 42, 0.2)'
              : 'rgba(255, 255, 255, 0.22)';

    const topHighlight = isGlassAero || isLiquid
      ? 'inset 0 1px 0 rgba(255, 255, 255, 0.45), 0 12px 32px rgba(0, 0, 0, 0.42)'
      : darkInk
        ? 'inset 0 1px 0 rgba(255, 255, 255, 0.6), 0 10px 28px rgba(0, 0, 0, 0.28)'
        : 'inset 0 1px 0 rgba(255, 255, 255, 0.16), 0 12px 32px rgba(0, 0, 0, 0.44)';

    return {
      surfaceBg,
      borderColor,
      topHighlight,
      backdropFilter: `blur(${blurPx}px) saturate(${isLiquid ? 175 : 150}%)`,
      darkInk,
      ink: darkInk ? '#0f172a' : '#f8fafc',
      inkMuted: darkInk ? 'rgba(15, 23, 42, 0.66)' : 'rgba(248, 250, 252, 0.72)',
      pillBg: darkInk ? 'rgba(15, 23, 42, 0.09)' : 'rgba(255, 255, 255, 0.14)',
      pillBorder: darkInk ? 'rgba(15, 23, 42, 0.14)' : 'rgba(255, 255, 255, 0.18)',
      isEverblush,
      isGlassAero,
      isLiquid,
    };
  });

  let taskbarShape = $derived.by<'bar' | 'bubbles' | 'dock' | 'matter' | 'squircle'>(() => {
    if (presetId === 'bubbles') return 'bubbles';
    if (presetId === 'dock_like') return 'dock';
    if (presetId === 'matter') return 'matter';
    if (presetId === 'squircle') return 'squircle';
    return 'bar';
  });

  let startLayout = $derived.by(() => {
    const isSideBySide =
      presetId === 'side_by_side' ||
      presetId === 'side_by_side_reversal' ||
      presetId === 'side_by_side_minimal';
    const reversed = presetId === 'side_by_side_reversal' || presetId === 'side_by_side_minimal';
    const hideRecommended =
      presetId === 'no_recommended' ||
      presetId === 'minimal_compact' ||
      presetId === 'clean_pinned_focus' ||
      presetId === 'side_by_side_minimal' ||
      presetId === 'university_menu' ||
      presetId === 'down_aero';
    const radiusPx =
      presetId === 'liquid_glass'
        ? 20
        : presetId === 'university_menu'
          ? 8
          : presetId === 'down_aero'
            ? 12
            : 14;
    return { isSideBySide, reversed, hideRecommended, radiusPx };
  });

  let wallpaperFitCss = $derived.by(() => {
    switch (wallpaper?.fit) {
      case 'fit':
        return 'contain';
      case 'stretch':
        return 'fill';
      case 'center':
        return 'none';
      default:
        return 'cover';
    }
  });

  let colorPickerHex = $derived(tintRgb !== null ? rgbToHex(tintRgb) : '#3b82f6');
  let customTintSelected = $derived(
    tintRgb !== null && !TINT_SWATCHES.some((sw) => sw.rgb === tintRgb),
  );
  let previewApps = DESKTOP_PREVIEW_ICONS.slice(0, 5);
  let startApps = DESKTOP_PREVIEW_ICONS;
</script>

<svelte:window onkeydown={onKeyDown} />

{#if open}
  <div
    class="modal-layer"
    role="dialog"
    aria-modal="true"
    aria-label={store.l(`Customize ${presetName}`, `تخصيص ${presetName}`)}
  >
    <button
      type="button"
      class="modal-scrim"
      aria-label={store.l('Close customization popup', 'إغلاق نافذة التخصيص')}
      onclick={onclose}
    ></button>

    <div class="modal-card">
      <header class="modal-head">
        <div class="modal-title-group">
          <h2>{presetName}</h2>
          <span class="kind-chip">
            {kind === 'taskbar'
              ? store.l('Taskbar', 'شريط المهام')
              : store.l('Start Menu', 'قائمة ابدأ')}
          </span>
        </div>

        <div class="modal-head-actions">
          <button
            type="button"
            class="btn btn-sm reset-pill"
            title={store.l('Reset opacity & tint to defaults', 'إعادة الشفافية واللون للافتراضي')}
            onclick={onReset}
          >
            <RotateCcw size={14} strokeWidth={1.7} />
            <span>{store.l('Reset', 'إعادة ضبط')}</span>
          </button>
          <button
            type="button"
            class="btn btn-icon close-btn"
            aria-label={store.l('Close', 'إغلاق')}
            onclick={onclose}
          >
            <X size={18} strokeWidth={1.7} />
          </button>
        </div>
      </header>

      <!-- Real Current Windows Desktop Wallpaper + Live Interactive Shell Preview -->
      <div
        class="preview-stage"
        style:background={wallpaper?.bg_color_hex
          ? `radial-gradient(circle at 22% 18%, rgba(255,255,255,0.06), transparent 55%), ${wallpaper.bg_color_hex}`
          : 'linear-gradient(135deg, #101624 0%, #090c14 100%)'}
      >
        {#if wallpaper?.url && !wallpaperFailed}
          <img
            class="wp-bg"
            src={wallpaper.url}
            alt=""
            style:object-fit={wallpaperFitCss}
            decoding="async"
            draggable="false"
            onerror={() => (wallpaperFailed = true)}
          />
        {/if}

        <span class="stage-live-badge">
          <span class="live-dot"></span>
          <span>{store.l('Live Desktop Preview', 'معاينة حية على خلفيتك')}</span>
        </span>

        {#if kind === 'taskbar'}
          <div
            class="live-tb-wrap"
            class:shape-bubbles={taskbarShape === 'bubbles'}
            class:shape-dock={taskbarShape === 'dock'}
            class:shape-matter={taskbarShape === 'matter'}
            class:shape-squircle={taskbarShape === 'squircle'}
            class:align-left={alignment === 'left'}
          >
            {#if taskbarShape === 'bubbles'}
              <div
                class="tb-pill tb-weather-pill"
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <span class="sun-dot"></span>
                <span>18°</span>
              </div>

              <div
                class="tb-pill tb-center-pill"
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <svg class="win-logo" width="18" height="18" viewBox="0 0 16 16" aria-hidden="true">
                  <rect x="1" y="1" width="6.4" height="6.4" rx="1" fill="#38bdf8" />
                  <rect x="8.6" y="1" width="6.4" height="6.4" rx="1" fill="#60a5fa" />
                  <rect x="1" y="8.6" width="6.4" height="6.4" rx="1" fill="#0ea5e9" />
                  <rect x="8.6" y="8.6" width="6.4" height="6.4" rx="1" fill="#2563eb" />
                </svg>
                <span
                  class="tb-search"
                  style:background={liveVisual.pillBg}
                  style:border-color={liveVisual.pillBorder}
                  style:color={liveVisual.inkMuted}
                >
                  <Search size={12} strokeWidth={2} />
                  <span>{store.l('Search', 'بحث')}</span>
                </span>
                {#each previewApps as app, idx (app.id)}
                  <span class="tb-app-item" class:running={idx === 0}>
                    <img src={app.src} alt="" width="20" height="20" draggable="false" />
                  </span>
                {/each}
              </div>

              <div
                class="tb-pill tb-tray-pill"
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <Wifi size={12} strokeWidth={1.8} />
                <Volume2 size={12} strokeWidth={1.8} />
                <span class="tray-time tabular">12:00</span>
              </div>
            {:else if taskbarShape === 'dock'}
              <div
                class="tb-pill tb-center-pill dock-capsule"
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <svg class="win-logo" width="18" height="18" viewBox="0 0 16 16" aria-hidden="true">
                  <rect x="1" y="1" width="6.4" height="6.4" rx="1" fill="#38bdf8" />
                  <rect x="8.6" y="1" width="6.4" height="6.4" rx="1" fill="#60a5fa" />
                  <rect x="1" y="8.6" width="6.4" height="6.4" rx="1" fill="#0ea5e9" />
                  <rect x="8.6" y="8.6" width="6.4" height="6.4" rx="1" fill="#2563eb" />
                </svg>
                <span
                  class="tb-search"
                  style:background={liveVisual.pillBg}
                  style:border-color={liveVisual.pillBorder}
                  style:color={liveVisual.inkMuted}
                >
                  <Search size={12} strokeWidth={2} />
                  <span>{store.l('Search', 'بحث')}</span>
                </span>
                {#each previewApps as app, idx (app.id)}
                  <span class="tb-app-item" class:running={idx === 0}>
                    <img src={app.src} alt="" width="20" height="20" draggable="false" />
                  </span>
                {/each}
              </div>

              <div
                class="tb-pill tb-tray-pill dock-tray"
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <Wifi size={12} strokeWidth={1.8} />
                <Volume2 size={12} strokeWidth={1.8} />
                <span class="tray-time tabular">12:00</span>
              </div>
            {:else}
              <div
                class="tb-full-bar"
                class:floating-matter={taskbarShape === 'matter'}
                class:floating-squircle={taskbarShape === 'squircle'}
                style:background={liveVisual.surfaceBg}
                style:border-color={liveVisual.borderColor}
                style:backdrop-filter={liveVisual.backdropFilter}
                style:box-shadow={liveVisual.topHighlight}
                style:color={liveVisual.ink}
              >
                <div class="tb-side-left">
                  {#if alignment === 'center'}
                    <span class="sun-dot"></span>
                    <span class="tray-weather" style:color={liveVisual.inkMuted}>18°</span>
                  {/if}
                </div>

                <div class="tb-icons-cluster" class:left-anchored={alignment === 'left'}>
                  <svg class="win-logo" width="18" height="18" viewBox="0 0 16 16" aria-hidden="true">
                    <rect x="1" y="1" width="6.4" height="6.4" rx="1" fill="#38bdf8" />
                    <rect x="8.6" y="1" width="6.4" height="6.4" rx="1" fill="#60a5fa" />
                    <rect x="1" y="8.6" width="6.4" height="6.4" rx="1" fill="#0ea5e9" />
                    <rect x="8.6" y="8.6" width="6.4" height="6.4" rx="1" fill="#2563eb" />
                  </svg>
                  <span
                    class="tb-search"
                    style:background={liveVisual.pillBg}
                    style:border-color={liveVisual.pillBorder}
                    style:color={liveVisual.inkMuted}
                  >
                    <Search size={12} strokeWidth={2} />
                    <span>{store.l('Search', 'بحث')}</span>
                  </span>
                  {#each previewApps as app, idx (app.id)}
                    <span class="tb-app-item" class:running={idx === 0}>
                      <img src={app.src} alt="" width="20" height="20" draggable="false" />
                    </span>
                  {/each}
                </div>

                <div class="tb-side-right" style:color={liveVisual.ink}>
                  <Wifi size={12} strokeWidth={1.8} />
                  <Volume2 size={12} strokeWidth={1.8} />
                  <span class="tray-time tabular">12:00</span>
                </div>
              </div>
            {/if}
          </div>
        {:else}
          <!-- Live Interactive Windows 11 Start Menu over Real Desktop Wallpaper -->
          <div class="live-sm-scene">
            <div
              class="live-sm-panel"
              class:side-by-side={startLayout.isSideBySide}
              class:compact-panel={startLayout.hideRecommended && !startLayout.isSideBySide}
              style:border-radius={`${startLayout.radiusPx}px`}
              style:background={liveVisual.surfaceBg}
              style:border-color={liveVisual.borderColor}
              style:backdrop-filter={liveVisual.backdropFilter}
              style:box-shadow={liveVisual.topHighlight}
              style:color={liveVisual.ink}
            >
              <div
                class="sm-search-bar"
                style:background={liveVisual.pillBg}
                style:border-color={liveVisual.pillBorder}
                style:color={liveVisual.inkMuted}
              >
                <Search size={12.5} strokeWidth={1.9} />
                <span>{store.l('Search for apps, settings, and documents', 'ابحث عن التطبيقات والإعدادات...')}</span>
              </div>

              {#if startLayout.isSideBySide}
                <div class="sm-split" class:reversed={startLayout.reversed}>
                  <div class="sm-col">
                    <span class="sm-sec-lbl" style:color={liveVisual.inkMuted}>
                      {store.l('Pinned', 'المثبّتة')}
                    </span>
                    <div class="sm-app-grid cols-4">
                      {#each startApps as app (app.id)}
                        <div class="sm-app-cell">
                          <img src={app.src} alt="" width="22" height="22" draggable="false" />
                          <span style:color={liveVisual.inkMuted}>{store.l(app.labelEn, app.labelAr)}</span>
                        </div>
                      {/each}
                    </div>
                  </div>
                  <div
                    class="sm-col sm-all-col"
                    style:border-inline-start-color={liveVisual.pillBorder}
                  >
                    <span class="sm-sec-lbl" style:color={liveVisual.inkMuted}>
                      {store.l('All apps', 'كل التطبيقات')}
                    </span>
                    <div class="sm-list-rows">
                      {#each startApps.slice(0, 5) as app (app.id)}
                        <div class="sm-list-row">
                          <img src={app.src} alt="" width="15" height="15" draggable="false" />
                          <span style:color={liveVisual.ink}>{store.l(app.labelEn, app.labelAr)}</span>
                        </div>
                      {/each}
                    </div>
                  </div>
                </div>
              {:else}
                <div class="sm-block">
                  <span class="sm-sec-lbl" style:color={liveVisual.inkMuted}>
                    {store.l('Pinned', 'المثبّتة')}
                  </span>
                  <div class="sm-app-grid cols-4">
                    {#each startApps as app (app.id)}
                      <div class="sm-app-cell">
                        <img src={app.src} alt="" width="24" height="24" draggable="false" />
                        <span style:color={liveVisual.inkMuted}>{store.l(app.labelEn, app.labelAr)}</span>
                      </div>
                    {/each}
                  </div>
                </div>

                {#if !startLayout.hideRecommended}
                  <div class="sm-block">
                    <span class="sm-sec-lbl" style:color={liveVisual.inkMuted}>
                      {store.l('Recommended', 'مقترح')}
                    </span>
                    <div class="sm-rec-grid">
                      {#each startApps.slice(0, 2) as app (app.id)}
                        <div class="sm-rec-item" style:background={liveVisual.pillBg}>
                          <img src={app.src} alt="" width="16" height="16" draggable="false" />
                          <span style:color={liveVisual.ink}>{store.l(app.labelEn, app.labelAr)}</span>
                        </div>
                      {/each}
                    </div>
                  </div>
                {/if}
              {/if}

              <div class="sm-panel-foot" style:border-top-color={liveVisual.pillBorder}>
                <div class="sm-user">
                  <span class="user-avatar" style:background={liveVisual.pillBg}>D</span>
                  <span style:color={liveVisual.ink}>Deskr</span>
                </div>
                <span
                  class="power-orb"
                  class:aero-orb={presetId === 'down_aero'}
                  style:background={liveVisual.pillBg}
                  style:color={liveVisual.ink}
                >
                  <Power size={12} strokeWidth={2} />
                </span>
              </div>
            </div>

            <div class="sm-anchor-bar" aria-hidden="true">
              <svg width="14" height="14" viewBox="0 0 16 16">
                <rect x="1" y="1" width="6.4" height="6.4" rx="1" fill="#38bdf8" />
                <rect x="8.6" y="1" width="6.4" height="6.4" rx="1" fill="#60a5fa" />
                <rect x="1" y="8.6" width="6.4" height="6.4" rx="1" fill="#0ea5e9" />
                <rect x="8.6" y="8.6" width="6.4" height="6.4" rx="1" fill="#2563eb" />
              </svg>
              {#each previewApps.slice(0, 4) as app (app.id)}
                <img src={app.src} alt="" width="15" height="15" draggable="false" />
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <!-- Live Auto-Apply Controls -->
      <div class="controls-panel">
        {#if supportsOpacity}
          <div class="control-block">
            <div class="control-head">
              <label for="shell-opacity-range" class="control-title">
                {store.l('Opacity & Transparency', 'الشفافية والوضوح')}
              </label>
              <strong class="readout-pill tabular">{opacityPct}%</strong>
            </div>
            <input
              id="shell-opacity-range"
              type="range"
              class="field-range"
              min="0"
              max="100"
              step="1"
              value={opacityPct}
              style:--pct={`${opacityPct}%`}
              aria-label={store.l('Surface opacity', 'شفافية السطح')}
              oninput={(e) => {
                const v = Number((e.currentTarget as HTMLInputElement).value);
                onOpacityChange(v, false);
              }}
              onchange={(e) => {
                const v = Number((e.currentTarget as HTMLInputElement).value);
                onOpacityChange(v, true);
              }}
            />
          </div>
        {/if}

        {#if supportsTint}
          <div class="control-block">
            <div class="control-head">
              <span class="control-title">{store.l('Color & Tint', 'اللون والصبغة')}</span>
              <span class="hex-readout mono">
                {tintRgb !== null ? rgbToHex(tintRgb).toUpperCase() : store.l('Auto', 'تلقائي')}
              </span>
            </div>

            <div class="tint-controls">
              <div class="swatch-list">
                {#each TINT_SWATCHES as sw (sw.labelEn)}
                  <button
                    type="button"
                    class="swatch-dot"
                    class:selected={tintRgb === sw.rgb}
                    style:background={sw.css}
                    title={store.l(sw.labelEn, sw.labelAr)}
                    aria-label={store.l(sw.labelEn, sw.labelAr)}
                    onclick={() => onTintChange(sw.rgb, true)}
                  ></button>
                {/each}
              </div>

              <div class="custom-color-wrap">
                <button
                  type="button"
                  class="btn btn-sm custom-color-btn"
                  class:selected={customTintSelected}
                  onclick={() => colorInputEl?.click()}
                >
                  <span class="custom-chip" style:background={colorPickerHex}></span>
                  <Pipette size={14} strokeWidth={1.8} />
                  <span>{store.l('Custom', 'مخصص')}</span>
                </button>
                <input
                  bind:this={colorInputEl}
                  type="color"
                  class="sr-color-input"
                  value={colorPickerHex}
                  aria-label={store.l('Pick custom tint color', 'اختيار لون مخصص')}
                  oninput={(e) => {
                    const rgb = hexToRgb((e.currentTarget as HTMLInputElement).value);
                    onTintChange(rgb, false);
                  }}
                  onchange={(e) => {
                    const rgb = hexToRgb((e.currentTarget as HTMLInputElement).value);
                    onTintChange(rgb, true);
                  }}
                />
              </div>
            </div>
          </div>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  @keyframes modalFade {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes modalPop {
    from {
      opacity: 0;
      transform: scale(0.96) translateY(8px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .modal-layer {
    position: fixed;
    inset: var(--titlebar-h) 0 0 0;
    z-index: 70;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .modal-scrim {
    position: absolute;
    inset: 0;
    background: rgba(4, 5, 9, 0.72);
    backdrop-filter: blur(8px);
    animation: modalFade 150ms ease both;
    cursor: default;
  }

  .modal-card {
    position: relative;
    z-index: 1;
    width: min(760px, 94vw);
    max-height: calc(100vh - var(--titlebar-h) - 48px);
    overflow-y: auto;
    border-radius: var(--radius-xl);
    background: var(--surface-elevated);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    padding: 20px 22px 22px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    animation: modalPop 200ms var(--ease-spring) both;
  }

  .modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }

  .modal-title-group {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .modal-title-group h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 650;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .kind-chip {
    padding: 3px 10px;
    border-radius: var(--radius-pill);
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    font-size: var(--text-xs);
    font-weight: 550;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .modal-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .reset-pill {
    background: var(--surface-interactive);
    color: var(--text-secondary);
  }

  .reset-pill:hover {
    color: var(--text-primary);
  }

  .close-btn {
    border-radius: var(--radius-pill);
  }

  /* Real Windows Desktop Wallpaper Live Preview Stage */
  .preview-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-lg);
    overflow: hidden;
    border: 1px solid var(--border-strong);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.08);
    isolation: isolate;
  }

  .wp-bg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    z-index: 0;
  }

  .stage-live-badge {
    position: absolute;
    top: 12px;
    inset-inline-start: 12px;
    z-index: 3;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 5px 11px;
    border-radius: var(--radius-pill);
    background: rgba(8, 10, 15, 0.68);
    border: 1px solid rgba(255, 255, 255, 0.14);
    backdrop-filter: blur(12px);
    color: #f4f6fa;
    font-size: 12px;
    font-weight: 550;
  }

  .live-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--status-live);
  }

  /* Live Taskbar Preview Geometry */
  .live-tb-wrap {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .live-tb-wrap.shape-bubbles {
    padding: 0 14px 12px;
    justify-content: space-between;
  }

  .live-tb-wrap.shape-dock {
    padding: 0 14px 12px;
    justify-content: center;
  }

  .live-tb-wrap.shape-matter,
  .live-tb-wrap.shape-squircle {
    padding: 0 16px 10px;
  }

  .tb-full-bar {
    width: 100%;
    height: 46px;
    padding-inline: 14px;
    border-top: 1px solid;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 10px;
    transition:
      background 80ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .tb-full-bar.floating-matter {
    border: 1px solid;
    border-radius: 12px;
    height: 44px;
  }

  .tb-full-bar.floating-squircle {
    border: 1px solid;
    border-radius: 20px;
    height: 44px;
  }

  .tb-pill {
    height: 42px;
    padding-inline: 12px;
    border-radius: var(--radius-pill);
    border: 1px solid;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    transition:
      background 80ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .dock-capsule {
    border-radius: 16px;
    height: 44px;
    padding-inline: 14px;
  }

  .dock-tray {
    position: absolute;
    inset-inline-end: 14px;
    bottom: 12px;
    border-radius: 14px;
  }

  .tb-side-left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 550;
  }

  .tb-icons-cluster {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }

  .tb-icons-cluster.left-anchored {
    grid-column: 1 / 3;
    justify-content: flex-start;
  }

  .tb-side-right {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  .sun-dot {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: linear-gradient(135deg, #fde047, #f59e0b);
    flex-shrink: 0;
  }

  .win-logo {
    flex-shrink: 0;
  }

  .tb-search {
    height: 26px;
    padding-inline: 10px 26px;
    border-radius: var(--radius-pill);
    border: 1px solid;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .tb-app-item {
    position: relative;
    width: 28px;
    height: 28px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .tb-app-item.running::after {
    content: '';
    position: absolute;
    bottom: 1px;
    width: 12px;
    height: 2.5px;
    border-radius: var(--radius-pill);
    background: #60a5fa;
  }

  .tray-time {
    font-size: 11.5px;
    font-weight: 600;
  }

  /* Live Start Menu Preview Scene */
  .live-sm-scene {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    padding: 36px 24px 0;
    gap: 10px;
  }

  .live-sm-panel {
    width: min(360px, 76%);
    border: 1px solid;
    padding: 14px 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    transition:
      background 80ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .live-sm-panel.side-by-side {
    width: min(468px, 86%);
  }

  .live-sm-panel.compact-panel {
    width: min(340px, 72%);
  }

  .sm-search-bar {
    height: 28px;
    padding-inline: 11px;
    border-radius: var(--radius-pill);
    border: 1px solid;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
  }

  .sm-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sm-sec-lbl {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .sm-split {
    display: grid;
    grid-template-columns: 1.3fr 1fr;
    gap: 12px;
  }

  .sm-split.reversed {
    grid-template-columns: 1fr 1.3fr;
  }

  .sm-split.reversed .sm-all-col {
    order: -1;
    border-inline-start: 0;
    border-inline-end: 1px solid var(--border-subtle);
    padding-inline-start: 0;
    padding-inline-end: 12px;
  }

  .sm-col {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .sm-all-col {
    border-inline-start: 1px solid;
    padding-inline-start: 12px;
  }

  .sm-app-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px 6px;
  }

  .sm-app-cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .sm-app-cell span {
    font-size: 9.5px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sm-list-rows {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sm-list-row {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 10.5px;
  }

  .sm-rec-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .sm-rec-item {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 7px;
    font-size: 10.5px;
  }

  .sm-panel-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 9px;
    border-top: 1px solid;
  }

  .sm-user {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 11px;
    font-weight: 550;
  }

  .user-avatar {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 10.5px;
    font-weight: 700;
  }

  .power-orb {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .power-orb.aero-orb {
    border-radius: 50%;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.45);
  }

  .sm-anchor-bar {
    width: 100%;
    height: 30px;
    background: rgba(14, 17, 24, 0.72);
    backdrop-filter: blur(14px);
    border-top: 1px solid rgba(255, 255, 255, 0.14);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }

  /* Controls Section */
  .controls-panel {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 16px 18px;
    border-radius: var(--radius-lg);
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
  }

  .control-block {
    display: flex;
    flex-direction: column;
    gap: 11px;
  }

  .control-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .control-title {
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text-primary);
  }

  .readout-pill {
    min-width: 48px;
    text-align: center;
    padding: 3px 10px;
    border-radius: var(--radius-xs);
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .hex-readout {
    padding: 3px 10px;
    border-radius: var(--radius-xs);
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 550;
  }

  .tint-controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
  }

  .swatch-list {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .swatch-dot {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.24);
    transition:
      transform var(--dur-instant) var(--ease-press),
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  :root[data-theme='light'] .swatch-dot {
    border-color: rgba(15, 23, 42, 0.24);
  }

  .swatch-dot:hover {
    transform: scale(1.12);
    border-color: var(--border-active);
  }

  .swatch-dot.selected {
    transform: scale(1.14);
    border-color: var(--text-primary);
    box-shadow: 0 0 0 2.5px var(--bg-canvas), 0 0 0 4.5px var(--accent-bright);
  }

  .custom-color-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .custom-color-btn {
    background: var(--surface-interactive);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .custom-color-btn.selected {
    border-color: var(--accent-bright);
    box-shadow: 0 0 0 1px var(--accent-bright);
  }

  .custom-chip {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.35);
    flex-shrink: 0;
  }

  .sr-color-input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }
</style>
