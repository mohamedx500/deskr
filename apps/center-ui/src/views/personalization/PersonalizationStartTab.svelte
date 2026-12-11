<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { START_MENU_PREVIEWS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, StartMenuStylePreset } from '../../lib/types';
  import FluentPreviewDefs from './FluentPreviewDefs.svelte';
  import FluentPreviewIcon, { START_PINNED_ICONS } from './FluentPreviewIcon.svelte';

  interface StartVisualSpec {
    id: StartMenuStylePreset;
    en: string;
    ar: string;
    descEn: string;
    descAr: string;
    bg: string;
    border: string;
    accent: string;
    supportsCustomOpacity?: boolean;
    supportsCustomTint?: boolean;
  }

  const VISUAL_SPECS: StartVisualSpec[] = [
    {
      id: 'initial_setting',
      en: 'Initial Setting',
      ar: 'الإعداد الافتراضي',
      descEn: 'Native Windows 11 Start Menu untouched',
      descAr: 'قائمة ابدأ الأصلية في ويندوز 11 بدون تغيير',
      bg: 'rgba(26,30,40,0.92)',
      border: 'rgba(255,255,255,0.14)',
      accent: '#38bdf8',
      supportsCustomOpacity: false,
      supportsCustomTint: false,
    },
    {
      id: 'translucent',
      en: 'Translucent',
      ar: 'شفاف زجاجي',
      descEn: 'Airy frosted HostBackdrop glass Start Menu with luminous hairline border',
      descAr: 'قائمة ابدأ زجاجية شفافة بحواف مستديرة ناعمة',
      bg: 'rgba(18,24,34,0.56)',
      border: 'rgba(255,255,255,0.28)',
      accent: '#38bdf8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'liquid_glass',
      en: 'Liquid Glass',
      ar: 'زجاج سائل',
      descEn: 'Optical stained glass with Fresnel specular rim, soft caustic sheen, and 22px curves',
      descAr: 'زجاج سائل بصري بحواف لامعة وانعكاس ضوئي ناعم واستدارة عميقة',
      bg: 'linear-gradient(135deg, rgba(255,255,255,0.22) 0%, rgba(160,214,255,0.10) 45%, rgba(20,30,48,0.44) 100%)',
      border: 'rgba(220,242,255,0.68)',
      accent: '#7dd3fc',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'side_by_side',
      en: 'Side by Side',
      ar: 'جنباً إلى جنب',
      descEn: 'Dual-column Start Menu placing Pinned & Recommended on the left and All Apps on the right',
      descAr: 'تخطيط بعمودين يضع المثبتة يساراً وكل التطبيقات يميناً',
      bg: 'rgba(22,27,38,0.86)',
      border: 'rgba(255,255,255,0.2)',
      accent: '#38bdf8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'side_by_side_reversal',
      en: 'Side by Side Reversal',
      ar: 'جنباً إلى جنب معكوس',
      descEn: 'Mirrored dual-column Start Menu with All Apps on the left and Pinned apps on the right',
      descAr: 'تخطيط معكوس بعمودين يضع التطبيقات يساراً والمثبتة يميناً',
      bg: 'rgba(22,27,38,0.86)',
      border: 'rgba(255,255,255,0.2)',
      accent: '#60a5fa',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'side_by_side_minimal',
      en: 'Side by Side Minimal',
      ar: 'جنباً إلى جنب مبسّط',
      descEn: 'Clean distraction-free split with slim All Apps list on the left and Pinned grid on the right',
      descAr: 'تخطيط مقسّم نقي بقائمة تطبيقات نحيفة يساراً والمثبتة يميناً بدون المقترحات',
      bg: 'rgba(20,25,34,0.74)',
      border: 'rgba(255,255,255,0.22)',
      accent: '#94a3b8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'no_recommended',
      en: 'No Recommended Section',
      ar: 'بدون قسم المقترحات',
      descEn: 'Cleanly hides the Recommended suggestions block while honoring tint and opacity',
      descAr: 'يُخفي قسم المقترحات بالكامل من قائمة ابدأ مع دعم اللون والشفافية',
      bg: 'rgba(24,28,38,0.88)',
      border: 'rgba(255,255,255,0.18)',
      accent: '#60a5fa',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'university_menu',
      en: 'University Menu',
      ar: 'القائمة الجامعية',
      descEn: 'Compact structured Start card with crisp 8px corners, 6-column Pinned grid, and clean search',
      descAr: 'بطاقة ابدأ مدمجة ومنظمة بحواف حادة 8px وشبكة 6 أعمدة واضحة',
      bg: 'rgba(28,34,46,0.9)',
      border: 'rgba(255,255,255,0.24)',
      accent: '#93c5fd',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'down_aero',
      en: 'Down Aero',
      ar: 'أيرو زجاجي',
      descEn: 'Compact luminous Aero blue glass card with bright specular bevel and circular power orb',
      descAr: 'واجهة أيرو زجاجية لامعة ومدمجة بإطار مضيء وزر طاقة دائري',
      bg: 'linear-gradient(180deg, rgba(84,158,224,0.68) 0%, rgba(28,76,126,0.78) 48%, rgba(16,42,74,0.88) 100%)',
      border: 'rgba(196,232,255,0.72)',
      accent: '#7dd3fc',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'everblush',
      en: 'Everblush',
      ar: 'إيفر بلاش',
      descEn: 'Deep charcoal Everblush (#141B1E) with mint-to-sky gradient rim and dark pill search',
      descAr: 'ألوان Everblush الداكنة (#141B1E) مع إطار نعناعي سماوي متدرج',
      bg: '#141b1e',
      border: 'rgba(140,207,126,0.6)',
      accent: '#8ccf7e',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'fluent2_inspired',
      en: 'Fluent 2 Inspired',
      ar: 'مستوحى من Fluent 2',
      descEn: 'High-luminosity WinUI acrylic surface with accent gradient rim and full-pill search',
      descAr: 'أكريليك Fluent 2 حديث بإطار متدرج بلون التمييز وشريط بحث كبسولي',
      bg: 'rgba(26,31,42,0.9)',
      border: 'rgba(56,189,248,0.54)',
      accent: '#38bdf8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'minimal_compact',
      en: 'Minimal / Compact',
      ar: 'مضغوط وبسيط',
      descEn: 'Streamlined compact Start Menu hiding Recommended and companion toggle',
      descAr: 'قائمة ابدأ مدمجة وأنيقة بدون المقترحات أو اللوح الجانبي',
      bg: 'rgba(18,22,32,0.82)',
      border: 'rgba(255,255,255,0.2)',
      accent: '#94a3b8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
    {
      id: 'clean_pinned_focus',
      en: 'Clean Pinned Focus',
      ar: 'تركيز التطبيقات المثبتة',
      descEn: 'Distraction-free launcher showing only Pinned apps and search without All Apps clutter',
      descAr: 'مظهر نقي يعرض التطبيقات المثبتة والبحث فقط دون تشتيت',
      bg: 'rgba(20,24,34,0.86)',
      border: 'rgba(255,255,255,0.22)',
      accent: '#38bdf8',
      supportsCustomOpacity: true,
      supportsCustomTint: true,
    },
  ];

  const SPEC_MAP = new Map<string, StartVisualSpec>(VISUAL_SPECS.map((s) => [s.id, s]));

  const TINT_SWATCHES: Array<{ rgb: number | null; label: string; color: string }> = [
    { rgb: null, label: 'Auto', color: 'conic-gradient(#38bdf8, #a855f7, #f43f5e, #38bdf8)' },
    { rgb: 0x0f172a, label: 'Slate', color: '#0f172a' },
    { rgb: 0x1d4ed8, label: 'Cobalt', color: '#1d4ed8' },
    { rgb: 0x0f766e, label: 'Teal', color: '#0f766e' },
    { rgb: 0x7c3aed, label: 'Violet', color: '#7c3aed' },
    { rgb: 0xbe123c, label: 'Crimson', color: '#be123c' },
    { rgb: 0xe2e8f0, label: 'Ice', color: '#e2e8f0' },
  ];

  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let xaml = $derived(store.data?.diagnostics?.xaml_styler ?? null);
  let osBuildNum = $derived(xaml?.os_build_number || store.data?.os_build_number || 0);
  let safeDisabled = $derived(Boolean(pers?.xaml_styler_safe_disabled || xaml?.safe_disabled));
  let disableReason = $derived(xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null);
  let configuredPreset = $derived<StartMenuStylePreset>(pers?.start_menu_style ?? 'initial_setting');
  let xamlPresetMismatch = $derived(
    Boolean(
      store.connected &&
        !store.configSyncing &&
        !safeDisabled &&
        xaml &&
        xaml.warnings.length > 0 &&
        configuredPreset !== 'initial_setting' &&
        xaml.active_start_preset !== configuredPreset,
    ),
  );
  let activePreset = $derived.by<StartMenuStylePreset>(() => {
    if (safeDisabled) return 'initial_setting';
    if (xamlPresetMismatch && xaml && SPEC_MAP.has(xaml.active_start_preset)) {
      return xaml.active_start_preset as StartMenuStylePreset;
    }
    return configuredPreset;
  });
  let opacityPct = $derived(pers?.start_menu_opacity_pct ?? 82);
  let tintRgb = $derived<number | null>(pers?.start_menu_tint_rgb ?? null);
  let folderMorph = $derived(pers?.start_menu_folder_morph ?? true);

  let presets = $derived.by(() => {
    const catalog: ShellPresetMetaDto[] = store.data?.start_menu_presets ?? [];
    if (catalog.length > 0) {
      return catalog
        .map((entry): StartVisualSpec | null => {
          const spec = SPEC_MAP.get(entry.id);
          if (!spec) return null;
          return {
            ...spec,
            en: entry.name_en || spec.en,
            ar: entry.name_ar || spec.ar,
            descEn: entry.desc_en || spec.descEn,
            descAr: entry.desc_ar || spec.descAr,
            supportsCustomOpacity: entry.supports_custom_opacity,
            supportsCustomTint: entry.supports_custom_tint,
          };
        })
        .filter((x): x is StartVisualSpec => x !== null);
    }
    return VISUAL_SPECS;
  });

  let activePresetSpec = $derived(presets.find((p) => p.id === activePreset) ?? null);
  let opacitySupported = $derived(
    activePresetSpec?.supportsCustomOpacity ?? activePreset !== 'initial_setting',
  );
  let tintSupported = $derived(
    activePresetSpec?.supportsCustomTint ?? activePreset !== 'initial_setting',
  );

  let previewBackdrop = $derived.by(() => {
    const activeWp = store.data?.config.wallpaper.default_image;
    const match = (store.data?.catalogs.wallpapers ?? []).find((w) => w.path === activeWp);
    return match?.thumb_url ?? store.data?.catalogs.wallpapers?.[0]?.thumb_url ?? null;
  });

  function hexCss(rgb: number): string {
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  async function selectPreset(preset: StartVisualSpec) {
    if (safeDisabled && preset.id !== 'initial_setting') {
      store.notify(
        store.l(
          'XAML Styler is safe-disabled. Click Re-enable XAML Styler first.',
          'منسّق XAML متوقف مؤقتاً لحماية النظام. اضغط إعادة التفعيل أولاً.',
        ),
      );
      return;
    }
    await store.updatePersonalization(
      (p) => {
        p.start_menu_style = preset.id;
      },
      store.l(`Start Menu preset set to ${preset.en}`, `تم تطبيق نمط قائمة ابدأ: ${preset.ar}`),
      { refreshAfterMs: 300 },
    );
  }

  async function reenableXamlStyler() {
    if (store.connected) {
      await store.runIpc(
        'ReenableXamlStyler',
        store.l('Re-enabled Windows 11 XAML Styler', 'تمت إعادة تفعيل منسّق واجهة ويندوز 11'),
      );
    } else {
      await store.updateConfig((c) => {
        c.themes.personalization.xaml_styler_safe_disabled = false;
        c.themes.personalization.xaml_styler_disable_reason = null;
      });
    }
  }
</script>

{#if safeDisabled}
  <section class="kill-banner">
    <div class="kill-left">
      <AlertTriangle size={16} strokeWidth={1.9} />
      <div>
        <strong>{store.l('XAML Styler Safe-Disabled', 'تم إيقاف منسّق XAML تلقائياً للحماية')}</strong>
        <p>
          {disableReason ??
            store.l(
              'Deskr paused Taskbar & Start Menu XAML styling after repeated shell restarts within 30 seconds.',
              'أوقف Deskr تنسيق شريط المهام وقائمة ابدأ مؤقتاً بعد رصد إعادة تشغيل متكررة خلال 30 ثانية.',
            )}
        </p>
      </div>
    </div>
    <button type="button" class="btn btn-cta btn-sm" onclick={reenableXamlStyler}>
      <RotateCcw size={12.5} strokeWidth={1.8} />
      <span>{store.l('Re-enable XAML Styler', 'إعادة التفعيل')}</span>
    </button>
  </section>
{:else if xamlPresetMismatch}
  <section class="kill-banner">
    <div class="kill-left">
      <AlertTriangle size={16} strokeWidth={1.9} />
      <div>
        <strong>{store.l('Start Menu Preset Sync Pending', 'جاري مزامنة نمط قائمة ابدأ')}</strong>
        <p>
          {xaml?.warnings[0] ??
            store.l(
              'Open the Windows Start Menu once or wait a moment for StartMenuExperienceHost to accept the selected preset.',
              'افتح قائمة ابدأ مرة واحدة أو انتظر لحظة ليتم تطبيق النمط المختار.',
            )}
        </p>
      </div>
    </div>
  </section>
{/if}

<section class="controls-bar glass-panel">
  <div class="ctrl-row">
    <div class="ctrl-item slider-item" class:ctrl-disabled={!opacitySupported}>
      <span class="ctrl-label">
        {store.l('Opacity', 'الشفافية')}
        <strong class="readout tabular">{opacityPct}%</strong>
      </span>
      <input
        type="range"
        class="field-range"
        min="0"
        max="100"
        step="1"
        value={opacityPct}
        disabled={!opacitySupported}
        style:--pct={`${opacityPct}%`}
        title={opacitySupported
          ? store.l('Adjust Start Menu surface transparency & opacity', 'تعديل شفافية سطح قائمة ابدأ')
          : store.l(
              'Select any Start Menu preset to adjust transparency & opacity',
              'اختر أي نمط لقائمة ابدأ لتعديل الشفافية',
            )}
        aria-label={store.l('Start Menu opacity', 'شفافية قائمة ابدأ')}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.start_menu_opacity_pct = v;
            },
            undefined,
            { debounceMs: 20 },
          );
        }}
        onchange={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.start_menu_opacity_pct = v;
            },
            undefined,
            { debounceMs: 0 },
          );
        }}
      />
    </div>

    <span class="ctrl-sep" aria-hidden="true"></span>

    <div class="ctrl-item" class:ctrl-disabled={!tintSupported}>
      <span class="ctrl-label">{store.l('Tint', 'اللون')}</span>
      <div class="swatch-row">
        {#each TINT_SWATCHES as sw (sw.label)}
          <button
            type="button"
            class="tint-dot"
            class:selected={(pers?.start_menu_tint_rgb ?? null) === sw.rgb}
            disabled={!tintSupported}
            style:background={sw.color}
            title={sw.label}
            aria-label={sw.label}
            onclick={() =>
              store.updatePersonalization((p) => {
                p.start_menu_tint_rgb = sw.rgb;
              })}
          ></button>
        {/each}
      </div>
    </div>

    <span class="ctrl-sep" aria-hidden="true"></span>

    <div class="ctrl-item" class:ctrl-disabled={activePreset === 'initial_setting'}>
      <Toggle
        compact={true}
        checked={folderMorph}
        disabled={activePreset === 'initial_setting'}
        label={store.l('Folder Morph', 'حركة المجلدات')}
        onchange={(checked) =>
          store.updatePersonalization((p) => {
            p.start_menu_folder_morph = checked;
          })}
      />
    </div>

    {#if activePreset !== 'initial_setting'}
      <div class="reset-cell">
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => selectPreset(VISUAL_SPECS[0])}
        >
          <RotateCcw size={12.5} strokeWidth={1.7} />
          <span>{store.l('Initial Setting', 'الإعداد الافتراضي')}</span>
        </button>
      </div>
    {/if}
  </div>

  <div class="guard-note">
    <ShieldCheck size={13} strokeWidth={1.7} />
    <span>
      {store.l(
        `Styles the real Windows 11 Start Menu directly when you press Win or click Start — zero fake launchers. Verified for your OS build${osBuildNum ? ` (Build ${osBuildNum})` : ''} with GPU-composited folder morph animations, live tint & opacity, and instant lossless Initial Setting revert.`,
        `ينسّق قائمة ابدأ الأصلية في ويندوز 11 مباشرة عند الضغط على Win أو زر ابدأ — بدون قوائم بديلة. متوافق مع إصدار نظامك${osBuildNum ? ` (Build ${osBuildNum})` : ''} مع حركة انسيابية للمجلدات ولون وشفافية فورية واستعادة كاملة.`,
      )}
    </span>
  </div>
</section>

<FluentPreviewDefs ns="sm" />

<section class="start-grid" aria-label={store.l('Start Menu presets', 'أنماط قائمة ابدأ')}>
  {#each presets as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    {@const shotSrc = START_MENU_PREVIEWS[preset.id] ?? null}
    <button
      type="button"
      class="sm-card"
      class:active={isActive}
      aria-pressed={isActive}
      onclick={() => selectPreset(preset)}
    >
      <div class="sm-stage">
        {#if shotSrc}
          <img
            class="sm-shot"
            src={shotSrc}
            alt={store.l(`${preset.en} Windows 11 Start Menu preview`, `معاينة قائمة ابدأ: ${preset.ar}`)}
            decoding="async"
            draggable="false"
          />
        {:else}
          <div
            class="sm-fallback"
            style:background-image={previewBackdrop
              ? `linear-gradient(180deg, rgba(10,14,22,0.16), rgba(10,14,22,0.48)), url("${previewBackdrop}")`
              : 'linear-gradient(135deg, #1b2845, #0f172a)'}
          >
            <div
              class="mini-start-panel"
              style:background={preset.bg}
              style:border-color={preset.border}
            >
              <div class="m-search" style:border-color={preset.accent}></div>
              <div class="m-dots">
                {#each START_PINNED_ICONS.slice(0, 12) as icon, idx (`${icon}-${idx}`)}
                  <FluentPreviewIcon name={icon} size={12} ns="sm" />
                {/each}
              </div>
            </div>
          </div>
        {/if}
      </div>

      <div class="sm-foot">
        <div class="sm-title-row">
          <strong>{store.l(preset.en, preset.ar)}</strong>
          <div class="sm-badges">
            {#if isActive && tintSupported && tintRgb !== null}
              <span class="live-tint-chip" style:background={hexCss(tintRgb)} aria-hidden="true"></span>
            {/if}
            {#if isActive}
              <span class="active-pill">
                <Check size={10.5} strokeWidth={2.5} />
                <span>{store.l('Active', 'نشط')}</span>
              </span>
            {/if}
          </div>
        </div>
        <span class="sm-desc" title={store.l(preset.descEn, preset.descAr)}>
          {store.l(preset.descEn, preset.descAr)}
        </span>
      </div>
    </button>
  {/each}
</section>

<style>
  .kill-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    padding: 13px 16px;
    border-radius: var(--radius-lg);
    background: var(--status-danger-bg);
    border: 1px solid rgba(248, 113, 113, 0.34);
    color: var(--text-primary);
  }

  .kill-left {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    flex: 1;
    min-width: 240px;
  }

  .kill-left strong {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--status-danger);
  }

  .kill-left p {
    margin: 2px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .glass-panel {
    background: var(--surface-glass);
    backdrop-filter: blur(18px) saturate(140%);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
  }

  .controls-bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px;
  }

  .ctrl-row {
    display: flex;
    align-items: center;
    gap: 10px 14px;
    flex-wrap: wrap;
  }

  .ctrl-item {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }

  .ctrl-sep {
    width: 1px;
    height: 20px;
    background: var(--hairline);
    flex-shrink: 0;
  }

  .ctrl-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }

  .readout {
    min-width: 34px;
    text-align: center;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
  }

  .slider-item input[type='range'] {
    width: 120px;
  }

  .ctrl-item.ctrl-disabled {
    opacity: 0.45;
  }

  .ctrl-item.ctrl-disabled .tint-dot {
    cursor: not-allowed;
  }

  .swatch-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tint-dot {
    width: 19px;
    height: 19px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.22);
    transition:
      transform var(--dur-instant) var(--ease-press),
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  :root[data-theme='light'] .tint-dot {
    border-color: rgba(15, 23, 42, 0.22);
  }

  .tint-dot:hover:not(:disabled) {
    transform: scale(1.12);
    border-color: var(--border-active);
  }

  .tint-dot.selected {
    transform: scale(1.14);
    border-color: var(--text-primary);
    box-shadow: 0 0 0 2px var(--bg-canvas), 0 0 0 3.5px var(--accent-bright);
  }

  .reset-cell {
    margin-inline-start: auto;
  }

  .guard-note {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 11px;
    color: var(--text-muted);
    padding-top: 8px;
    border-top: 1px solid var(--hairline-subtle);
    line-height: 1.4;
  }

  .guard-note :global(svg) {
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  /* Responsive full-canvas Start Menu grid: 5 cols @ 1920px, 4 @ 1536px, 3 @ 1280px, 2 @ 1020px */
  .start-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(296px, 1fr));
    gap: 14px;
  }

  .sm-card {
    display: flex;
    flex-direction: column;
    text-align: start;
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

  .sm-card:hover {
    transform: translateY(-2px);
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-card-hover);
  }

  .sm-card:active {
    transform: translateY(0) scale(0.992);
  }

  .sm-card.active {
    background: var(--surface-interactive);
    border-color: var(--accent-bright);
    box-shadow:
      0 0 0 1px var(--accent-bright),
      var(--shadow-card);
  }

  .sm-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 1240 / 985;
    overflow: hidden;
    background: #0c0e14;
    border-bottom: 1px solid var(--hairline-subtle);
  }

  .sm-shot {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center bottom;
    transform: translateZ(0);
    transition: transform 300ms var(--ease-smooth);
  }

  .sm-card:hover .sm-shot {
    transform: scale(1.028) translateZ(0);
  }

  .sm-foot {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 9px 12px 10px;
    min-width: 0;
  }

  .sm-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .sm-title-row strong {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sm-badges {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .live-tint-chip {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
  }

  .active-pill {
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

  .sm-desc {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.38;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* Fallback renderer for any future unmapped preset */
  .sm-fallback {
    width: 100%;
    height: 100%;
    background-size: cover;
    background-position: center;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 18px;
  }

  .mini-start-panel {
    width: 72%;
    border-radius: 12px;
    border: 1px solid;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    backdrop-filter: blur(10px);
  }

  .m-search {
    height: 14px;
    border-radius: 999px;
    border: 1px solid;
    background: rgba(255, 255, 255, 0.08);
  }

  .m-dots {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
    justify-items: center;
  }

  @media (max-width: 820px) {
    .ctrl-sep {
      display: none;
    }

    .reset-cell {
      margin-inline-start: 0;
    }
  }
</style>
