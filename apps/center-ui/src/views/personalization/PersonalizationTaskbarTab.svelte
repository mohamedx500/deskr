<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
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

  interface ResolvedBarSurface {
    bg: string;
    border: string;
    lightText: boolean;
  }

  function scaleRgbaAlpha(color: string, alphaScale: number): string {
    return color.replace(
      /rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([0-9.]+)\s*\)/g,
      (_m, r, g, b, a) => {
        const next = Math.max(0.06, Math.min(0.96, Number(a) * alphaScale));
        return `rgba(${r}, ${g}, ${b}, ${next.toFixed(2)})`;
      },
    );
  }

  function resolveBarSurface(preset: TaskbarVisualSpec, isActive: boolean): ResolvedBarSurface {
    const baseLight = Boolean(preset.lightText);
    if (!isActive) {
      return { bg: preset.barBg, border: preset.barBorder, lightText: baseLight };
    }

    const canTint =
      preset.supportsCustomTint ??
      (preset.id !== 'initial_setting' && preset.id !== 'transparent_clear');
    const canOpacity =
      preset.supportsCustomOpacity ??
      (preset.id !== 'initial_setting' && preset.id !== 'transparent_clear');

    const hasCustomTint = canTint && tintRgb !== null;
    const hasCustomOpacity = canOpacity && opacityPct !== 82;

    if (!hasCustomTint && !hasCustomOpacity) {
      return { bg: preset.barBg, border: preset.barBorder, lightText: baseLight };
    }

    if (hasCustomTint && tintRgb !== null) {
      const r = (tintRgb >> 16) & 0xff;
      const g = (tintRgb >> 8) & 0xff;
      const b = tintRgb & 0xff;
      const luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
      const isTranslucentPreset = preset.id.startsWith('transparent_');
      const rawAlpha = canOpacity ? opacityPct / 100 : 0.82;
      const alpha = Math.max(
        0.08,
        Math.min(0.95, isTranslucentPreset ? rawAlpha * 0.78 : rawAlpha),
      );
      const isLight = luminance > 0.62 && alpha >= 0.34;
      const bg =
        preset.id === 'window_glass'
          ? `linear-gradient(180deg, rgba(${Math.min(255, r + 95)}, ${Math.min(255, g + 95)}, ${Math.min(255, b + 95)}, ${Math.min(0.68, alpha * 0.6).toFixed(2)}), rgba(${r}, ${g}, ${b}, ${alpha.toFixed(2)}))`
          : `rgba(${r}, ${g}, ${b}, ${alpha.toFixed(2)})`;
      return {
        bg,
        border: isLight ? 'rgba(15, 23, 42, 0.18)' : 'rgba(255, 255, 255, 0.24)',
        lightText: isLight,
      };
    }

    const alphaScale = Math.max(0.08, opacityPct / 82);
    return {
      bg: scaleRgbaAlpha(preset.barBg, alphaScale),
      border: preset.barBorder,
      lightText: baseLight && opacityPct >= 30,
    };
  }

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

  let previewBackdrop = $derived.by(() => {
    const activeWp = store.data?.config.wallpaper.default_image;
    const match = (store.data?.catalogs.wallpapers ?? []).find((w) => w.path === activeWp);
    return match?.thumb_url ?? store.data?.catalogs.wallpapers?.[0]?.thumb_url ?? null;
  });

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

<section class="controls-bar sheet">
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

    <div class="ctrl-item">
      <span class="ctrl-label">{store.l('Tint', 'اللون')}</span>
      <div class="swatch-row">
        {#each TINT_SWATCHES as sw (sw.label)}
          <button
            type="button"
            class="tint-dot"
            class:selected={(pers?.taskbar_tint_rgb ?? null) === sw.rgb}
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

{#snippet taskbarIcons(compact: boolean)}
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
    <span
      class="tb-slot tb-app-slot"
      class:is-active-app={app.state === 'active'}
      class:is-running-app={app.state === 'running'}
    >
      <FluentPreviewIcon name={app.id} size={compact ? 12.5 : 13.5} ns="tb" />
    </span>
  {/each}
{/snippet}

{#snippet taskbarTray()}
  <svg class="mini-chev-svg" width="8" height="8" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
    <path
      d="M2.5 7.5L6 4L9.5 7.5"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>
  <span class="mini-lang">ENG</span>
  <span class="mini-clk tabular">2:47</span>
{/snippet}

<section class="tb-grid">
  {#each presets as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    {@const surface = resolveBarSurface(preset, isActive)}
    <button
      type="button"
      class="tb-card"
      class:active={isActive}
      onclick={() => selectPreset(preset)}
    >
      <div
        class="tb-stage"
        style:background-image={previewBackdrop
          ? `linear-gradient(180deg, rgba(10,14,22,0.12), rgba(10,14,22,0.45)), url("${previewBackdrop}")`
          : 'linear-gradient(135deg, #1d3557, #0f172a)'}
      >
        {#if isActive}
          <span class="active-pill">
            <Check size={11} strokeWidth={2.5} />
            <span>{store.l('Active', 'نشط')}</span>
          </span>
        {/if}

        <!-- Miniature Preview of Real Windows 11 Taskbar Style -->
        <div
          class="tb-preview"
          class:is-bubbles={preset.kind === 'bubbles'}
          class:is-dock={preset.kind === 'dock'}
          class:is-matter={preset.kind === 'matter'}
          class:is-squircle={preset.kind === 'squircle'}
          class:is-left={alignment === 'left'}
          class:light-text={surface.lightText}
        >
          {#if preset.kind === 'bubbles'}
            <div
              class="tb-island apps-island"
              style:background={surface.bg}
              style:border-color={surface.border}
            >
              {@render taskbarIcons(true)}
            </div>
            <div
              class="tb-island tray-island"
              style:background={surface.bg}
              style:border-color={surface.border}
            >
              {@render taskbarTray()}
            </div>
          {:else}
            <div
              class="tb-full"
              class:gloss={preset.gloss}
              style:background={surface.bg}
              style:border-color={surface.border}
            >
              <div class="tb-apps-group">
                {@render taskbarIcons(false)}
              </div>
              <div class="tb-tray-group">
                {@render taskbarTray()}
              </div>
            </div>
          {/if}
        </div>
      </div>

      <div class="tb-foot">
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
    gap: 14px;
    padding: 15px 16px;
    border-radius: var(--radius-lg);
  }

  .ctrl-row {
    display: flex;
    align-items: center;
    gap: 20px;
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
    width: 110px;
    accent-color: var(--accent-bright);
  }

  .ctrl-item.ctrl-disabled {
    opacity: 0.48;
  }

  .ctrl-item.ctrl-disabled input[type='range'] {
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

  .toggle-cell {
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

  .tb-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: 14px;
  }

  .tb-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-align: start;
    border-radius: var(--radius-lg);
    transition: transform var(--dur-fast) var(--ease-press);
  }

  .tb-card:hover {
    transform: translateY(-2px);
  }

  .tb-stage {
    position: relative;
    height: 92px;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background-size: cover;
    background-position: center;
    display: flex;
    align-items: flex-end;
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .tb-card.active .tb-stage {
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
    background: rgba(16, 185, 129, 0.92);
    color: #fff;
    font-size: 10.5px;
    font-weight: 600;
  }

  .tb-preview {
    width: 100%;
    color: #f4f7fc;
    display: flex;
    align-items: center;
    justify-content: center;
    position: relative;
  }

  .tb-preview.light-text {
    color: #121824;
  }

  .tb-full {
    width: 100%;
    height: 30px;
    padding-inline: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-top: 1px solid;
    backdrop-filter: blur(8px);
    position: relative;
  }

  .tb-preview.is-dock .tb-full {
    width: calc(100% - 16px);
    margin: 0 auto 5px;
    border-radius: 15px;
    border: 1px solid;
  }

  .tb-preview.is-matter .tb-full {
    width: calc(100% - 12px);
    margin: 0 auto 4px;
    border-radius: 9px;
    border: 1px solid;
  }

  .tb-preview.is-squircle .tb-full {
    width: calc(100% - 14px);
    margin: 0 auto 5px;
    border-radius: 12px;
    border: 1px solid;
  }

  .tb-preview.is-squircle .tb-slot {
    border-radius: 6px;
  }

  .tb-full.gloss {
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.34);
  }

  .tb-preview.is-left .tb-full {
    justify-content: flex-start;
  }

  .tb-apps-group {
    display: flex;
    align-items: center;
    gap: 1.5px;
  }

  .tb-tray-group {
    position: absolute;
    inset-inline-end: 8px;
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 9px;
    opacity: 0.92;
  }

  .tb-preview.is-bubbles {
    padding: 0 8px 6px;
    justify-content: space-between;
  }

  .tb-island {
    height: 28px;
    padding-inline: 7px;
    display: flex;
    align-items: center;
    gap: 1.5px;
    border: 1px solid;
    backdrop-filter: blur(8px);
    border-radius: 14px;
    font-size: 9px;
  }

  .tray-island {
    gap: 4px;
    padding-inline: 8px;
  }

  .apps-island {
    margin-inline-start: auto;
    margin-inline-end: auto;
  }

  .tb-preview.is-left .apps-island {
    margin-inline-start: 0;
  }

  .tb-slot {
    width: 20px;
    height: 21px;
    padding-bottom: 2px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    position: relative;
    flex-shrink: 0;
  }

  .tb-island .tb-slot {
    width: 19px;
    height: 20px;
    padding-bottom: 2px;
  }

  .tb-app-slot.is-active-app {
    background: rgba(255, 255, 255, 0.11);
    box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.14);
  }

  .tb-preview.light-text .tb-app-slot.is-active-app {
    background: rgba(15, 23, 42, 0.075);
    box-shadow: inset 0 0 0 0.5px rgba(15, 23, 42, 0.1);
  }

  .tb-app-slot.is-active-app::after {
    content: '';
    position: absolute;
    bottom: 1px;
    left: 50%;
    transform: translateX(-50%);
    width: 9px;
    height: 2px;
    border-radius: 999px;
    background: #60cdff;
  }

  .tb-preview.light-text .tb-app-slot.is-active-app::after {
    background: #0067c0;
  }

  .tb-app-slot.is-running-app::after {
    content: '';
    position: absolute;
    bottom: 1px;
    left: 50%;
    transform: translateX(-50%);
    width: 4px;
    height: 2px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.58);
  }

  .tb-preview.light-text .tb-app-slot.is-running-app::after {
    background: rgba(15, 23, 42, 0.44);
  }

  .tb-search-pill {
    height: 17px;
    padding-inline: 5px 6px;
    margin-inline: 1px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    background: rgba(255, 255, 255, 0.13);
    border: 1px solid rgba(255, 255, 255, 0.2);
    box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.14);
    color: rgba(248, 250, 252, 0.9);
    font-size: 7.5px;
    font-weight: 500;
    line-height: 1;
  }

  .tb-search-pill.compact {
    height: 16px;
    padding-inline: 4.5px 5.5px;
    margin-inline: 1px;
    font-size: 7px;
    gap: 2.5px;
  }

  .tb-preview.light-text .tb-search-pill {
    background: rgba(255, 255, 255, 0.82);
    border-color: rgba(15, 23, 42, 0.16);
    box-shadow: 0 1px 2px rgba(15, 23, 42, 0.07);
    color: rgba(15, 23, 42, 0.84);
  }

  .tb-search-glyph {
    display: block;
    flex-shrink: 0;
    opacity: 0.9;
  }

  .tb-search-label {
    white-space: nowrap;
  }

  .mini-chev-svg {
    display: block;
    flex-shrink: 0;
    opacity: 0.82;
  }

  .mini-lang {
    font-weight: 600;
    font-size: 8.5px;
  }

  .tb-foot {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
  }

  .tb-foot strong {
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .tb-foot span {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
