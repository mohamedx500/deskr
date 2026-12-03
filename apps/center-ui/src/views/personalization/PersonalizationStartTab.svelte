<script lang="ts">
  import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
  import Check from '@lucide/svelte/icons/check';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import { store } from '../../lib/store.svelte';
  import type { ShellPresetMetaDto, StartMenuStylePreset } from '../../lib/types';

  interface StartVisualSpec {
    id: StartMenuStylePreset;
    en: string;
    ar: string;
    descEn: string;
    descAr: string;
    layout: 'initial' | 'stacked' | 'no_rec' | 'down_aero' | 'everblush' | 'fluent2' | 'compact' | 'pinned_focus' | 'sbs';
    bg: string;
    border: string;
    accent: string;
  }

  const VISUAL_SPECS: StartVisualSpec[] = [
    { id: 'initial_setting', en: 'Initial Setting', ar: 'الإعداد الافتراضي', descEn: 'Native Windows 11 Start Menu untouched', descAr: 'قائمة ابدأ الأصلية في ويندوز 11 بدون تغيير', layout: 'initial', bg: 'rgba(26,30,40,0.92)', border: 'rgba(255,255,255,0.14)', accent: '#38bdf8' },
    { id: 'translucent', en: 'Translucent', ar: 'شفاف زجاجي', descEn: 'Airy frosted HostBackdrop glass Start Menu with soft rounded corners', descAr: 'قائمة ابدأ زجاجية شفافة بحواف مستديرة ناعمة', layout: 'stacked', bg: 'rgba(18,22,30,0.62)', border: 'rgba(255,255,255,0.24)', accent: '#38bdf8' },
    { id: 'no_recommended', en: 'No Recommended Section', ar: 'بدون قسم المقترحات', descEn: 'Cleanly hides the Recommended suggestions block from native Start', descAr: 'يُخفي قسم المقترحات بالكامل من قائمة ابدأ الأصلية', layout: 'no_rec', bg: 'rgba(22,26,35,0.92)', border: 'rgba(255,255,255,0.16)', accent: '#60a5fa' },
    { id: 'down_aero', en: 'Down Aero', ar: 'أيرو زجاجي', descEn: 'Luminous Aero blue-tinted glass surface with bright specular frame', descAr: 'واجهة زجاجية زرقاء لامعة مستوحاة من Windows Aero', layout: 'down_aero', bg: 'linear-gradient(180deg, rgba(40,86,132,0.82), rgba(16,32,54,0.92))', border: 'rgba(180,224,255,0.58)', accent: '#60bcff' },
    { id: 'everblush', en: 'Everblush', ar: 'إيفر بلاش', descEn: 'Deep charcoal Everblush palette (#141B1E) with mint hairline accent', descAr: 'ألوان Everblush الداكنة الأنيقة مع إطار نعناعي ناعم', layout: 'everblush', bg: '#141b1e', border: 'rgba(140,207,126,0.52)', accent: '#8ccf7e' },
    { id: 'fluent2_inspired', en: 'Fluent 2 Inspired', ar: 'مستوحى من Fluent 2', descEn: 'High-luminosity WinUI acrylic surface with accent rim and pill search', descAr: 'أكريليك Fluent 2 حديث مع إطار بلون التمييز وبحث مستدير', layout: 'fluent2', bg: 'rgba(28,32,42,0.94)', border: 'rgba(56,189,248,0.48)', accent: '#38bdf8' },
    { id: 'minimal_compact', en: 'Minimal / Compact', ar: 'مضغوط وبسيط', descEn: 'Streamlined compact Start Menu hiding Recommended and companion toggle', descAr: 'قائمة ابدأ مدمجة وأنيقة بدون المقترحات أو اللوح الجانبي', layout: 'compact', bg: 'rgba(18,22,32,0.82)', border: 'rgba(255,255,255,0.2)', accent: '#94a3b8' },
    { id: 'clean_pinned_focus', en: 'Clean Pinned Focus', ar: 'تركيز التطبيقات المثبتة', descEn: 'Distraction-free launcher showing Pinned apps & search without clutter', descAr: 'مظهر نقي يبرز التطبيقات المثبتة والبحث دون تشتيت', layout: 'pinned_focus', bg: 'rgba(20,24,34,0.86)', border: 'rgba(255,255,255,0.22)', accent: '#38bdf8' },
    { id: 'side_by_side', en: 'Side by Side', ar: 'جنباً إلى جنب', descEn: 'Classic Windows 11 22H2–24H2 wide split layout', descAr: 'تخطيط مقسّم واسع لإصدارات 22H2-24H2', layout: 'sbs', bg: 'rgba(20,24,34,0.92)', border: 'rgba(255,255,255,0.18)', accent: '#38bdf8' },
  ];

  const SPEC_MAP = new Map<string, StartVisualSpec>(VISUAL_SPECS.map((s) => [s.id, s]));

  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let xaml = $derived(store.data?.diagnostics?.xaml_styler ?? null);
  let activePreset = $derived<StartMenuStylePreset>(pers?.start_menu_style ?? 'initial_setting');
  let osBuildNum = $derived(xaml?.os_build_number || store.data?.os_build_number || 0);
  let safeDisabled = $derived(Boolean(pers?.xaml_styler_safe_disabled || xaml?.safe_disabled));
  let disableReason = $derived(xaml?.disable_reason ?? pers?.xaml_styler_disable_reason ?? null);

  // Strictly build-gated from `assets/shell_styles/profiles.json` (zero non-working presets shown).
  let presets = $derived.by(() => {
    const catalog: ShellPresetMetaDto[] = store.data?.start_menu_presets ?? [];
    if (catalog.length > 0) {
      return catalog
        .map((entry) => {
          const spec = SPEC_MAP.get(entry.id);
          if (!spec) return null;
          return {
            ...spec,
            en: entry.name_en || spec.en,
            ar: entry.name_ar || spec.ar,
            descEn: entry.desc_en || spec.descEn,
            descAr: entry.desc_ar || spec.descAr,
          };
        })
        .filter((x): x is StartVisualSpec => x !== null);
    }
    return VISUAL_SPECS.filter((s) => s.id !== 'side_by_side');
  });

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
{/if}

<section class="start-note sheet">
  <div class="note-body">
    <ShieldCheck size={15} strokeWidth={1.7} />
    <p>
      {store.l(
        `Styles the real Windows 11 Start Menu directly when you press the Win key or Taskbar Start button — zero fake launchers. Presets below are verified for your OS build${osBuildNum ? ` (Build ${osBuildNum})` : ''} with instant Initial Setting revert.`,
        `ينسّق قائمة ابدأ الأصلية في ويندوز 11 مباشرة عند الضغط على مفتاح Win أو زر ابدأ — بدون قوائم بديلة. الأنماط أدناه متوافقة ومختبرة لإصدار نظامك${osBuildNum ? ` (Build ${osBuildNum})` : ''} مع استعادة فورية.`,
      )}
    </p>
  </div>
  {#if activePreset !== 'initial_setting'}
    <button
      type="button"
      class="btn btn-ghost btn-sm"
      onclick={() => selectPreset(VISUAL_SPECS[0])}
    >
      <RotateCcw size={12.5} strokeWidth={1.7} />
      <span>{store.l('Initial Setting', 'الإعداد الافتراضي')}</span>
    </button>
  {/if}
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
          ? `linear-gradient(180deg, rgba(10,14,22,0.18), rgba(10,14,22,0.52)), url("${previewBackdrop}")`
          : 'linear-gradient(135deg, #1b2845, #0f172a)'}
      >
        {#if isActive}
          <span class="active-pill">
            <Check size={11} strokeWidth={2.5} />
          </span>
        {/if}

        <div
          class="mini-start-panel"
          class:wide={preset.layout === 'sbs'}
          class:narrow={preset.layout === 'compact'}
          class:compact={preset.layout === 'no_rec' || preset.layout === 'compact' || preset.layout === 'pinned_focus'}
          class:pill-search={preset.layout === 'fluent2'}
          style:background={preset.bg}
          style:border-color={preset.border}
        >
          <div class="m-search" style:border-color={preset.accent}></div>

          {#if preset.layout === 'sbs'}
            <div class="m-split">
              <div class="m-dots">{#each Array(8) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
              <div class="m-list">{#each Array(4) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
            </div>
          {:else if preset.layout === 'pinned_focus'}
            <div class="m-dots six">{#each Array(18) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
          {:else}
            <div class="m-dots six">{#each Array(12) as _, idx (idx)}<span class="m-tile"></span>{/each}</div>
            {#if preset.layout !== 'no_rec' && preset.layout !== 'compact'}
              <div class="m-rec">{#each Array(4) as _, idx (idx)}<span class="m-row"></span>{/each}</div>
            {/if}
          {/if}

          <div class="m-foot">
            <span class="m-user"></span>
            <span class="m-pwr" style:background={preset.accent}></span>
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

  .start-note {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 13px 16px;
    border-radius: var(--radius-lg);
    flex-wrap: wrap;
  }

  .note-body {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    min-width: 240px;
    color: var(--text-secondary);
    font-size: var(--text-xs);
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
    inset-inline-end: 8px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(16, 185, 129, 0.94);
    color: #fff;
  }

  .mini-start-panel {
    width: 74%;
    height: 84%;
    border-radius: 9px;
    border: 1px solid;
    padding: 7px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    backdrop-filter: blur(8px);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.42);
  }

  .mini-start-panel.wide {
    width: 88%;
  }

  .mini-start-panel.narrow {
    width: 60%;
  }

  .mini-start-panel.compact {
    height: 70%;
  }

  .m-search {
    height: 7px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.32);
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
    background: rgba(255, 255, 255, 0.24);
  }

  .m-rec {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 3px;
  }

  .m-split {
    display: grid;
    grid-template-columns: 1.15fr 1fr;
    gap: 6px;
    flex: 1;
  }

  .m-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .m-row {
    height: 6px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.16);
  }

  .m-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 3px;
    border-top: 1px solid rgba(255, 255, 255, 0.1);
  }

  .m-user {
    width: 26px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.35);
  }

  .m-pwr {
    width: 8px;
    height: 5px;
    border-radius: 3px;
  }

  .sm-foot {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
  }

  .sm-foot strong {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .sm-foot span {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.35;
  }
</style>
