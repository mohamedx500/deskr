<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Settings2 from '@lucide/svelte/icons/settings-2';
  import InspectorDrawer from '../../components/ui/InspectorDrawer.svelte';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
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

  const ICON_GLYPHS = [
    '#38bdf8', '#f43f5e', '#fbbf24', '#34d399', '#a78bfa',
    '#60a5fa', '#fb923c', '#2dd4bf', '#e879f9', '#4ade80',
    '#facc15', '#818cf8', '#f87171', '#22d3ee', '#c084fc',
  ];

  const PRESETS: IconPresetMeta[] = [
    {
      id: 'initial_setting',
      en: 'Initial Setting',
      ar: 'الإعداد الافتراضي',
      descEn: 'Original frameless Windows shell icons',
      descAr: 'أيقونات ويندوز الأصلية بدون إطار',
      backdrop: 'linear-gradient(135deg, #1b2230 0%, #10151f 100%)',
      radiusCss: '0px',
      hasBacking: false,
      defaults: { preset: 'initial_setting', corner_curvature_pct: 45, backing_opacity_pct: 0, backing_tint_rgb: null, inner_icon_scale_pct: 100, subtle_border: false },
    },
    {
      id: 'apple_style',
      en: 'Apple Style',
      ar: 'نمط Apple',
      descEn: 'Continuous super-ellipse squircle tiles (n ≈ 4.5)',
      descAr: 'إطارات سكويركل ناعمة مستوحاة من Apple',
      backdrop: 'linear-gradient(135deg, #27344d 0%, #161d2e 55%, #1d2638 100%)',
      radiusCss: '24%',
      hasBacking: true,
      defaults: { preset: 'apple_style', corner_curvature_pct: 62, backing_opacity_pct: 82, backing_tint_rgb: null, inner_icon_scale_pct: 74, subtle_border: true },
    },
    {
      id: 'samsung_style',
      en: 'Samsung Style',
      ar: 'نمط Samsung',
      descEn: 'One UI soft rounded squircle contour (n ≈ 3.2)',
      descAr: 'منحنى One UI الدائري الناعم من Samsung',
      backdrop: 'linear-gradient(135deg, #1e2d3b 0%, #151b26 55%, #232038 100%)',
      radiusCss: '34%',
      hasBacking: true,
      defaults: { preset: 'samsung_style', corner_curvature_pct: 44, backing_opacity_pct: 84, backing_tint_rgb: null, inner_icon_scale_pct: 72, subtle_border: true },
    },
    {
      id: 'circular_style',
      en: 'Circular Style',
      ar: 'النمط الدائري',
      descEn: 'Clean uniform circular Direct2D badges (n = 2.0)',
      descAr: 'شارات دائرية متناسقة عالية الدقة',
      backdrop: 'linear-gradient(135deg, #1d2c2e 0%, #121820 55%, #1a2433 100%)',
      radiusCss: '50%',
      hasBacking: true,
      defaults: { preset: 'circular_style', corner_curvature_pct: 0, backing_opacity_pct: 80, backing_tint_rgb: null, inner_icon_scale_pct: 68, subtle_border: true },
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

<section class="icons-grid">
  {#each PRESETS as preset (preset.id)}
    {@const isActive = styleCfg.preset === preset.id}
    <div
      class="icon-card"
      class:active={isActive}
      role="button"
      tabindex="0"
      onclick={() => selectPreset(preset)}
      onkeydown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          void selectPreset(preset);
        }
      }}
    >
      <div class="icon-stage" style:background={preset.backdrop}>
        {#if isActive}
          <span class="active-badge">
            <Check size={11} strokeWidth={2.5} />
            <span>{store.l('Active', 'نشط')}</span>
          </span>
        {/if}

        <button
          type="button"
          class="gear-btn"
          title={store.l('Customize style', 'تخصيص النمط')}
          aria-label={store.l('Customize style', 'تخصيص النمط')}
          onclick={(e) => openGearFor(preset, e)}
        >
          <Settings2 size={14} strokeWidth={1.7} />
        </button>

        <!-- Realistic 5x3 Desktop Icon Preview Grid -->
        <div class="mini-grid">
          {#each ICON_GLYPHS as glyph, idx (idx)}
            <div class="mini-cell">
              <div
                class="mini-plate"
                class:framed={preset.hasBacking}
                style:border-radius={preset.radiusCss}
              >
                <span class="mini-glyph" style:background={glyph}></span>
              </div>
              <span class="mini-lbl"></span>
            </div>
          {/each}
        </div>
      </div>

      <div class="card-foot">
        <strong>{store.l(preset.en, preset.ar)}</strong>
        <span>{store.l(preset.descEn, preset.descAr)}</span>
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
        <strong class="tabular">{styleCfg.corner_curvature_pct}%</strong>
      </div>
      <input
        type="range"
        min="0"
        max="100"
        value={styleCfg.corner_curvature_pct}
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
        <strong class="tabular">{styleCfg.backing_opacity_pct}%</strong>
      </div>
      <input
        type="range"
        min="0"
        max="100"
        value={styleCfg.backing_opacity_pct}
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
        <strong class="tabular">{styleCfg.inner_icon_scale_pct}%</strong>
      </div>
      <input
        type="range"
        min="50"
        max="100"
        value={styleCfg.inner_icon_scale_pct}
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
        value={String(pers?.desktop_icon_size_px ?? 48)}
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
        <strong class="tabular">{pers?.desktop_icon_spacing_px ?? 75} px</strong>
      </div>
      <input
        type="range"
        min="48"
        max="150"
        value={pers?.desktop_icon_spacing_px ?? 75}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization((p) => {
            p.desktop_icon_spacing_px = v;
          });
        }}
      />
    </div>
  </div>
</InspectorDrawer>

<style>
  .icons-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 16px;
  }

  .icon-card {
    display: flex;
    flex-direction: column;
    gap: 9px;
    cursor: pointer;
    border-radius: var(--radius-lg);
    transition: transform var(--dur-fast) var(--ease-press);
  }

  .icon-card:hover {
    transform: translateY(-2px);
  }

  .icon-stage {
    position: relative;
    aspect-ratio: 16 / 10;
    border-radius: var(--radius-lg);
    padding: 36px 26px 20px;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .icon-card.active .icon-stage {
    box-shadow: 0 0 0 2px var(--accent-bright);
  }

  .active-badge {
    position: absolute;
    top: 10px;
    inset-inline-start: 10px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: var(--radius-pill);
    background: rgba(16, 185, 129, 0.92);
    color: #fff;
    font-size: 11px;
    font-weight: 600;
  }

  .gear-btn {
    position: absolute;
    top: 10px;
    inset-inline-end: 10px;
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(255, 255, 255, 0.12);
    color: #fff;
    backdrop-filter: blur(8px);
    transition: background var(--dur-fast) ease, transform var(--dur-instant) ease;
  }

  .gear-btn:hover {
    background: rgba(255, 255, 255, 0.24);
    transform: rotate(22deg);
  }

  .mini-grid {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 12px 16px;
    width: 100%;
    max-width: 290px;
  }

  .mini-cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
  }

  .mini-plate {
    width: 34px;
    height: 34px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-plate.framed {
    background: rgba(255, 255, 255, 0.14);
    border: 1px solid rgba(255, 255, 255, 0.24);
    box-shadow: 0 4px 10px rgba(0, 0, 0, 0.28);
  }

  .mini-glyph {
    width: 20px;
    height: 20px;
    border-radius: 5px;
  }

  .mini-plate.framed .mini-glyph {
    width: 16px;
    height: 16px;
    border-radius: 4px;
  }

  .mini-lbl {
    width: 22px;
    height: 3px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.34);
  }

  .card-foot {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
  }

  .card-foot strong {
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .card-foot span {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .drawer-stack {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .field-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .field input[type='range'] {
    width: 100%;
    accent-color: var(--accent-bright);
  }

  .tint-row {
    display: flex;
    gap: 8px;
  }

  .tint-dot {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.3);
  }

  .tint-dot.selected {
    box-shadow: 0 0 0 2px var(--accent-bright);
  }

  .sep {
    border: 0;
    border-top: 1px solid var(--border-subtle);
    margin: 4px 0;
  }
</style>
