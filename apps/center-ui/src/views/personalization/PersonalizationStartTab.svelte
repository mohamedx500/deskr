<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Settings from '@lucide/svelte/icons/settings';
  import { START_MENU_PREVIEWS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, StartMenuStylePreset } from '../../lib/types';
  import FluentPreviewDefs from './FluentPreviewDefs.svelte';
  import FluentPreviewIcon, { START_PINNED_ICONS } from './FluentPreviewIcon.svelte';
  import ShellCustomizeModal from './ShellCustomizeModal.svelte';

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

  let customizeOpen = $state(false);
  let applyingPreset = $state(false);
  let applySeq = 0;
  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let xaml = $derived(store.data?.diagnostics?.xaml_styler ?? null);
  let osCompat = $derived(store.data?.os_compat ?? null);
  let xamlUnsupported = $derived(osCompat !== null && !osCompat.supports_xaml_start_menu);
  let hostSafeMode = $derived(store.safeMode);
  let safeDisabled = $derived(Boolean(pers?.xaml_styler_safe_disabled || xaml?.safe_disabled));
  let disableReason = $derived(xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null);
  let configuredPreset = $derived<StartMenuStylePreset>(pers?.start_menu_style ?? 'initial_setting');
  let xamlPresetMismatch = $derived(
    Boolean(
      store.connected &&
        !hostSafeMode &&
        !store.configSyncing &&
        !safeDisabled &&
        !applyingPreset &&
        configuredPreset !== 'initial_setting' &&
        xaml &&
        (xaml.warnings.length > 0 || Boolean(xaml.disable_reason)) &&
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
    const seq = ++applySeq;
    applyingPreset = preset.id !== 'initial_setting' && store.connected && !hostSafeMode;
    try {
      const notice = hostSafeMode
        ? store.l(
            `Saved ${preset.en} — Start Menu styling will apply once Safe Mode is turned off`,
            `تم حفظ نمط ${preset.ar} — سيُطبّق على قائمة ابدأ فور إنهاء الوضع الآمن`,
          )
        : store.l(`Start Menu preset set to ${preset.en}`, `تم تطبيق نمط قائمة ابدأ: ${preset.ar}`);
      await store.updatePersonalization(
        (p) => {
          p.start_menu_style = preset.id;
        },
        notice,
        { refreshAfterMs: 300 },
      );
      if (applyingPreset && seq === applySeq) {
        await new Promise((resolve) => setTimeout(resolve, 450));
        if (seq === applySeq) {
          await store.refresh();
        }
      }
    } finally {
      if (seq === applySeq) {
        applyingPreset = false;
      }
    }
  }

  function canCustomizePreset(preset: StartVisualSpec): boolean {
    if (preset.id === 'initial_setting') return false;
    return Boolean(preset.supportsCustomOpacity ?? true) || Boolean(preset.supportsCustomTint ?? true);
  }

  function openCustomize(ev: MouseEvent) {
    ev.stopPropagation();
    customizeOpen = true;
  }

  function handleOpacityChange(pct: number, immediate: boolean) {
    void store.updatePersonalization(
      (p) => {
        p.start_menu_opacity_pct = pct;
      },
      undefined,
      { debounceMs: immediate ? 0 : 40 },
    );
  }

  function handleTintChange(rgb: number | null, immediate: boolean) {
    void store.updatePersonalization(
      (p) => {
        p.start_menu_tint_rgb = rgb;
      },
      undefined,
      { debounceMs: immediate ? 0 : 45 },
    );
  }

  function resetCustomizeDefaults() {
    void store.updatePersonalization(
      (p) => {
        p.start_menu_opacity_pct = 82;
        p.start_menu_tint_rgb = null;
      },
      store.l('Reset Start Menu opacity & tint to defaults', 'تمت إعادة شفافية ولون قائمة ابدأ للافتراضي'),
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

{#if xamlUnsupported}
  <section class="compat-banner">
    <div class="compat-left">
      <AlertTriangle size={16} strokeWidth={1.9} />
      <div>
        <strong>{store.l('Windows 11 22H2+ Required for XAML Start Menu Styling', 'تنسيق قائمة ابدأ XAML يتطلب ويندوز 11 إصدار 22H2 أو أحدث')}</strong>
        <p>
          {osCompat?.xaml_unsupported_notice ??
            store.l(
              'Native XAML Start Menu presets are unavailable on this Windows build. Desktop Boxes, Wallpapers, Cursors, Icon Styles, and Widgets work normally.',
              'أنماط قائمة ابدأ XAML غير مدعومة على هذا الإصدار من ويندوز. الصناديق والخلفيات والمؤشرات وأنماط الأيقونات والأدوات تعمل بشكل طبيعي.',
            )}
        </p>
      </div>
    </div>
  </section>
{:else if hostSafeMode}
  <section class="kill-banner">
    <div class="kill-left">
      <AlertTriangle size={16} strokeWidth={1.9} />
      <div>
        <strong>{store.l('Start Menu Styling Paused by Safe Mode', 'تنسيق قائمة ابدأ متوقف بسبب الوضع الآمن')}</strong>
        <p>
          {store.l(
            'Presets you pick here are saved, and will apply automatically after you exit Safe Mode.',
            'الأنماط التي تختارها تُحفظ الآن، وسيتم تطبيقها تلقائياً فور إنهاء الوضع الآمن.',
          )}
        </p>
      </div>
    </div>
    <button
      type="button"
      class="btn btn-cta btn-sm"
      disabled={store.exitingSafeMode}
      onclick={() => store.exitSafeModeAndRestart()}
    >
      <RotateCcw size={12.5} strokeWidth={1.8} />
      <span>{store.l('Exit Safe Mode & Restart', 'إنهاء الوضع الآمن وإعادة التشغيل')}</span>
    </button>
  </section>
{:else if safeDisabled}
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

<FluentPreviewDefs ns="sm" />

<section class="start-grid" aria-label={store.l('Start Menu presets', 'أنماط قائمة ابدأ')}>
  {#each presets as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    {@const shotSrc = START_MENU_PREVIEWS[preset.id] ?? null}
    {@const customizable = canCustomizePreset(preset)}
    <div
      class="sm-card"
      class:active={isActive}
      role="button"
      tabindex="0"
      aria-pressed={isActive}
      title={store.l(preset.descEn, preset.descAr)}
      onclick={() => selectPreset(preset)}
      onkeydown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          void selectPreset(preset);
        }
      }}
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
            {#if isActive && opacitySupported && opacityPct !== 82}
              <span class="live-chip tabular">{opacityPct}%</span>
            {/if}
            {#if isActive && tintSupported && tintRgb !== null}
              <span class="live-tint-chip" style:background={hexCss(tintRgb)} aria-hidden="true"></span>
            {/if}
            {#if isActive && customizable}
              <button
                type="button"
                class="gear-btn"
                title={store.l('Customize opacity & color', 'تخصيص الشفافية واللون')}
                aria-label={store.l(`Customize ${preset.en}`, `تخصيص ${preset.ar}`)}
                onclick={openCustomize}
              >
                <Settings size={17} strokeWidth={1.85} />
              </button>
            {/if}
            {#if isActive}
              {#if hostSafeMode && preset.id !== 'initial_setting'}
                <span class="saved-pill">
                  <span>{store.l('Saved (Safe Mode)', 'محفوظ (الوضع الآمن)')}</span>
                </span>
              {:else}
                <span class="active-pill">
                  <Check size={14} strokeWidth={2.5} />
                  <span>{store.l('Active', 'نشط')}</span>
                </span>
              {/if}
            {/if}
          </div>
        </div>
      </div>
    </div>
  {/each}
</section>

<ShellCustomizeModal
  open={customizeOpen && Boolean(activePresetSpec && canCustomizePreset(activePresetSpec))}
  kind="start_menu"
  presetId={activePreset}
  presetName={activePresetSpec ? store.l(activePresetSpec.en, activePresetSpec.ar) : activePreset}
  {opacityPct}
  {tintRgb}
  supportsOpacity={opacitySupported}
  supportsTint={tintSupported}
  onOpacityChange={handleOpacityChange}
  onTintChange={handleTintChange}
  onReset={resetCustomizeDefaults}
  onclose={() => (customizeOpen = false)}
/>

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

  .compat-banner {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 13px 16px;
    border-radius: var(--radius-lg);
    background: var(--surface-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
  }

  .compat-left {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .compat-left strong {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .compat-left p {
    margin: 2px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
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

  /* Spacious, crisp Start Menu showcase grid: 3 large cards @ 1920px, 4 @ ultrawide, 2 @ 1120px+ */
  .start-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(430px, 1fr));
    gap: 24px;
  }

  @media (max-width: 1120px) {
    .start-grid {
      grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
      gap: 18px;
    }
  }

  .sm-card {
    display: flex;
    flex-direction: column;
    text-align: start;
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
    padding: 16px 20px;
    min-width: 0;
  }

  .sm-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-width: 0;
  }

  .sm-title-row strong {
    font-size: 16.5px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.014em;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sm-badges {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    flex-shrink: 0;
  }

  .live-chip {
    padding: 4px 10px;
    border-radius: var(--radius-pill);
    background: var(--surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 600;
  }

  .live-tint-chip {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
  }

  .gear-btn {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-pill);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--surface-hover);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-press);
  }

  .gear-btn:hover {
    background: var(--surface-active);
    border-color: var(--accent-bright);
    transform: rotate(28deg);
  }

  .gear-btn:active {
    transform: scale(0.93) rotate(28deg);
  }

  .active-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 12px;
    border-radius: var(--radius-pill);
    background: var(--status-live-soft);
    border: 1px solid var(--status-live-border);
    color: var(--status-live);
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .saved-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 12px;
    border-radius: var(--radius-pill);
    background: var(--status-danger-bg);
    border: 1px solid rgba(248, 113, 113, 0.35);
    color: var(--status-danger);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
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
</style>
