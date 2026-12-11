<script lang="ts">
  import Pipette from '@lucide/svelte/icons/pipette';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import X from '@lucide/svelte/icons/x';
  import { getCurrentDesktopWallpaper } from '../../lib/ipc';
  import { store } from '../../lib/store.svelte';
  import type {
    DesktopWallpaperDto,
    StartMenuStylePreset,
    TaskbarAlignment,
    TaskbarStylePreset,
  } from '../../lib/types';
  import ShellStartPreview from './ShellStartPreview.svelte';
  import ShellTaskbarPreview, { type LiveSurfaceStyle } from './ShellTaskbarPreview.svelte';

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

  const TINT_SWATCHES: Array<{ rgb: number; labelEn: string; labelAr: string; hex: string }> = [
    { rgb: 0x0f172a, labelEn: 'Obsidian', labelAr: 'سبج داكن', hex: '#0f172a' },
    { rgb: 0x1d4ed8, labelEn: 'Cobalt', labelAr: 'أزرق كوبالت', hex: '#1d4ed8' },
    { rgb: 0x0f766e, labelEn: 'Teal', labelAr: 'أخضر بحري', hex: '#0f766e' },
    { rgb: 0x7c3aed, labelEn: 'Violet', labelAr: 'بنفسجي', hex: '#7c3aed' },
    { rgb: 0xbe123c, labelEn: 'Crimson', labelAr: 'قرمزي', hex: '#be123c' },
    { rgb: 0x15803d, labelEn: 'Emerald', labelAr: 'زمردي', hex: '#15803d' },
    { rgb: 0xd97706, labelEn: 'Amber', labelAr: 'كهرماني', hex: '#d97706' },
    { rgb: 0xf1f5f9, labelEn: 'Porcelain', labelAr: 'أبيض ثلجي', hex: '#f1f5f9' },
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
          wallpaper = { url: null, bg_color_hex: '#0b0e16', fit: 'fill' };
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
        return [12, 15, 22];
      case 'window_glass':
      case 'down_aero':
        return [48, 118, 192];
      case 'everblush':
        return [20, 27, 30];
      case 'liquid_glass':
        return [34, 44, 66];
      case 'acrylic_clear':
      case 'translucent':
        return [24, 30, 44];
      default:
        return [24, 28, 38];
    }
  }

  let liveSurface = $derived.by<LiveSurfaceStyle>(() => {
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
        ? Number((0.08 + t * 0.64).toFixed(3))
        : Number((0.05 + t * 0.9).toFixed(3));

    const blurPx = isTransparentFamily
      ? Math.round(t * 4)
      : isLiquid
        ? Math.round(16 + t * 14)
        : Math.round(12 + t * 14);

    const lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
    const darkInk = lum > 0.62 && alpha > 0.34;

    const surfaceBg = isGlassAero
      ? `linear-gradient(180deg, rgba(${Math.min(255, r + 96)}, ${Math.min(255, g + 96)}, ${Math.min(255, b + 96)}, ${Math.min(0.92, alpha * 0.72).toFixed(3)}) 0%, rgba(${r}, ${g}, ${b}, ${alpha}) 52%, rgba(${Math.max(0, r - 24)}, ${Math.max(0, g - 24)}, ${Math.max(0, b - 24)}, ${Math.min(0.96, alpha + 0.08).toFixed(3)}) 100%)`
      : isLiquid
        ? `linear-gradient(145deg, rgba(255, 255, 255, ${(0.14 + t * 0.12).toFixed(3)}) 0%, rgba(${r}, ${g}, ${b}, ${alpha}) 48%, rgba(${Math.max(0, r - 12)}, ${Math.max(0, g - 12)}, ${Math.max(0, b - 12)}, ${Math.min(0.92, alpha + 0.06).toFixed(3)}) 100%)`
        : `rgba(${r}, ${g}, ${b}, ${alpha})`;

    const borderColor = isEverblush
      ? 'rgba(140, 207, 126, 0.52)'
      : isGlassAero
        ? 'rgba(210, 238, 255, 0.68)'
        : isLiquid
          ? 'rgba(228, 244, 255, 0.56)'
          : isFluent2
            ? 'rgba(96, 165, 250, 0.48)'
            : darkInk
              ? 'rgba(15, 23, 42, 0.18)'
              : 'rgba(255, 255, 255, 0.18)';

    const boxShadow = isGlassAero || isLiquid
      ? 'inset 0 1px 0 rgba(255, 255, 255, 0.44), 0 18px 46px rgba(0, 0, 0, 0.46)'
      : darkInk
        ? 'inset 0 1px 0 rgba(255, 255, 255, 0.65), 0 16px 38px rgba(0, 0, 0, 0.3)'
        : 'inset 0 1px 0 rgba(255, 255, 255, 0.14), 0 18px 46px rgba(0, 0, 0, 0.5)';

    return {
      surfaceBg,
      borderColor,
      boxShadow,
      backdropFilter: `blur(${blurPx}px) saturate(${isLiquid ? 175 : 155}%)`,
      darkInk,
      ink: darkInk ? '#0f172a' : '#f8fafc',
      inkMuted: darkInk ? 'rgba(15, 23, 42, 0.66)' : 'rgba(248, 250, 252, 0.72)',
      pillBg: darkInk ? 'rgba(15, 23, 42, 0.08)' : 'rgba(255, 255, 255, 0.11)',
      pillBorder: darkInk ? 'rgba(15, 23, 42, 0.15)' : 'rgba(255, 255, 255, 0.16)',
      tileBg: darkInk ? 'rgba(15, 23, 42, 0.06)' : 'rgba(255, 255, 255, 0.065)',
      tileBorder: darkInk ? 'rgba(15, 23, 42, 0.1)' : 'rgba(255, 255, 255, 0.09)',
    };
  });

  const COMPANION_TASKBAR_SURFACE: LiveSurfaceStyle = {
    surfaceBg: 'rgba(18, 22, 32, 0.78)',
    borderColor: 'rgba(255, 255, 255, 0.14)',
    boxShadow: 'inset 0 1px 0 rgba(255, 255, 255, 0.1)',
    backdropFilter: 'blur(18px) saturate(150%)',
    darkInk: false,
    ink: '#f8fafc',
    inkMuted: 'rgba(248, 250, 252, 0.72)',
    pillBg: 'rgba(255, 255, 255, 0.12)',
    pillBorder: 'rgba(255, 255, 255, 0.16)',
    tileBg: 'rgba(255, 255, 255, 0.08)',
    tileBorder: 'rgba(255, 255, 255, 0.1)',
  };

  let taskbarShape = $derived.by<'bar' | 'bubbles' | 'dock' | 'matter' | 'squircle'>(() => {
    if (presetId === 'bubbles') return 'bubbles';
    if (presetId === 'dock_like') return 'dock';
    if (presetId === 'matter') return 'matter';
    if (presetId === 'squircle') return 'squircle';
    return 'bar';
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

    <div class="modal-card" class:kind-taskbar={kind === 'taskbar'}>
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
            class="head-action-btn"
            title={store.l('Reset opacity & tint to defaults', 'إعادة الشفافية واللون للافتراضي')}
            onclick={onReset}
          >
            <RotateCcw size={13.5} strokeWidth={1.75} />
            <span>{store.l('Reset', 'إعادة ضبط')}</span>
          </button>
          <button
            type="button"
            class="head-close-btn"
            aria-label={store.l('Close', 'إغلاق')}
            onclick={onclose}
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>
      </header>

      <!-- Real Current Windows Desktop Wallpaper + Authentic Interactive Shell Preview -->
      <div
        class="preview-stage"
        class:stage-start={kind === 'start_menu'}
        class:stage-taskbar={kind === 'taskbar'}
        style:background={wallpaper?.bg_color_hex
          ? `radial-gradient(circle at 22% 18%, rgba(255,255,255,0.05), transparent 55%), ${wallpaper.bg_color_hex}`
          : 'linear-gradient(135deg, #0e1320 0%, #07090f 100%)'}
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

        {#if kind === 'taskbar'}
          <ShellTaskbarPreview shape={taskbarShape} {alignment} surface={liveSurface} />
        {:else}
          <div class="start-stage-anchor">
            <ShellStartPreview
              presetId={presetId as StartMenuStylePreset}
              surface={liveSurface}
            />
          </div>
          <ShellTaskbarPreview
            shape="bar"
            alignment="center"
            surface={COMPANION_TASKBAR_SURFACE}
            startActive={true}
            compact={true}
          />
        {/if}
      </div>

      <!-- Sleek Minimalist Controls Tray (live auto-apply) -->
      <div class="controls-tray">
        {#if supportsOpacity}
          <div class="ctrl-row">
            <label for="shell-opacity-range" class="ctrl-key">
              {store.l('Opacity', 'الشفافية')}
            </label>
            <div class="slider-track-wrap">
              <input
                id="shell-opacity-range"
                type="range"
                class="precision-slider"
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
            <span class="value-chip tabular">{opacityPct}%</span>
          </div>
        {/if}

        {#if supportsOpacity && supportsTint}
          <div class="tray-divider" aria-hidden="true"></div>
        {/if}

        {#if supportsTint}
          <div class="ctrl-row tint-row">
            <span class="ctrl-key">{store.l('Tint', 'اللون')}</span>

            <div class="tint-cluster">
              <button
                type="button"
                class="pill-chip"
                class:active={tintRgb === null}
                title={store.l('Automatic preset tint', 'اللون التلقائي للنمط')}
                onclick={() => onTintChange(null, true)}
              >
                <span class="auto-dot" aria-hidden="true"></span>
                <span>{store.l('Auto', 'تلقائي')}</span>
              </button>

              <div class="swatch-strip" role="group" aria-label={store.l('Tint colors', 'ألوان الصبغة')}>
                {#each TINT_SWATCHES as sw (sw.labelEn)}
                  <button
                    type="button"
                    class="swatch-dot"
                    class:selected={tintRgb === sw.rgb}
                    style:background={sw.hex}
                    title={store.l(sw.labelEn, sw.labelAr)}
                    aria-label={store.l(sw.labelEn, sw.labelAr)}
                    onclick={() => onTintChange(sw.rgb, true)}
                  ></button>
                {/each}
              </div>

              <div class="custom-wrap">
                <button
                  type="button"
                  class="pill-chip custom-chip-btn"
                  class:active={customTintSelected}
                  onclick={() => colorInputEl?.click()}
                >
                  <span class="custom-dot" style:background={colorPickerHex}></span>
                  <Pipette size={12} strokeWidth={1.9} />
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

            <span class="value-chip hex-chip mono">
              {tintRgb !== null ? rgbToHex(tintRgb).toUpperCase() : store.l('Auto', 'تلقائي')}
            </span>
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
      transform: scale(0.97) translateY(8px);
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
    padding: 20px;
  }

  .modal-scrim {
    position: absolute;
    inset: 0;
    background: rgba(5, 5, 8, 0.76);
    backdrop-filter: blur(10px);
    animation: modalFade 150ms ease both;
    cursor: default;
  }

  .modal-card {
    position: relative;
    z-index: 1;
    width: min(740px, 94vw);
    max-height: calc(100vh - var(--titlebar-h) - 36px);
    overflow-y: auto;
    border-radius: 16px;
    background: #121216;
    border: 1px solid rgba(255, 255, 255, 0.09);
    box-shadow:
      0 28px 64px rgba(0, 0, 0, 0.72),
      inset 0 1px 0 rgba(255, 255, 255, 0.05);
    padding: 16px 18px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    animation: modalPop 190ms var(--ease-spring) both;
  }

  .modal-card.kind-taskbar {
    width: min(780px, 94vw);
  }

  :root[data-theme='light'] .modal-card {
    background: #ffffff;
    border-color: rgba(15, 23, 42, 0.12);
    box-shadow: 0 24px 56px rgba(15, 23, 42, 0.22);
  }

  /* Compact Refined Modal Header */
  .modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .modal-title-group {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }

  .modal-title-group h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .kind-chip {
    padding: 2px 9px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  :root[data-theme='light'] .kind-chip {
    background: rgba(15, 23, 42, 0.05);
    border-color: rgba(15, 23, 42, 0.1);
  }

  .modal-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .head-action-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding-inline: 11px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  .head-action-btn:hover {
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .head-close-btn {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-pill);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  .head-close-btn:hover {
    background: var(--surface-interactive);
    color: var(--text-primary);
  }

  /* Live Desktop Wallpaper Stage (Generous Proportions, Zero Clutter) */
  .preview-stage {
    position: relative;
    width: 100%;
    border-radius: 12px;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06);
    isolation: isolate;
  }

  .preview-stage.stage-start {
    height: clamp(410px, 56vh, 500px);
  }

  .preview-stage.stage-taskbar {
    height: clamp(236px, 34vh, 304px);
  }

  .wp-bg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    z-index: 0;
  }

  .start-stage-anchor {
    position: absolute;
    inset: 0 0 36px 0;
    z-index: 2;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding: 16px 20px 10px;
  }

  /* Minimalist Obsidian Studio Controls Tray */
  .controls-tray {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 13px 16px;
    border-radius: 12px;
    background: #0a0a0e;
    border: 1px solid rgba(255, 255, 255, 0.075);
  }

  :root[data-theme='light'] .controls-tray {
    background: #f5f6f9;
    border-color: rgba(15, 23, 42, 0.09);
  }

  .tray-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.06);
  }

  :root[data-theme='light'] .tray-divider {
    background: rgba(15, 23, 42, 0.08);
  }

  .ctrl-row {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 30px;
  }

  .tint-row {
    flex-wrap: wrap;
    row-gap: 10px;
  }

  .ctrl-key {
    min-width: 62px;
    font-size: 13px;
    font-weight: 550;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  /* Slim Precision Slider */
  .slider-track-wrap {
    flex: 1;
    display: flex;
    align-items: center;
    min-width: 120px;
  }

  .precision-slider {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 3px;
    border-radius: var(--radius-pill);
    background: linear-gradient(
      to right,
      rgba(245, 245, 247, 0.88) 0%,
      rgba(245, 245, 247, 0.88) var(--pct, 50%),
      rgba(255, 255, 255, 0.14) var(--pct, 50%),
      rgba(255, 255, 255, 0.14) 100%
    );
    cursor: pointer;
  }

  :root[dir='rtl'] .precision-slider {
    background: linear-gradient(
      to left,
      rgba(245, 245, 247, 0.88) 0%,
      rgba(245, 245, 247, 0.88) var(--pct, 50%),
      rgba(255, 255, 255, 0.14) var(--pct, 50%),
      rgba(255, 255, 255, 0.14) 100%
    );
  }

  :root[data-theme='light'] .precision-slider {
    background: linear-gradient(
      to right,
      #0f172a 0%,
      #0f172a var(--pct, 50%),
      rgba(15, 23, 42, 0.16) var(--pct, 50%),
      rgba(15, 23, 42, 0.16) 100%
    );
  }

  .precision-slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #f5f5f7;
    border: 2px solid #121216;
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.28),
      0 2px 6px rgba(0, 0, 0, 0.55);
    transition: transform var(--dur-instant) var(--ease-press);
  }

  :root[data-theme='light'] .precision-slider::-webkit-slider-thumb {
    background: #ffffff;
    border-color: #0f172a;
    box-shadow: 0 1px 4px rgba(15, 23, 42, 0.26);
  }

  .precision-slider:hover::-webkit-slider-thumb {
    transform: scale(1.16);
  }

  .precision-slider:active::-webkit-slider-thumb {
    transform: scale(0.98);
  }

  .value-chip {
    min-width: 48px;
    text-align: center;
    padding: 3px 8px;
    border-radius: 6px;
    background: #16161b;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .hex-chip {
    min-width: 68px;
    color: var(--text-secondary);
    font-weight: 500;
    font-size: 11.5px;
    margin-inline-start: auto;
  }

  :root[data-theme='light'] .value-chip {
    background: #ffffff;
    border-color: rgba(15, 23, 42, 0.12);
  }

  /* Tactile Swatches & Compact Auto/Custom Pills */
  .tint-cluster {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    flex: 1;
    min-width: 0;
  }

  .swatch-strip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .swatch-dot {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.22);
    box-shadow: inset 0 1px 1px rgba(255, 255, 255, 0.24);
    transition:
      transform var(--dur-instant) var(--ease-press),
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  :root[data-theme='light'] .swatch-dot {
    border-color: rgba(15, 23, 42, 0.22);
  }

  .swatch-dot:hover {
    transform: scale(1.14);
    border-color: rgba(255, 255, 255, 0.65);
  }

  .swatch-dot.selected {
    transform: scale(1.12);
    border-color: #ffffff;
    box-shadow:
      0 0 0 2px #0a0a0e,
      0 0 0 3.5px rgba(245, 245, 247, 0.9);
  }

  :root[data-theme='light'] .swatch-dot.selected {
    border-color: #0f172a;
    box-shadow:
      0 0 0 2px #f5f6f9,
      0 0 0 3.5px #0f172a;
  }

  .pill-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding-inline: 10px;
    border-radius: var(--radius-pill);
    border: 1px solid rgba(255, 255, 255, 0.09);
    background: #16161b;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  :root[data-theme='light'] .pill-chip {
    background: #ffffff;
    border-color: rgba(15, 23, 42, 0.14);
  }

  .pill-chip:hover {
    background: #1e1e24;
    border-color: rgba(255, 255, 255, 0.18);
    color: var(--text-primary);
  }

  .pill-chip.active {
    background: #1e1e26;
    border-color: rgba(245, 245, 247, 0.55);
    color: var(--text-primary);
  }

  :root[data-theme='light'] .pill-chip.active {
    background: #eef2ff;
    border-color: #0f172a;
    color: #0f172a;
  }

  .auto-dot {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: conic-gradient(#38bdf8, #a855f7, #f43f5e, #38bdf8);
    border: 1px solid rgba(255, 255, 255, 0.25);
  }

  .custom-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .custom-dot {
    width: 11px;
    height: 11px;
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
