<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Settings from '@lucide/svelte/icons/settings';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { TASKBAR_INITIAL_LEFT_PREVIEW, TASKBAR_PREVIEWS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, TaskbarAlignment, TaskbarStylePreset } from '../../lib/types';
  import FluentPreviewDefs from './FluentPreviewDefs.svelte';
  import FluentPreviewIcon, { TASKBAR_APP_ICONS } from './FluentPreviewIcon.svelte';
  import ShellCustomizeModal from './ShellCustomizeModal.svelte';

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

  let customizeOpen = $state(false);
  let applyingPreset = $state(false);
  let unattachedConfirmed = $state(false);
  let applySeq = 0;
  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let xaml = $derived(store.data?.diagnostics?.xaml_styler ?? null);
  let osCompat = $derived(store.data?.os_compat ?? null);
  let xamlUnsupported = $derived(osCompat !== null && !osCompat.supports_xaml_taskbar);
  let supportsAlignment = $derived(osCompat?.supports_win11_taskbar_alignment ?? true);
  let hostSafeMode = $derived(store.safeMode);
  let safeDisabled = $derived(Boolean(pers?.xaml_styler_safe_disabled || xaml?.safe_disabled));
  let disableReason = $derived(xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null);
  let configuredPreset = $derived<TaskbarStylePreset>(pers?.taskbar_style ?? 'initial_setting');
  let xamlAppliedMatches = $derived(
    Boolean(xaml && xaml.attached_taskbar && xaml.active_taskbar_preset === configuredPreset),
  );
  let xamlHasDiagnosticError = $derived(
    Boolean(
      store.connected &&
        !hostSafeMode &&
        !safeDisabled &&
        configuredPreset !== 'initial_setting' &&
        xaml &&
        !xamlAppliedMatches &&
        (Boolean(xaml.disable_reason) || xaml.warnings.length > 0),
    ),
  );
  let xamlAttachPending = $derived(
    Boolean(
      store.connected &&
        !hostSafeMode &&
        !safeDisabled &&
        configuredPreset !== 'initial_setting' &&
        !xamlHasDiagnosticError &&
        (applyingPreset || (xaml !== null && !xamlAppliedMatches && !unattachedConfirmed)),
    ),
  );
  let xamlPresetMismatch = $derived(
    Boolean(
      store.connected &&
        !hostSafeMode &&
        !store.configSyncing &&
        !safeDisabled &&
        !applyingPreset &&
        configuredPreset !== 'initial_setting' &&
        xaml &&
        !xamlAppliedMatches &&
        (xamlHasDiagnosticError || unattachedConfirmed),
    ),
  );
  let xamlDiagnosticDetail = $derived(
    xaml?.disable_reason ??
      xaml?.warnings[0] ??
      store.l(
        'Explorer XAML taskbar styler did not attach yet. Check Diagnostics for details.',
        'لم يتصل منسّق شريط المهام مع Explorer بعد. تحقق من التشخيص لمزيد من التفاصيل.',
      ),
  );
  let activePreset = $derived.by<TaskbarStylePreset>(() => {
    if (safeDisabled) return 'initial_setting';
    if (xamlPresetMismatch && xaml && SPEC_MAP.has(xaml.active_taskbar_preset)) {
      return xaml.active_taskbar_preset as TaskbarStylePreset;
    }
    return configuredPreset;
  });

  $effect(() => {
    const preset = configuredPreset;
    const connected = store.connected;
    const safe = hostSafeMode || safeDisabled;
    const matched = xamlAppliedMatches;
    const hasErr = xamlHasDiagnosticError;
    const busyApplying = applyingPreset;

    if (!connected || safe || preset === 'initial_setting' || matched || busyApplying) {
      unattachedConfirmed = false;
      return;
    }
    if (hasErr) {
      unattachedConfirmed = true;
      return;
    }
    // Give Explorer XAML styler a brief settle window on cold connect/tab open before showing an error.
    unattachedConfirmed = false;
    const refreshTimer = setTimeout(() => {
      void store.refresh();
    }, 600);
    const confirmTimer = setTimeout(() => {
      void store.refresh().finally(() => {
        const latest = store.data?.diagnostics?.xaml_styler ?? null;
        const latestPreset = store.data?.config.themes.personalization.taskbar_style ?? 'initial_setting';
        if (
          latestPreset === preset &&
          (!latest || !latest.attached_taskbar || latest.active_taskbar_preset !== latestPreset)
        ) {
          unattachedConfirmed = true;
        }
      });
    }, 1800);
    return () => {
      clearTimeout(refreshTimer);
      clearTimeout(confirmTimer);
    };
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
    if (hostSafeMode) {
      await store.updatePersonalization(
        (p) => {
          p.taskbar_style = preset.id;
          p.taskbar_native_explorer_only = false;
        },
        store.l(
          `Saved ${preset.en} — taskbar styling will apply once Safe Mode is turned off`,
          `تم حفظ نمط ${preset.ar} — سيُطبّق شريط المهام فور إنهاء الوضع الآمن`,
        ),
        { refreshAfterMs: 250 },
      );
      return;
    }
    if (!store.connected) {
      await store.updatePersonalization(
        (p) => {
          p.taskbar_style = preset.id;
          p.taskbar_native_explorer_only = false;
        },
        store.l(`Saved ${preset.en}`, `تم حفظ ${preset.ar}`),
      );
      return;
    }
    const seq = ++applySeq;
    unattachedConfirmed = false;
    applyingPreset = preset.id !== 'initial_setting';
    try {
      const ok = await store.updatePersonalization(
        (p) => {
          p.taskbar_style = preset.id;
          p.taskbar_native_explorer_only = false;
        },
        undefined,
      );
      if (!ok || seq !== applySeq) return;
      if (preset.id === 'initial_setting') {
        await store.refresh();
        store.notify(
          store.l('Taskbar restored to Initial Setting', 'تمت إعادة شريط المهام للإعداد الافتراضي'),
        );
        return;
      }
      let live = store.data?.diagnostics?.xaml_styler ?? null;
      for (const waitMs of [220, 480, 850]) {
        await new Promise((resolve) => setTimeout(resolve, waitMs));
        if (seq !== applySeq) return;
        await store.refresh();
        if (seq !== applySeq) return;
        live = store.data?.diagnostics?.xaml_styler ?? null;
        if (
          live &&
          ((live.attached_taskbar && live.active_taskbar_preset === preset.id) ||
            live.safe_disabled ||
            Boolean(live.disable_reason) ||
            live.warnings.length > 0)
        ) {
          break;
        }
      }
      if (seq !== applySeq || store.data?.config.themes.personalization.taskbar_style !== preset.id) {
        return;
      }
      if (live?.safe_disabled || live?.disable_reason) {
        unattachedConfirmed = true;
        const reason = live.disable_reason ?? store.l('XAML styler paused', 'منسّق XAML متوقف');
        store.notify(
          store.l(
            `Saved ${preset.en}, but taskbar styling could not apply: ${reason}`,
            `تم حفظ ${preset.ar}، لكن تعذر تطبيق النمط: ${reason}`,
          ),
        );
      } else if (live && live.attached_taskbar && live.active_taskbar_preset === preset.id) {
        unattachedConfirmed = false;
        store.notify(
          store.l(`Taskbar style applied: ${preset.en}`, `تم تطبيق نمط شريط المهام: ${preset.ar}`),
        );
      } else if (live && live.warnings.length > 0) {
        unattachedConfirmed = true;
        store.notify(
          store.l(
            `Saved ${preset.en}, but Explorer styler reported: ${live.warnings[0]}`,
            `تم حفظ ${preset.ar}، لكن منسّق Explorer أبلغ عن: ${live.warnings[0]}`,
          ),
        );
      } else {
        unattachedConfirmed = true;
        store.notify(
          store.l(
            `Saved ${preset.en} — Explorer XAML styler did not attach yet (check Diagnostics)`,
            `تم حفظ ${preset.ar} — لم يتصل منسّق شريط المهام بعد (تحقق من التشخيص)`,
          ),
        );
      }
    } finally {
      if (seq === applySeq) {
        applyingPreset = false;
      }
    }
  }

  function canCustomizePreset(preset: TaskbarVisualSpec): boolean {
    if (preset.id === 'initial_setting') return false;
    const op = preset.supportsCustomOpacity ?? preset.id !== 'transparent_clear';
    const tn = preset.supportsCustomTint ?? preset.id !== 'transparent_clear';
    return op || tn;
  }

  function openCustomize(ev: MouseEvent) {
    ev.stopPropagation();
    customizeOpen = true;
  }

  function handleOpacityChange(pct: number, immediate: boolean) {
    void store.updatePersonalization(
      (p) => {
        p.taskbar_opacity_pct = pct;
      },
      undefined,
      { debounceMs: immediate ? 0 : 40 },
    );
  }

  function handleTintChange(rgb: number | null, immediate: boolean) {
    void store.updatePersonalization(
      (p) => {
        p.taskbar_tint_rgb = rgb;
      },
      undefined,
      { debounceMs: immediate ? 0 : 45 },
    );
  }

  function resetCustomizeDefaults() {
    void store.updatePersonalization(
      (p) => {
        p.taskbar_opacity_pct = 82;
        p.taskbar_tint_rgb = null;
      },
      store.l('Reset taskbar opacity & tint to defaults', 'تمت إعادة شفافية ولون شريط المهام للافتراضي'),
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
        <strong>{store.l('Windows 11 22H2+ Required for XAML Taskbar Styling', 'تنسيق شريط المهام XAML يتطلب ويندوز 11 إصدار 22H2 أو أحدث')}</strong>
        <p>
          {osCompat?.xaml_unsupported_notice ??
            store.l(
              'Native XAML Taskbar presets are unavailable on this Windows build. Desktop Boxes, Wallpapers, Cursors, Icon Styles, and Widgets work normally.',
              'أنماط شريط المهام XAML غير مدعومة على هذا الإصدار من ويندوز. الصناديق والخلفيات والمؤشرات وأنماط الأيقونات والأدوات تعمل بشكل طبيعي.',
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
        <strong>{store.l('Taskbar Styling Paused by Safe Mode', 'تنسيق شريط المهام متوقف بسبب الوضع الآمن')}</strong>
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
        <strong>{store.l('Taskbar Style Not Yet Applied', 'لم يُطبّق نمط شريط المهام بعد')}</strong>
        <p>{xamlDiagnosticDetail}</p>
      </div>
    </div>
    <button type="button" class="btn btn-sm" onclick={() => store.selectTab('diagnostics')}>
      <span>{store.l('Open Diagnostics', 'فتح التشخيص')}</span>
    </button>
  </section>
{:else if xamlAttachPending}
  <section class="compat-banner" role="status">
    <div class="compat-left">
      <span class="sync-dot" aria-hidden="true"></span>
      <div>
        <strong>{store.l('Applying taskbar style...', 'جارٍ تطبيق نمط شريط المهام...')}</strong>
        <p>
          {store.l(
            'Connecting to the Windows 11 Explorer taskbar.',
            'جارٍ الاتصال بشريط مهام ويندوز 11.',
          )}
        </p>
      </div>
    </div>
  </section>
{/if}

<section class="controls-bar glass-panel">
  <div class="ctrl-row">
    {#if supportsAlignment}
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
    {/if}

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

<section class="tb-list" aria-label={store.l('Taskbar presets', 'أنماط شريط المهام')}>
  {#each presets as preset, index (preset.id)}
    {@const isActive = activePreset === preset.id}
    {@const shotSrc = getPreviewScreenshot(preset.id)}
    {@const alignLeftShot = preset.id === 'initial_setting' && alignment === 'left'}
    {@const customizable = canCustomizePreset(preset)}
    {#if index > 0}
      <div class="tb-divider" role="separator" aria-hidden="true"></div>
    {/if}
    <div
      class="tb-card"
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
      <div class="tb-card-head">
        <div class="tb-title-group">
          <strong>{store.l(preset.en, preset.ar)}</strong>
        </div>

        <div class="tb-badges">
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

      <div class="tb-stage-wrap">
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
      </div>
    </div>
  {/each}
</section>

<ShellCustomizeModal
  open={customizeOpen && Boolean(activePresetSpec && canCustomizePreset(activePresetSpec))}
  kind="taskbar"
  presetId={activePreset}
  presetName={activePresetSpec ? store.l(activePresetSpec.en, activePresetSpec.ar) : activePreset}
  {opacityPct}
  {tintRgb}
  supportsOpacity={opacitySupported}
  supportsTint={tintSupported}
  {alignment}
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

  .sync-dot {
    width: 8px;
    height: 8px;
    margin-top: 5px;
    border-radius: 50%;
    background: var(--accent-bright);
    flex-shrink: 0;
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
    padding: 14px 20px;
  }

  .ctrl-row {
    display: flex;
    align-items: center;
    gap: 12px 20px;
    flex-wrap: wrap;
  }

  .ctrl-item {
    display: inline-flex;
    align-items: center;
    gap: 14px;
  }

  .ctrl-label {
    font-size: var(--text-base);
    font-weight: 560;
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
  }

  .toggle-cell {
    margin-inline-start: auto;
    display: inline-flex;
    align-items: center;
  }

  /* Single-column spacious vertical Taskbar showcase with subtle dividers */
  .tb-list {
    display: flex;
    flex-direction: column;
    gap: 0;
  }

  .tb-divider {
    height: 1px;
    margin: 16px 8px;
    background: linear-gradient(
      90deg,
      transparent 0%,
      var(--hairline) 10%,
      var(--border-subtle) 50%,
      var(--hairline) 90%,
      transparent 100%
    );
  }

  .tb-card {
    display: flex;
    flex-direction: column;
    width: 100%;
    padding: 0;
    overflow: hidden;
    text-align: start;
    cursor: pointer;
    border-radius: 16px;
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
    transform: translateY(-1.5px);
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-card-hover);
  }

  .tb-card:active {
    transform: translateY(0) scale(0.996);
  }

  .tb-card.active {
    background: var(--surface-interactive);
    border-color: var(--accent-bright);
    box-shadow:
      0 0 0 1px var(--accent-bright),
      var(--shadow-card);
  }

  .tb-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 15px 20px 12px;
    min-width: 0;
  }

  .tb-title-group {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .tb-title-group strong {
    font-size: 17px;
    font-weight: 620;
    color: var(--text-primary);
    letter-spacing: -0.015em;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tb-stage-wrap {
    padding: 0 16px 16px;
  }

  /* Full-width native 1920x100 Windows 11 taskbar strip showing Weather + Centered Icons + System Tray */
  .tb-stage {
    position: relative;
    width: 100%;
    border-radius: 11px;
    overflow: hidden;
    background: #0b0d13;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.34);
  }

  :root[data-theme='light'] .tb-stage {
    border-color: rgba(15, 23, 42, 0.14);
    box-shadow: 0 4px 14px rgba(15, 23, 42, 0.1);
  }

  .tb-shot {
    display: block;
    width: 100%;
    height: auto;
    min-height: 78px;
    object-fit: cover;
    object-position: center bottom;
    transform: translateZ(0);
    transition: transform 280ms var(--ease-smooth);
  }

  .tb-shot.align-left {
    object-position: left bottom;
  }

  .tb-card:hover .tb-shot {
    transform: scale(1.01) translateZ(0);
  }

  .tb-badges {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    flex-shrink: 0;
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

  .active-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 13px;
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
    padding: 5px 13px;
    border-radius: var(--radius-pill);
    background: var(--status-danger-bg);
    border: 1px solid rgba(248, 113, 113, 0.35);
    color: var(--status-danger);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
  }

  /* Fallback renderer for any future unmapped preset */
  .tb-fallback {
    height: 82px;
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
    .toggle-cell {
      margin-inline-start: 0;
    }
  }
</style>
