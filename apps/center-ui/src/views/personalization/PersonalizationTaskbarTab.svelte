<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { TASKBAR_INITIAL_LEFT_PREVIEW, TASKBAR_PREVIEWS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, TaskbarAlignment, TaskbarStylePreset } from '../../lib/types';
  import FluentPreviewDefs from './FluentPreviewDefs.svelte';
  import FluentPreviewIcon, { TASKBAR_APP_ICONS } from './FluentPreviewIcon.svelte';

  interface TaskbarVisualSpec {
    id: TaskbarStylePreset;
    en: string;
    ar: string;
    descEn: string;
    descAr: string;
    kind: 'initial' | 'bar' | 'bubbles' | 'dock' | 'matter' | 'squircle';
    barBg: string;
    barBorder: string;
    lightText?: boolean;
    gloss?: boolean;
    supportsCustomOpacity?: boolean;
    supportsCustomTint?: boolean;
  }

  const VISUAL_SPECS: TaskbarVisualSpec[] = [
    { id: 'initial_setting', en: 'Initial Setting', ar: 'الإعداد الافتراضي', descEn: 'Native Windows 11 Explorer taskbar untouched', descAr: 'شريط مهام ويندوز 11 الأصلي بدون تغيير', kind: 'initial', barBg: 'rgba(24, 28, 38, 0.9)', barBorder: 'rgba(255,255,255,0.12)' },
    { id: 'transparent_clear', en: 'Transparent · Clear', ar: 'شفاف · نقي', descEn: 'Crystal-clear full-width native Windows 11 taskbar', descAr: 'شريط مهام ويندوز 11 الأصلي شفاف بالكامل', kind: 'bar', barBg: 'rgba(16, 20, 28, 0.16)', barBorder: 'rgba(255,255,255,0.16)' },
    { id: 'transparent_accented', en: 'Transparent · Accented', ar: 'شفاف · ملون', descEn: 'Translucent native taskbar tinted with your accent color', descAr: 'شريط مهام شفاف متناغم مع لون التمييز', kind: 'bar', barBg: 'rgba(56, 189, 248, 0.34)', barBorder: 'rgba(255,255,255,0.22)' },
    { id: 'transparent_black', en: 'Transparent · Black', ar: 'شفاف · أسود', descEn: 'Smoked dark obsidian translucent taskbar', descAr: 'شريط داكن شفاف عالي التباين', kind: 'bar', barBg: 'rgba(8, 10, 14, 0.56)', barBorder: 'rgba(255,255,255,0.14)' },
    { id: 'transparent_white', en: 'Transparent · White', ar: 'شفاف · أبيض', descEn: 'Airy frosted white translucent taskbar', descAr: 'شريط أبيض ثلجي شفاف', kind: 'bar', barBg: 'rgba(244, 247, 252, 0.62)', barBorder: 'rgba(15,23,42,0.16)', lightText: true },
    { id: 'acrylic_clear', en: 'Acrylic · Clear', ar: 'أكريليك · نقي', descEn: 'Frosted native WinUI HostBackdrop acrylic taskbar', descAr: 'ملمس أكريليك ضبابي أصلي لشريط المهام', kind: 'bar', barBg: 'rgba(26, 31, 42, 0.64)', barBorder: 'rgba(255,255,255,0.22)', gloss: true },
    { id: 'acrylic_accented', en: 'Acrylic · Accented', ar: 'أكريليك · ملون', descEn: 'Frosted accent-infused acrylic native taskbar', descAr: 'شريط أكريليك متلون بلون النظام', kind: 'bar', barBg: 'rgba(37, 99, 235, 0.68)', barBorder: 'rgba(255,255,255,0.26)', gloss: true },
    { id: 'acrylic_black', en: 'Acrylic · Black', ar: 'أكريليك · أسود', descEn: 'Deep velvet dark acrylic surface', descAr: 'سطح أكريليك أسود عميق', kind: 'bar', barBg: 'rgba(12, 15, 22, 0.84)', barBorder: 'rgba(255,255,255,0.18)', gloss: true },
    { id: 'acrylic_white', en: 'Acrylic · White', ar: 'أكريليك · أبيض', descEn: 'Bright porcelain frosted acrylic taskbar', descAr: 'أكريليك أبيض مشرق ومصقول', kind: 'bar', barBg: 'rgba(246, 248, 252, 0.86)', barBorder: 'rgba(15,23,42,0.18)', lightText: true, gloss: true },
    { id: 'window_glass', en: 'Window Glass', ar: 'زجاج النوافذ', descEn: 'Luminous Aero glass with top specular bevel', descAr: 'زجاج لامع مستوحى من Aero مع إضاءة علوية', kind: 'bar', barBg: 'linear-gradient(180deg, rgba(160,215,255,0.42), rgba(26,48,74,0.74))', barBorder: 'rgba(200,234,255,0.52)', gloss: true },
    { id: 'bubbles', en: 'Bubbles', ar: 'فقاعات عائمة', descEn: 'Clear taskbar bar with rounded floating System Tray & button pills', descAr: 'شريط شفاف مع كبسولات عائمة للأيقونات وصينية النظام', kind: 'bubbles', barBg: 'rgba(18, 22, 32, 0.82)', barBorder: 'rgba(255,255,255,0.2)' },
    { id: 'dock_like', en: 'Dock-like', ar: 'شريط Dock عائم', descEn: 'Floating rounded acrylic dock capsule inset cleanly from screen edges', descAr: 'كبسولة Dock زجاجية عائمة بحواف مستديرة', kind: 'dock', barBg: 'rgba(18, 22, 32, 0.82)', barBorder: 'rgba(255,255,255,0.22)' },
    { id: 'matter', en: 'Matter', ar: 'ماتير المرفوع', descEn: 'Clean elevated Material-inspired floating taskbar strip', descAr: 'شريط عائم بارتفاع ناعم وتصميم حديث', kind: 'matter', barBg: 'rgba(26, 30, 40, 0.9)', barBorder: 'rgba(255,255,255,0.18)' },
    { id: 'squircle', en: 'Squircle', ar: 'سكويركل فائق', descEn: 'Continuous squircle floating bar with crisp clean icon layout', descAr: 'شريط عائم بمنحنيات سكويركل ناعمة وتوزيع نظيف للأيقونات', kind: 'squircle', barBg: 'rgba(18, 22, 32, 0.85)', barBorder: 'rgba(255,255,255,0.22)' },
  ];

  const SPEC_MAP = new Map<string, TaskbarVisualSpec>(VISUAL_SPECS.map((s) => [s.id, s]));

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
  let safeDisabled = $derived(Boolean(pers?.xaml_styler_safe_disabled || xaml?.safe_disabled));
  let disableReason = $derived(xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null);
  let configuredPreset = $derived<TaskbarStylePreset>(pers?.taskbar_style ?? 'initial_setting');
  let xamlPresetMismatch = $derived(
    Boolean(
      store.connected &&
        !store.configSyncing &&
        !safeDisabled &&
        xaml &&
        xaml.warnings.length > 0 &&
        configuredPreset !== 'initial_setting' &&
        xaml.active_taskbar_preset !== configuredPreset,
    ),
  );
  let activePreset = $derived.by<TaskbarStylePreset>(() => {
    if (safeDisabled) return 'initial_setting';
    if (xamlPresetMismatch && xaml && SPEC_MAP.has(xaml.active_taskbar_preset)) {
      return xaml.active_taskbar_preset as TaskbarStylePreset;
    }
    return configuredPreset;
  });
  let opacityPct = $derived(pers?.taskbar_opacity_pct ?? 82);
  let tintRgb = $derived<number | null>(pers?.taskbar_tint_rgb ?? null);
  let alignment = $derived<TaskbarAlignment>(pers?.taskbar_alignment ?? 'center');

  let presets = $derived.by(() => {
    const catalog: ShellPresetMetaDto[] = store.data?.taskbar_presets ?? [];
    if (catalog.length === 0) return VISUAL_SPECS;
    return catalog
      .map((entry): TaskbarVisualSpec | null => {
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
      .filter((x): x is TaskbarVisualSpec => x !== null);
  });

  let activePresetSpec = $derived(presets.find((p) => p.id === activePreset) ?? null);
  let opacitySupported = $derived(
    activePresetSpec?.supportsCustomOpacity ??
      (activePreset !== 'initial_setting' && activePreset !== 'transparent_clear'),
  );
  let tintSupported = $derived(
    activePresetSpec?.supportsCustomTint ??
      (activePreset !== 'initial_setting' && activePreset !== 'transparent_clear'),
  );

  let previewBackdrop = $derived.by(() => {
    const activeWp = store.data?.config.wallpaper.default_image;
    const match = (store.data?.catalogs.wallpapers ?? []).find((w) => w.path === activeWp);
    return match?.thumb_url ?? store.data?.catalogs.wallpapers?.[0]?.thumb_url ?? null;
  });

  function getPreviewScreenshot(id: TaskbarStylePreset): string | null {
    if (id === 'initial_setting' && alignment === 'left') {
      return TASKBAR_INITIAL_LEFT_PREVIEW;
    }
    return TASKBAR_PREVIEWS[id] ?? null;
  }

  function hexCss(rgb: number): string {
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  async function selectPreset(preset: TaskbarVisualSpec) {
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
        p.taskbar_style = preset.id;
        p.taskbar_native_explorer_only = false;
      },
      store.l(`Taskbar style set to ${preset.en}`, `تم تطبيق نمط شريط المهام: ${preset.ar}`),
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
        <strong>{store.l('Taskbar Preset Sync Pending', 'جاري مزامنة نمط شريط المهام')}</strong>
        <p>{xaml?.warnings[0] ?? store.l('Waiting for Explorer taskbar to accept the selected preset.', 'بانتظار تطبيق النمط المختار على شريط مهام ويندوز.')}</p>
      </div>
    </div>
  </section>
{/if}

<section class="controls-bar glass-panel">
  <div class="ctrl-row">
    <div class="ctrl-item">
      <span class="ctrl-label">{store.l('Alignment', 'المحاذاة')}</span>
      <SegmentedControl
        options={[
          { value: 'center', label: store.l('Center', 'توسيط') },
          { value: 'left', label: store.l('Left', 'يسار') },
        ]}
        value={alignment}
        ariaLabel={store.l('Taskbar alignment', 'محاذاة شريط المهام')}
        onchange={(v) =>
          store.updatePersonalization((p) => {
            p.taskbar_alignment = v as TaskbarAlignment;
          })}
      />
    </div>

    <span class="ctrl-sep" aria-hidden="true"></span>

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
          ? store.l('Adjust taskbar surface opacity', 'تعديل شفافية سطح شريط المهام')
          : store.l(
              'Opacity applies to translucent, acrylic, and floating taskbar presets',
              'الشفافية تنطبق على الأنماط الشفافة والأكريليك والعائمة',
            )}
        aria-label={store.l('Taskbar opacity', 'شفافية شريط المهام')}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.taskbar_opacity_pct = v;
            },
            undefined,
            { debounceMs: 20 },
          );
        }}
        onchange={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization(
            (p) => {
              p.taskbar_opacity_pct = v;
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
            class:selected={(pers?.taskbar_tint_rgb ?? null) === sw.rgb}
            disabled={!tintSupported}
            style:background={sw.color}
            title={sw.label}
            aria-label={sw.label}
            onclick={() =>
              store.updatePersonalization((p) => {
                p.taskbar_tint_rgb = sw.rgb;
              })}
          ></button>
        {/each}
      </div>
    </div>

    <div class="toggle-cell">
      <Toggle
        compact={true}
        checked={pers?.taskbar_auto_hide ?? false}
        label={store.l('Auto-Hide', 'إخفاء تلقائي')}
        onchange={(checked) =>
          store.updatePersonalization((p) => {
            p.taskbar_auto_hide = checked;
          })}
      />
    </div>
  </div>

  <div class="guard-note">
    <ShieldCheck size={13} strokeWidth={1.7} />
    <span>
      {store.l(
        'Styles the real Windows 11 Taskbar (primary & secondary monitors) via documented XAML Diagnostics — zero fake bars, native tray & notifications intact, automatic maximize/restore persistence, and instant lossless revert on Initial Setting or host exit.',
        'ينسّق شريط مهام ويندوز 11 الأصلي على جميع الشاشات عبر واجهة XAML Diagnostics الرسمية — بدون أشرطة بديلة، مع الحفاظ الكامل على صينية النظام والإشعارات واستعادة فورية عند الإغلاق.',
      )}
    </span>
  </div>
</section>

<FluentPreviewDefs ns="tb" />

{#snippet taskbarFallbackIcons(compact: boolean)}
  <span class="tb-slot tb-start-slot">
    <FluentPreviewIcon name="win11" size={compact ? 12.5 : 13.5} ns="tb" />
  </span>
  <span class="tb-search-pill" class:compact>
    <svg
      class="tb-search-glyph"
      width={compact ? 8 : 8.5}
      height={compact ? 8 : 8.5}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
    >
      <circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" stroke-width="1.8" />
      <path d="M10.6 10.6L14 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
    </svg>
    <span class="tb-search-label">{store.l('Search', 'بحث')}</span>
  </span>
  {#each TASKBAR_APP_ICONS as app (app.id)}
    <span class="tb-slot tb-app-slot">
      <FluentPreviewIcon name={app.id} size={compact ? 12.5 : 13.5} ns="tb" />
    </span>
  {/each}
{/snippet}

<section class="tb-grid" aria-label={store.l('Taskbar presets', 'أنماط شريط المهام')}>
  {#each presets as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    {@const shotSrc = getPreviewScreenshot(preset.id)}
    {@const alignLeftShot = preset.id === 'initial_setting' && alignment === 'left'}
    <button
      type="button"
      class="tb-card"
      class:active={isActive}
      aria-pressed={isActive}
      onclick={() => selectPreset(preset)}
    >
      <div class="tb-stage">
        {#if shotSrc}
          <img
            class="tb-shot"
            class:align-left={alignLeftShot}
            src={shotSrc}
            alt={store.l(`${preset.en} Windows 11 taskbar preview`, `معاينة شريط المهام: ${preset.ar}`)}
            decoding="async"
            draggable="false"
          />
        {:else}
          <div
            class="tb-fallback"
            style:background-image={previewBackdrop
              ? `linear-gradient(180deg, rgba(10,14,22,0.12), rgba(10,14,22,0.45)), url("${previewBackdrop}")`
              : 'linear-gradient(135deg, #1d3557, #0f172a)'}
          >
            <div
              class="tb-fallback-bar"
              class:light-text={Boolean(preset.lightText)}
              style:background={preset.barBg}
              style:border-color={preset.barBorder}
            >
              {@render taskbarFallbackIcons(false)}
            </div>
          </div>
        {/if}
      </div>

      <div class="tb-foot">
        <div class="tb-head">
          <strong>{store.l(preset.en, preset.ar)}</strong>

          <div class="tb-badges">
            {#if isActive && opacitySupported && opacityPct !== 82}
              <span class="live-chip tabular">{opacityPct}%</span>
            {/if}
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
        <span class="tb-desc" title={store.l(preset.descEn, preset.descAr)}>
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
    gap: 8px 12px;
    flex-wrap: wrap;
  }

  .ctrl-item {
    display: inline-flex;
    align-items: center;
    gap: 8px;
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
    width: 96px;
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

  .toggle-cell {
    margin-inline-start: auto;
    display: inline-flex;
    align-items: center;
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

  /* Responsive 2-column full-width Taskbar showcase grid (1 column on narrow windows) */
  .tb-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  @media (max-width: 1080px) {
    .tb-grid {
      grid-template-columns: 1fr;
    }
  }

  .tb-card {
    display: flex;
    flex-direction: column;
    width: 100%;
    padding: 0;
    overflow: hidden;
    text-align: start;
    border-radius: var(--radius-lg);
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-card);
    transition:
      transform var(--dur-fast) var(--ease-press),
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .tb-card:hover {
    transform: translateY(-2px);
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-card-hover);
  }

  .tb-card:active {
    transform: translateY(0) scale(0.994);
  }

  .tb-card.active {
    background: var(--surface-interactive);
    border-color: var(--accent-bright);
    box-shadow:
      0 0 0 1px var(--accent-bright),
      var(--shadow-card);
  }

  .tb-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 13 / 1;
    overflow: hidden;
    background: #0c0e14;
    border-bottom: 1px solid var(--hairline-subtle);
  }

  .tb-shot {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: right bottom;
    transform: translateZ(0);
    transition: transform 280ms var(--ease-smooth);
  }

  .tb-shot.align-left {
    object-position: left bottom;
  }

  .tb-card:hover .tb-shot {
    transform: scale(1.018) translateZ(0);
  }

  .tb-foot {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 9px 12px 10px;
    min-width: 0;
  }

  .tb-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .tb-head strong {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tb-desc {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.38;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tb-badges {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .live-chip {
    padding: 1.5px 6px;
    border-radius: var(--radius-pill);
    background: var(--surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 600;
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

  /* Fallback renderer for any future unmapped preset */
  .tb-fallback {
    height: 54px;
    display: flex;
    align-items: flex-end;
    background-size: cover;
    background-position: center;
  }

  .tb-fallback-bar {
    width: 100%;
    height: 30px;
    padding-inline: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    border-top: 1px solid;
    color: #f4f7fc;
    backdrop-filter: blur(8px);
  }

  .tb-fallback-bar.light-text {
    color: #121824;
  }

  .tb-slot {
    width: 20px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .tb-search-pill {
    height: 17px;
    padding-inline: 6px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.14);
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 8px;
  }

  .tb-search-glyph {
    opacity: 0.85;
  }

  .tb-search-label {
    font-weight: 500;
  }

  @media (max-width: 820px) {
    .ctrl-sep {
      display: none;
    }

    .toggle-cell {
      margin-inline-start: 0;
    }
  }
</style>
