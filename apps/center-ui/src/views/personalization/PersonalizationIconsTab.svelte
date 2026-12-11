<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Settings2 from '@lucide/svelte/icons/settings-2';
  import InspectorDrawer from '../../components/ui/InspectorDrawer.svelte';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { DESKTOP_PREVIEW_ICONS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { DesktopIconStyleConfig, DesktopIconStylePreset } from '../../lib/types';

  interface IconPresetMeta {
    id: DesktopIconStylePreset;
    en: string;
    ar: string;
    descEn: string;
    descAr: string;
    backdrop: string;
    radiusCss: string;
    hasBacking: boolean;
    defaults: DesktopIconStyleConfig;
  }

  const PRESETS: IconPresetMeta[] = [
    {
      id: 'initial_setting',
      en: 'Initial Setting',
      ar: 'الإعداد الافتراضي',
      descEn: 'Original frameless Windows 11 desktop icons',
      descAr: 'أيقونات ويندوز 11 الأصلية بدون إطار',
      backdrop:
        'radial-gradient(circle at 18% 18%, rgba(56, 189, 248, 0.16), transparent 55%), radial-gradient(circle at 84% 82%, rgba(99, 102, 241, 0.18), transparent 55%), linear-gradient(145deg, #12151f 0%, #0b0d14 100%)',
      radiusCss: '0px',
      hasBacking: false,
      defaults: {
        preset: 'initial_setting',
        corner_curvature_pct: 45,
        backing_opacity_pct: 0,
        backing_tint_rgb: null,
        inner_icon_scale_pct: 100,
        subtle_border: false,
      },
    },
    {
      id: 'apple_style',
      en: 'Apple Style',
      ar: 'نمط Apple',
      descEn: 'Continuous super-ellipse squircle tiles (n ≈ 4.5)',
      descAr: 'إطارات سكويركل ناعمة مستوحاة من Apple',
      backdrop:
        'radial-gradient(circle at 22% 16%, rgba(96, 165, 250, 0.2), transparent 56%), radial-gradient(circle at 82% 84%, rgba(139, 92, 246, 0.18), transparent 56%), linear-gradient(145deg, #161b29 0%, #0d1018 100%)',
      radiusCss: '24%',
      hasBacking: true,
      defaults: {
        preset: 'apple_style',
        corner_curvature_pct: 62,
        backing_opacity_pct: 82,
        backing_tint_rgb: null,
        inner_icon_scale_pct: 74,
        subtle_border: true,
      },
    },
    {
      id: 'samsung_style',
      en: 'Samsung Style',
      ar: 'نمط Samsung',
      descEn: 'One UI soft rounded squircle contour (n ≈ 3.2)',
      descAr: 'منحنى One UI الدائري الناعم من Samsung',
      backdrop:
        'radial-gradient(circle at 20% 20%, rgba(45, 212, 191, 0.16), transparent 54%), radial-gradient(circle at 82% 78%, rgba(99, 102, 241, 0.2), transparent 56%), linear-gradient(145deg, #141c24 0%, #0d1018 100%)',
      radiusCss: '34%',
      hasBacking: true,
      defaults: {
        preset: 'samsung_style',
        corner_curvature_pct: 44,
        backing_opacity_pct: 84,
        backing_tint_rgb: null,
        inner_icon_scale_pct: 72,
        subtle_border: true,
      },
    },
    {
      id: 'circular_style',
      en: 'Circular Style',
      ar: 'النمط الدائري',
      descEn: 'Clean uniform circular Direct2D badges (n = 2.0)',
      descAr: 'شارات دائرية متناسقة عالية الدقة',
      backdrop:
        'radial-gradient(circle at 22% 20%, rgba(52, 211, 153, 0.15), transparent 54%), radial-gradient(circle at 80% 80%, rgba(59, 130, 246, 0.18), transparent 56%), linear-gradient(145deg, #131c20 0%, #0c1016 100%)',
      radiusCss: '50%',
      hasBacking: true,
      defaults: {
        preset: 'circular_style',
        corner_curvature_pct: 0,
        backing_opacity_pct: 80,
        backing_tint_rgb: null,
        inner_icon_scale_pct: 68,
        subtle_border: true,
      },
    },
  ];

  const TINT_OPTIONS: Array<{ rgb: number | null; label: string; color: string }> = [
    { rgb: null, label: 'Adaptive', color: 'conic-gradient(#38bdf8, #a78bfa, #f43f5e, #38bdf8)' },
    { rgb: 0x1e2330, label: 'Obsidian', color: '#1e2330' },
    { rgb: 0xf8fafc, label: 'Porcelain', color: '#f8fafc' },
    { rgb: 0x1d4ed8, label: 'Cobalt', color: '#1d4ed8' },
    { rgb: 0x0f766e, label: 'Emerald', color: '#0f766e' },
    { rgb: 0x7c3aed, label: 'Violet', color: '#7c3aed' },
  ];

  let gearOpen = $state(false);
  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let styleCfg = $derived<DesktopIconStyleConfig>(
    pers?.desktop_icon_style ?? PRESETS[0].defaults,
  );
  let osIconSize = $derived(pers?.desktop_icon_size_px ?? 48);
  let gridSpacing = $derived(pers?.desktop_icon_spacing_px ?? 75);

  interface PreviewTileStyle {
    radius: string;
    bg: string;
    border: string;
    shadow: string;
    imgPx: number;
    platePx: number;
    gapX: number;
  }

  function resolveTileStyle(preset: IconPresetMeta, isActive: boolean): PreviewTileStyle {
    const cfg = isActive ? styleCfg : preset.defaults;
    const sizeScale = isActive ? (osIconSize <= 32 ? 0.88 : osIconSize >= 96 ? 1.12 : 1) : 1;
    const platePx = Math.round(40 * sizeScale);
    const gapX = isActive ? Math.round(8 + ((gridSpacing - 48) / 102) * 10) : 10;

    if (!preset.hasBacking) {
      return {
        radius: '0px',
        bg: 'transparent',
        border: '1px solid transparent',
        shadow: 'none',
        imgPx: Math.round(32 * sizeScale),
        platePx,
        gapX,
      };
    }

    const radius =
      preset.id === 'circular_style'
        ? '50%'
        : isActive
          ? `${Math.round(50 - (cfg.corner_curvature_pct / 100) * 34)}%`
          : preset.radiusCss;

    const op = Math.max(0, Math.min(1, cfg.backing_opacity_pct / 100));
    let r = 255;
    let g = 255;
    let b = 255;
    let baseAlpha = op * 0.17;
    if (cfg.backing_tint_rgb !== null) {
      r = (cfg.backing_tint_rgb >> 16) & 0xff;
      g = (cfg.backing_tint_rgb >> 8) & 0xff;
      b = cfg.backing_tint_rgb & 0xff;
      baseAlpha = Math.max(0.14, op * 0.72);
    }
    const isLightPlate = cfg.backing_tint_rgb !== null && (0.2126 * r + 0.7152 * g + 0.0722 * b) > 160;
    const borderColor = cfg.subtle_border
      ? isLightPlate
        ? 'rgba(15, 23, 42, 0.18)'
        : 'rgba(255, 255, 255, 0.2)'
      : 'transparent';

    const imgScale = Math.max(0.5, Math.min(1, cfg.inner_icon_scale_pct / 100));
    return {
      radius,
      bg: `rgba(${r}, ${g}, ${b}, ${baseAlpha.toFixed(2)})`,
      border: `1px solid ${borderColor}`,
      shadow: op > 0.05 ? '0 6px 14px rgba(0, 0, 0, 0.34), inset 0 1px 0 rgba(255, 255, 255, 0.14)' : 'none',
      imgPx: Math.round(platePx * imgScale),
      platePx,
      gapX,
    };
  }

  async function selectPreset(meta: IconPresetMeta) {
    await store.updatePersonalization(
      (p) => {
        p.desktop_icon_style = { ...meta.defaults };
      },
      store.l(`Desktop icons set to ${meta.en}`, `تم تطبيق ${meta.ar}`),
    );
  }

  async function openGearFor(meta: IconPresetMeta, ev: MouseEvent) {
    ev.stopPropagation();
    if (styleCfg.preset !== meta.id) {
      await selectPreset(meta);
    }
    gearOpen = true;
  }
</script>

<section class="icons-grid" aria-label={store.l('Desktop Icons presets', 'أنماط أيقونات سطح المكتب')}>
  {#each PRESETS as preset (preset.id)}
    {@const isActive = styleCfg.preset === preset.id}
    {@const tile = resolveTileStyle(preset, isActive)}
    <div
      class="icon-card"
      class:active={isActive}
      role="button"
      tabindex="0"
      aria-pressed={isActive}
      onclick={() => selectPreset(preset)}
      onkeydown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          void selectPreset(preset);
        }
      }}
    >
      <div class="icon-stage" style:background={preset.backdrop}>
        <button
          type="button"
          class="gear-btn"
          title={store.l('Customize style', 'تخصيص النمط')}
          aria-label={store.l('Customize style', 'تخصيص النمط')}
          onclick={(e) => openGearFor(preset, e)}
        >
          <Settings2 size={14} strokeWidth={1.7} />
        </button>

        <!-- Authentic 4x2 Windows 11 Desktop Icon Showcase Grid -->
        <div class="mini-grid" style:column-gap={`${tile.gapX}px`}>
          {#each DESKTOP_PREVIEW_ICONS as app (app.id)}
            <div class="mini-cell">
              <div
                class="mini-plate"
                class:framed={preset.hasBacking}
                style:width={`${tile.platePx}px`}
                style:height={`${tile.platePx}px`}
                style:border-radius={tile.radius}
                style:background={tile.bg}
                style:border={tile.border}
                style:box-shadow={tile.shadow}
              >
                <img
                  class="mini-icon-img"
                  src={app.src}
                  alt={store.l(app.labelEn, app.labelAr)}
                  width={tile.imgPx}
                  height={tile.imgPx}
                  style:width={`${tile.imgPx}px`}
                  style:height={`${tile.imgPx}px`}
                  decoding="async"
                  draggable="false"
                />
              </div>
              <span class="mini-name">{store.l(app.labelEn, app.labelAr)}</span>
            </div>
          {/each}
        </div>
      </div>

      <div class="card-foot">
        <div class="foot-row">
          <strong>{store.l(preset.en, preset.ar)}</strong>
          {#if isActive}
            <span class="active-badge">
              <Check size={10.5} strokeWidth={2.5} />
              <span>{store.l('Active', 'نشط')}</span>
            </span>
          {/if}
        </div>
        <span class="card-desc" title={store.l(preset.descEn, preset.descAr)}>
          {store.l(preset.descEn, preset.descAr)}
        </span>
      </div>
    </div>
  {/each}
</section>

<InspectorDrawer
  open={gearOpen}
  title={store.l('Desktop Icon Frame Settings', 'إعدادات إطار أيقونات سطح المكتب')}
  onclose={() => (gearOpen = false)}
>
  <div class="drawer-stack">
    <div class="field">
      <div class="field-top">
        <span>{store.l('Corner Curvature', 'انحناء الزوايا')}</span>
        <strong class="readout tabular">{styleCfg.corner_curvature_pct}%</strong>
      </div>
      <input
        type="range"
        class="field-range"
        min="0"
        max="100"
        value={styleCfg.corner_curvature_pct}
        style:--pct={`${styleCfg.corner_curvature_pct}%`}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.desktop_icon_style.corner_curvature_pct = v;
            },
            undefined,
            { debounceMs: 70 },
          );
        }}
      />
    </div>

    <div class="field">
      <div class="field-top">
        <span>{store.l('Backing Opacity', 'شفافية الخلفية')}</span>
        <strong class="readout tabular">{styleCfg.backing_opacity_pct}%</strong>
      </div>
      <input
        type="range"
        class="field-range"
        min="0"
        max="100"
        value={styleCfg.backing_opacity_pct}
        style:--pct={`${styleCfg.backing_opacity_pct}%`}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.desktop_icon_style.backing_opacity_pct = v;
            },
            undefined,
            { debounceMs: 70 },
          );
        }}
      />
    </div>

    <div class="field">
      <div class="field-top">
        <span>{store.l('Inner Icon Scale', 'حجم الأيقونة الداخلية')}</span>
        <strong class="readout tabular">{styleCfg.inner_icon_scale_pct}%</strong>
      </div>
      <input
        type="range"
        class="field-range"
        min="50"
        max="100"
        value={styleCfg.inner_icon_scale_pct}
        style:--pct={`${((styleCfg.inner_icon_scale_pct - 50) / 50) * 100}%`}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.desktop_icon_style.inner_icon_scale_pct = v;
            },
            undefined,
            { debounceMs: 70 },
          );
        }}
      />
    </div>

    <div class="field">
      <div class="field-top">
        <span>{store.l('Backing Tint', 'لون الخلفية')}</span>
      </div>
      <div class="tint-row">
        {#each TINT_OPTIONS as sw (sw.label)}
          <button
            type="button"
            class="tint-dot"
            class:selected={styleCfg.backing_tint_rgb === sw.rgb}
            style:background={sw.color}
            title={sw.label}
            aria-label={sw.label}
            onclick={() =>
              store.updatePersonalization((p) => {
                p.desktop_icon_style.backing_tint_rgb = sw.rgb;
              })}
          ></button>
        {/each}
      </div>
    </div>

    <Toggle
      compact={true}
      checked={styleCfg.subtle_border}
      label={store.l('Subtle Rim Border', 'حدود خارجية ناعمة')}
      onchange={(checked) =>
        store.updatePersonalization((p) => {
          p.desktop_icon_style.subtle_border = checked;
        })}
    />

    <hr class="sep" />

    <div class="field">
      <span class="field-top">{store.l('OS Icon Size', 'حجم أيقونات النظام')}</span>
      <SegmentedControl
        options={[
          { value: '32', label: store.l('Small', 'صغير') },
          { value: '48', label: store.l('Medium', 'متوسط') },
          { value: '96', label: store.l('Large', 'كبير') },
        ]}
        value={String(osIconSize)}
        ariaLabel={store.l('OS Icon Size', 'حجم أيقونات النظام')}
        onchange={(v) =>
          store.updatePersonalization((p) => {
            p.desktop_icon_size_px = Number(v);
          })}
      />
    </div>

    <div class="field">
      <div class="field-top">
        <span>{store.l('Grid Spacing', 'تباعد الشبكة')}</span>
        <strong class="readout tabular">{gridSpacing} px</strong>
      </div>
      <input
        type="range"
        class="field-range"
        min="48"
        max="150"
        value={gridSpacing}
        style:--pct={`${((gridSpacing - 48) / 102) * 100}%`}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.desktop_icon_spacing_px = v;
            },
            undefined,
            { debounceMs: 70 },
          );
        }}
      />
    </div>
  </div>
</InspectorDrawer>

<style>
  .icons-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(290px, 1fr));
    gap: 14px;
  }

  .icon-card {
    display: flex;
    flex-direction: column;
    cursor: pointer;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-card);
    transition:
      transform var(--dur-fast) var(--ease-press),
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .icon-card:hover {
    transform: translateY(-2px);
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-card-hover);
  }

  .icon-card.active {
    background: var(--surface-interactive);
    border-color: var(--accent-bright);
    box-shadow:
      0 0 0 1px var(--accent-bright),
      var(--shadow-card);
  }

  .icon-stage {
    position: relative;
    aspect-ratio: 16 / 10;
    padding: 20px 16px 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-bottom: 1px solid var(--hairline-subtle);
    overflow: hidden;
  }

  .gear-btn {
    position: absolute;
    top: 10px;
    inset-inline-end: 10px;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(20, 20, 26, 0.56);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: rgba(245, 245, 247, 0.88);
    backdrop-filter: blur(10px);
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-press);
  }

  .gear-btn:hover {
    background: rgba(34, 34, 42, 0.82);
    border-color: rgba(255, 255, 255, 0.28);
    transform: rotate(22deg);
  }

  .mini-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    row-gap: 14px;
    width: 100%;
    max-width: 320px;
    justify-items: center;
    transition: transform 280ms var(--ease-smooth);
  }

  .icon-card:hover .mini-grid {
    transform: scale(1.02);
  }

  .mini-cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .mini-plate {
    display: flex;
    align-items: center;
    justify-content: center;
    backdrop-filter: blur(10px);
    transition:
      border-radius var(--dur-fast) ease,
      background var(--dur-fast) ease,
      width var(--dur-fast) ease,
      height var(--dur-fast) ease;
  }

  .mini-icon-img {
    display: block;
    object-fit: contain;
    filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.36));
    transition:
      width var(--dur-fast) ease,
      height var(--dur-fast) ease;
  }

  .mini-plate.framed .mini-icon-img {
    filter: drop-shadow(0 1px 2px rgba(0, 0, 0, 0.24));
  }

  .mini-name {
    font-size: 10px;
    font-weight: 500;
    color: rgba(245, 245, 247, 0.84);
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.65);
    line-height: 1.2;
    max-width: 64px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-foot {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 9px 12px 10px;
    min-width: 0;
  }

  .foot-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .card-foot strong {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .active-badge {
    display: inline-flex;
    align-items: center;
    gap: 3.5px;
    padding: 1.5px 8px;
    border-radius: var(--radius-pill);
    background: var(--status-live-soft);
    border: 1px solid var(--status-live-border);
    color: var(--status-live);
    font-size: 10.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .card-desc {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.38;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .drawer-stack {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 9px;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .field-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-weight: 500;
  }

  .readout {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
  }

  .tint-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .tint-dot {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.24);
    transition:
      transform var(--dur-instant) var(--ease-press),
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  :root[data-theme='light'] .tint-dot {
    border-color: rgba(15, 23, 42, 0.24);
  }

  .tint-dot:hover {
    transform: scale(1.1);
  }

  .tint-dot.selected {
    transform: scale(1.12);
    border-color: var(--text-primary);
    box-shadow: 0 0 0 2px var(--bg-canvas), 0 0 0 3.5px var(--accent-bright);
  }

  .sep {
    border: 0;
    border-top: 1px solid var(--hairline);
    margin: 2px 0;
  }
</style>
