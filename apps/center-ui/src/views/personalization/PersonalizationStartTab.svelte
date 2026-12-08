<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, StartMenuStylePreset } from '../../lib/types';

  type StartLayoutKind =
    | 'initial'
    | 'stacked'
    | 'liquid'
    | 'sbs'
    | 'sbs_rev'
    | 'sbs_min'
    | 'no_rec'
    | 'university'
    | 'down_aero'
    | 'everblush'
    | 'fluent2'
    | 'compact'
    | 'pinned_focus';

  interface StartVisualSpec {
    id: StartMenuStylePreset;
    en: string;
    ar: string;
    descEn: string;
    descAr: string;
    layout: StartLayoutKind;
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
      layout: 'initial',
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
      layout: 'stacked',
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
      layout: 'liquid',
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
      layout: 'sbs',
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
      layout: 'sbs_rev',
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
      layout: 'sbs_min',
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
      layout: 'no_rec',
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
      layout: 'university',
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
      layout: 'down_aero',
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
      layout: 'everblush',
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
      layout: 'fluent2',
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
      layout: 'compact',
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
      layout: 'pinned_focus',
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
  let folderMorph = $derived(pers?.start_menu_folder_morph ?? true);

  // Strictly build-gated from `assets/shell_styles/profiles.json`.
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

<section class="controls-bar sheet">
  <div class="ctrl-row">
    <div class="ctrl-item" class:ctrl-disabled={!opacitySupported}>
      <span class="ctrl-label">
        {store.l('Opacity', 'الشفافية')}
        <strong class="tabular">{opacityPct}%</strong>
      </span>
      <input
        type="range"
        min="0"
        max="100"
        step="1"
        value={opacityPct}
        disabled={!opacitySupported}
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

    <div class="ctrl-item" class:ctrl-disabled={activePreset === 'initial_setting'}>
      <Toggle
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
          class="btn btn-ghost btn-sm"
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

<section class="start-grid">
  {#each presets as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    <button
      type="button"
      class="sm-card"
      class:active={isActive}
      onclick={() => selectPreset(preset)}
    >
      <div
        class="sm-stage"
        style:background-image={previewBackdrop
          ? `linear-gradient(180deg, rgba(10,14,22,0.16), rgba(10,14,22,0.48)), url("${previewBackdrop}")`
          : 'linear-gradient(135deg, #1b2845, #0f172a)'}
      >
        {#if isActive}
          <span class="active-pill">
            <Check size={11} strokeWidth={2.5} />
            <span>{store.l('Active', 'نشط')}</span>
          </span>
        {/if}

        <div
          class="mini-start-panel"
          class:wide={preset.layout === 'sbs' || preset.layout === 'sbs_rev' || preset.layout === 'sbs_min'}
          class:narrow={preset.layout === 'compact' || preset.layout === 'university' || preset.layout === 'down_aero'}
          class:compact={preset.layout === 'no_rec' ||
            preset.layout === 'compact' ||
            preset.layout === 'pinned_focus' ||
            preset.layout === 'university' ||
            preset.layout === 'down_aero'}
          class:pill-search={preset.layout === 'fluent2' || preset.layout === 'liquid' || preset.layout === 'stacked'}
          class:is-liquid={preset.layout === 'liquid'}
          class:is-aero={preset.layout === 'down_aero'}
          class:is-sharp={preset.layout === 'university'}
          style:background={preset.bg}
          style:border-color={preset.border}
        >
          <div class="m-search" style:border-color={preset.accent}></div>

          {#if preset.layout === 'sbs'}
            <div class="m-split">
              <div class="m-col">
                <div class="m-dots">{#each Array(8) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
                <div class="m-rec">{#each Array(2) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
              </div>
              <div class="m-list">{#each Array(5) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
            </div>
          {:else if preset.layout === 'sbs_rev'}
            <div class="m-split rev">
              <div class="m-list">{#each Array(5) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
              <div class="m-col">
                <div class="m-dots">{#each Array(8) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
                <div class="m-rec">{#each Array(2) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
              </div>
            </div>
          {:else if preset.layout === 'sbs_min'}
            <div class="m-split rev">
              <div class="m-list">{#each Array(6) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
              <div class="m-dots">{#each Array(12) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
            </div>
          {:else if preset.layout === 'pinned_focus'}
            <div class="m-dots six">{#each Array(18) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
          {:else}
            <div class="m-dots six">{#each Array(12) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
            {#if preset.layout !== 'no_rec' && preset.layout !== 'compact' && preset.layout !== 'university' && preset.layout !== 'down_aero'}
              <div class="m-rec">{#each Array(4) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
            {/if}
          {/if}

          <div class="m-foot">
            <span class="m-user"></span>
            <span
              class="m-pwr"
              class:orb={preset.layout === 'down_aero' || preset.layout === 'liquid'}
              style:background={preset.accent}
            ></span>
          </div>
        </div>
      </div>

      <div class="sm-foot">
        <strong>{store.l(preset.en, preset.ar)}</strong>
        <span>{store.l(preset.descEn, preset.descAr)}</span>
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
    background: rgba(239, 68, 68, 0.14);
    border: 1px solid rgba(239, 68, 68, 0.42);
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
    color: #fca5a5;
  }

  .kill-left p {
    margin-top: 2px;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .controls-bar {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
    border-radius: var(--radius-lg);
  }

  .ctrl-row {
    display: flex;
    align-items: center;
    gap: 18px;
    flex-wrap: wrap;
  }

  .ctrl-item {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .ctrl-label {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .ctrl-item input[type='range'] {
    width: 118px;
    accent-color: var(--accent-bright);
  }

  .ctrl-item.ctrl-disabled {
    opacity: 0.48;
  }

  .ctrl-item.ctrl-disabled input[type='range'],
  .ctrl-item.ctrl-disabled .tint-dot {
    cursor: not-allowed;
  }

  .swatch-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tint-dot {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.28);
    transition: transform var(--dur-instant) ease;
  }

  .tint-dot.selected {
    transform: scale(1.18);
    box-shadow: 0 0 0 2px var(--accent-bright);
  }

  .reset-cell {
    margin-inline-start: auto;
  }

  .guard-note {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    line-height: 1.45;
  }

  .start-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 14px;
  }

  .sm-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-align: start;
    transition: transform var(--dur-fast) var(--ease-press);
  }

  .sm-card:hover {
    transform: translateY(-2px);
  }

  .sm-stage {
    position: relative;
    aspect-ratio: 4 / 3;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background-size: cover;
    background-position: center;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding: 12px 12px 10px;
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .sm-card.active .sm-stage {
    box-shadow: 0 0 0 2px var(--accent-bright);
  }

  .active-pill {
    position: absolute;
    top: 8px;
    inset-inline-start: 8px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background: rgba(16, 185, 129, 0.94);
    color: #fff;
    font-size: 10.5px;
    font-weight: 600;
    z-index: 2;
  }

  .mini-start-panel {
    position: relative;
    width: 74%;
    height: 84%;
    border-radius: 10px;
    border: 1px solid;
    padding: 7px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    backdrop-filter: blur(8px);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.42);
    overflow: hidden;
  }

  .mini-start-panel.is-liquid {
    border-radius: 14px;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.55),
      inset 0 -1px 0 rgba(125, 211, 252, 0.35),
      0 10px 24px rgba(0, 0, 0, 0.38);
  }

  .mini-start-panel.is-liquid::before {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(125deg, rgba(255, 255, 255, 0.28) 0%, rgba(255, 255, 255, 0.04) 42%, transparent 62%);
    pointer-events: none;
  }

  .mini-start-panel.is-aero::before {
    content: '';
    position: absolute;
    inset: 0 0 50% 0;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.26), rgba(255, 255, 255, 0.04));
    pointer-events: none;
  }

  .mini-start-panel.is-sharp {
    border-radius: 5px;
  }

  .mini-start-panel.wide {
    width: 90%;
  }

  .mini-start-panel.narrow {
    width: 66%;
  }

  .mini-start-panel.compact {
    height: 70%;
  }

  .m-search {
    height: 7px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.28);
    border: 1px solid;
  }

  .mini-start-panel.pill-search .m-search {
    border-radius: 999px;
  }

  .m-dots {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 4px;
    flex: 1;
  }

  .m-dots.six {
    grid-template-columns: repeat(6, 1fr);
  }

  .m-tile {
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.28);
  }

  .m-rec {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 3px;
  }

  .m-col {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .m-split {
    display: grid;
    grid-template-columns: 1.25fr 0.95fr;
    gap: 6px;
    flex: 1;
  }

  .m-split.rev {
    grid-template-columns: 0.95fr 1.25fr;
  }

  .m-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .m-row {
    height: 6px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.18);
  }

  .m-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 3px;
    border-top: 1px solid rgba(255, 255, 255, 0.12);
  }

  .m-user {
    width: 26px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.26);
  }

  .m-pwr {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .m-pwr.orb {
    box-shadow: 0 0 0 1.5px rgba(255, 255, 255, 0.55);
  }

  .sm-foot {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-inline: 2px;
  }

  .sm-foot strong {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .sm-foot span {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.35;
  }
</style>
