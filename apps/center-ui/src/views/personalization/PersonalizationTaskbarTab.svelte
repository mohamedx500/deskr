<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Eye from '@lucide/svelte/icons/eye';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import SegmentedControl from '../../components/ui/SegmentedControl.svelte';
  import Toggle from '../../components/ui/Toggle.svelte';
  import { store } from '../../lib/store.svelte';
  import type { TaskbarAlignment, TaskbarStylePreset } from '../../lib/types';

  interface TaskbarPresetMeta {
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
  }

  const PRESETS: TaskbarPresetMeta[] = [
    { id: 'initial_setting', en: 'Initial Setting', ar: 'الإعداد الافتراضي', descEn: 'Native Windows 11 Explorer taskbar untouched', descAr: 'شريط مهام ويندوز 11 الأصلي بدون تغيير', kind: 'initial', barBg: 'rgba(24, 28, 38, 0.9)', barBorder: 'rgba(255,255,255,0.12)' },
    { id: 'transparent_clear', en: 'Transparent · Clear', ar: 'شفاف · نقي', descEn: 'Crystal-clear full-width glass bar', descAr: 'شريط زجاجي شفاف بالكامل', kind: 'bar', barBg: 'rgba(16, 20, 28, 0.18)', barBorder: 'rgba(255,255,255,0.16)' },
    { id: 'transparent_accented', en: 'Transparent · Accented', ar: 'شفاف · ملون', descEn: 'Translucent tint matched to accent color', descAr: 'شفافية متناغمة مع لون التمييز', kind: 'bar', barBg: 'rgba(56, 189, 248, 0.34)', barBorder: 'rgba(255,255,255,0.22)' },
    { id: 'transparent_black', en: 'Transparent · Black', ar: 'شفاف · أسود', descEn: 'Smoked dark obsidian translucent strip', descAr: 'شريط داكن شفاف عالي التباين', kind: 'bar', barBg: 'rgba(8, 10, 14, 0.56)', barBorder: 'rgba(255,255,255,0.14)' },
    { id: 'transparent_white', en: 'Transparent · White', ar: 'شفاف · أبيض', descEn: 'Airy frost white translucent strip', descAr: 'شريط أبيض ثلجي شفاف', kind: 'bar', barBg: 'rgba(244, 247, 252, 0.62)', barBorder: 'rgba(15,23,42,0.16)', lightText: true },
    { id: 'acrylic_clear', en: 'Acrylic · Clear', ar: 'أكريليك · نقي', descEn: 'Frosted Direct2D acrylic sheen', descAr: 'ملمس أكريليك ضبابي ناعم', kind: 'bar', barBg: 'rgba(26, 31, 42, 0.64)', barBorder: 'rgba(255,255,255,0.22)', gloss: true },
    { id: 'acrylic_accented', en: 'Acrylic · Accented', ar: 'أكريليك · ملون', descEn: 'Frosted accent-infused acrylic bar', descAr: 'شريط أكريليك متلون بلون النظام', kind: 'bar', barBg: 'rgba(37, 99, 235, 0.68)', barBorder: 'rgba(255,255,255,0.26)', gloss: true },
    { id: 'acrylic_black', en: 'Acrylic · Black', ar: 'أكريليك · أسود', descEn: 'Deep velvet dark acrylic surface', descAr: 'سطح أكريليك أسود عميق', kind: 'bar', barBg: 'rgba(12, 15, 22, 0.84)', barBorder: 'rgba(255,255,255,0.18)', gloss: true },
    { id: 'acrylic_white', en: 'Acrylic · White', ar: 'أكريليك · أبيض', descEn: 'Bright porcelain frosted acrylic bar', descAr: 'أكريليك أبيض مشرق ومصقول', kind: 'bar', barBg: 'rgba(246, 248, 252, 0.86)', barBorder: 'rgba(15,23,42,0.18)', lightText: true, gloss: true },
    { id: 'window_glass', en: 'Window Glass', ar: 'زجاج النوافذ', descEn: 'Luminous Aero glass with top bevel highlight', descAr: 'زجاج لامع مستوحى من Aero مع إضاءة علوية', kind: 'bar', barBg: 'linear-gradient(180deg, rgba(160,215,255,0.42), rgba(26,48,74,0.74))', barBorder: 'rgba(200,234,255,0.52)', gloss: true },
    { id: 'bubbles', en: 'Bubbles', ar: 'فقاعات عائمة', descEn: 'Separated floating pills for Apps and Tray', descAr: 'كبسولات عائمة منفصلة للتطبيقات والساعة', kind: 'bubbles', barBg: 'rgba(18, 22, 32, 0.82)', barBorder: 'rgba(255,255,255,0.2)' },
    { id: 'dock_like', en: 'Dock-like', ar: 'شريط Dock عائم', descEn: 'Centered floating dock capsule with running dots', descAr: 'كبسولة Dock متمركزة مع مؤشرات التشغيل', kind: 'dock', barBg: 'rgba(18, 22, 32, 0.82)', barBorder: 'rgba(255,255,255,0.22)' },
    { id: 'matter', en: 'Matter', ar: 'ماتير المرفوع', descEn: 'Clean elevated Material floating bar', descAr: 'شريط عائم بارتفاع ناعم وتصميم حديث', kind: 'matter', barBg: 'rgba(26, 30, 40, 0.9)', barBorder: 'rgba(255,255,255,0.18)' },
    { id: 'squircle', en: 'Squircle', ar: 'سكويركل فائق', descEn: 'Continuous super-ellipse bar & icon plates', descAr: 'منحنيات سكويركل ناعمة للشريط والأيقونات', kind: 'squircle', barBg: 'rgba(18, 22, 32, 0.85)', barBorder: 'rgba(255,255,255,0.22)' },
  ];

  const TINT_SWATCHES: Array<{ rgb: number | null; label: string; color: string }> = [
    { rgb: null, label: 'Auto', color: 'conic-gradient(#38bdf8, #a855f7, #f43f5e, #38bdf8)' },
    { rgb: 0x0f172a, label: 'Slate', color: '#0f172a' },
    { rgb: 0x1d4ed8, label: 'Cobalt', color: '#1d4ed8' },
    { rgb: 0x0f766e, label: 'Teal', color: '#0f766e' },
    { rgb: 0x7c3aed, label: 'Violet', color: '#7c3aed' },
    { rgb: 0xbe123c, label: 'Crimson', color: '#be123c' },
  ];

  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let activePreset = $derived<TaskbarStylePreset>(pers?.taskbar_style ?? 'initial_setting');
  let opacityPct = $derived(pers?.taskbar_opacity_pct ?? 82);
  let nativeOnly = $derived(pers?.taskbar_native_explorer_only ?? false);
  let alignment = $derived<TaskbarAlignment>(pers?.taskbar_alignment ?? 'center');

  let previewBackdrop = $derived.by(() => {
    const activeWp = store.data?.config.wallpaper.default_image;
    const match = (store.data?.catalogs.wallpapers ?? []).find((w) => w.path === activeWp);
    return match?.thumb_url ?? store.data?.catalogs.wallpapers?.[0]?.thumb_url ?? null;
  });

  async function selectPreset(id: TaskbarStylePreset) {
    await store.updatePersonalization(
      (p) => {
        p.taskbar_style = id;
        if (id === 'initial_setting') {
          p.taskbar_native_explorer_only = false;
        }
      },
      store.l(
        `Taskbar style set to ${PRESETS.find((x) => x.id === id)?.en ?? id}`,
        `تم ضبط نمط شريط المهام`,
      ),
    );
  }

  async function peekNativeTray() {
    if (!store.connected) {
      store.notify(store.l('Start Engine to peek native Windows tray', 'شغّل المحرك لإظهار صينية النظام الأصلية'));
      return;
    }
    await store.runIpc(
      'TogglePeekNativeTray',
      store.l('Toggled Native Windows Tray visibility', 'تم تبديل إظهار صينية النظام الأصلية'),
    );
  }
</script>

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

    <div class="ctrl-item">
      <span class="ctrl-label">
        {store.l('Opacity', 'الشفافية')}
        <strong class="tabular">{opacityPct}%</strong>
      </span>
      <input
        type="range"
        min="25"
        max="100"
        step="1"
        value={opacityPct}
        aria-label={store.l('Taskbar opacity', 'شفافية شريط المهام')}
        oninput={(e) => {
          const v = Number((e.currentTarget as HTMLInputElement).value);
          void store.updatePersonalization((p) => {
            p.taskbar_opacity_pct = v;
          });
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
  </div>

  <div class="ctrl-row split">
    <div class="toggle-group">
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

      <div class="toggle-cell">
        <Toggle
          checked={nativeOnly}
          label={store.l('Native Explorer Only', 'شريط ويندوز الأصلي فقط')}
          onchange={(checked) =>
            store.updatePersonalization((p) => {
              p.taskbar_native_explorer_only = checked;
            })}
        />
      </div>
    </div>

    <div class="tray-actions">
      <button type="button" class="btn btn-sm" onclick={peekNativeTray}>
        <Eye size={13} strokeWidth={1.7} />
        <span>{store.l('Peek Native Tray', 'إظهار صينية النظام')}</span>
      </button>
    </div>
  </div>

  <div class="guard-note">
    <ShieldCheck size={13} strokeWidth={1.7} />
    <span>
      {store.l(
        'Zero Explorer DLL injection. Active styles include live Clock/Date, ENG/AR language badge, fullscreen auto-yield, 1-click Peek Native Tray, and guaranteed --guard crash restore.',
        'بدون أي حقن في Explorer. تتضمن الأنماط ساعة حية ومؤشر لغة ENG/AR وإخفاء تلقائي مع الألعاب واستعادة فورية عند أي إغلاق غير متوقع.',
      )}
    </span>
  </div>
</section>

<section class="tb-grid">
  {#each PRESETS as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    <button
      type="button"
      class="tb-card"
      class:active={isActive}
      onclick={() => selectPreset(preset.id)}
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

        <!-- Realistic Miniature Taskbar Strip -->
        <div
          class="tb-preview"
          class:is-bubbles={preset.kind === 'bubbles'}
          class:is-dock={preset.kind === 'dock'}
          class:is-matter={preset.kind === 'matter'}
          class:is-squircle={preset.kind === 'squircle'}
          class:is-left={alignment === 'left'}
          class:light-text={preset.lightText}
        >
          {#if preset.kind === 'bubbles' || preset.kind === 'dock' || preset.kind === 'squircle'}
            <div
              class="tb-island apps-island"
              style:background={preset.barBg}
              style:border-color={preset.barBorder}
            >
              <span class="mini-start"></span>
              <span class="mini-app active-app"></span>
              <span class="mini-app"></span>
              <span class="mini-app running"></span>
              <span class="mini-app"></span>
            </div>
            <div
              class="tb-island tray-island"
              style:background={preset.barBg}
              style:border-color={preset.barBorder}
            >
              <span class="mini-chev">^</span>
              <span class="mini-lang">ENG</span>
              <span class="mini-clk tabular">2:47</span>
            </div>
          {:else}
            <div
              class="tb-full"
              class:gloss={preset.gloss}
              style:background={preset.barBg}
              style:border-color={preset.barBorder}
            >
              <div class="tb-apps-group">
                <span class="mini-start"></span>
                <span class="mini-app active-app"></span>
                <span class="mini-app"></span>
                <span class="mini-app running"></span>
                <span class="mini-app"></span>
              </div>
              <div class="tb-tray-group">
                <span class="mini-chev">^</span>
                <span class="mini-lang">ENG</span>
                <span class="mini-clk tabular">2:47</span>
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

  .ctrl-row.split {
    justify-content: space-between;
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

  .toggle-group {
    display: flex;
    align-items: center;
    gap: 18px;
    flex-wrap: wrap;
  }

  .toggle-cell {
    min-width: 175px;
  }

  .guard-note {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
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
    height: 28px;
    padding-inline: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-top: 1px solid;
    backdrop-filter: blur(8px);
    position: relative;
  }

  .tb-preview.is-matter .tb-full {
    width: calc(100% - 14px);
    margin: 0 auto 6px;
    border-radius: 9px;
    border: 1px solid;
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
    gap: 6px;
  }

  .tb-tray-group {
    position: absolute;
    inset-inline-end: 8px;
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 9px;
    opacity: 0.9;
  }

  .tb-preview.is-bubbles,
  .tb-preview.is-dock,
  .tb-preview.is-squircle {
    padding: 0 8px 6px;
    justify-content: space-between;
  }

  .tb-island {
    height: 26px;
    padding-inline: 9px;
    display: flex;
    align-items: center;
    gap: 5px;
    border: 1px solid;
    backdrop-filter: blur(8px);
    border-radius: 13px;
    font-size: 9px;
  }

  .tb-preview.is-dock .tb-island {
    border-radius: 11px;
  }

  .tb-preview.is-squircle .tb-island {
    border-radius: 9px;
  }

  .apps-island {
    margin-inline-start: auto;
    margin-inline-end: auto;
  }

  .tb-preview.is-left .apps-island {
    margin-inline-start: 0;
  }

  .mini-start {
    width: 11px;
    height: 11px;
    border-radius: 2px;
    background: var(--accent-bright);
  }

  .mini-app {
    width: 11px;
    height: 11px;
    border-radius: 3px;
    background: currentColor;
    opacity: 0.72;
    position: relative;
  }

  .mini-app.active-app {
    opacity: 1;
    box-shadow: 0 4px 0 -1px var(--accent-bright);
  }

  .mini-app.running::after {
    content: '';
    position: absolute;
    bottom: -4px;
    left: 3px;
    width: 5px;
    height: 2px;
    border-radius: 2px;
    background: currentColor;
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
