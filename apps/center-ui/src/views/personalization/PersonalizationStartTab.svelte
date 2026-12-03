<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Info from '@lucide/svelte/icons/info';
  import Play from '@lucide/svelte/icons/play';
  import { store } from '../../lib/store.svelte';
  import type { StartMenuStylePreset } from '../../lib/types';

  interface StartPresetMeta {
    id: StartMenuStylePreset;
    en: string;
    ar: string;
    layout: 'initial' | 'stacked' | 'no_rec' | 'down_aero' | 'everblush' | 'fluent2' | 'sbs' | 'sbs_rev' | 'sbs_min' | 'uni';
    bg: string;
    border: string;
    accent: string;
  }

  const PRESETS: StartPresetMeta[] = [
    { id: 'initial_setting', en: 'Initial Setting', ar: 'الإعداد الافتراضي', layout: 'initial', bg: 'rgba(26,30,40,0.92)', border: 'rgba(255,255,255,0.14)', accent: '#38bdf8' },
    { id: 'translucent', en: 'Translucent', ar: 'شفاف زجاجي', layout: 'stacked', bg: 'rgba(18,22,30,0.68)', border: 'rgba(255,255,255,0.22)', accent: '#38bdf8' },
    { id: 'no_recommended', en: 'No Recommended Section', ar: 'بدون قسم المقترحات', layout: 'no_rec', bg: 'rgba(22,26,35,0.92)', border: 'rgba(255,255,255,0.16)', accent: '#60a5fa' },
    { id: 'down_aero', en: 'Down Aero', ar: 'أيرو سفلي', layout: 'down_aero', bg: 'linear-gradient(180deg, rgba(40,86,132,0.82), rgba(16,32,54,0.92))', border: 'rgba(180,224,255,0.52)', accent: '#60bcff' },
    { id: 'everblush', en: 'Everblush', ar: 'إيفر بلاش', layout: 'everblush', bg: '#141b1e', border: 'rgba(140,207,126,0.45)', accent: '#8ccf7e' },
    { id: 'fluent2_inspired', en: 'Fluent 2 Inspired', ar: 'مستوحى من Fluent 2', layout: 'fluent2', bg: 'rgba(28,32,42,0.94)', border: 'rgba(56,189,248,0.44)', accent: '#38bdf8' },
    { id: 'side_by_side', en: 'Side by Side', ar: 'جنباً إلى جنب', layout: 'sbs', bg: 'rgba(20,24,34,0.92)', border: 'rgba(255,255,255,0.18)', accent: '#38bdf8' },
    { id: 'side_by_side_reversal', en: 'Side by Side Reversal', ar: 'جنباً إلى جنب معكوس', layout: 'sbs_rev', bg: 'rgba(20,24,34,0.92)', border: 'rgba(255,255,255,0.18)', accent: '#a78bfa' },
    { id: 'side_by_side_minimal', en: 'Side by Side Minimal', ar: 'تقسيم بسيط', layout: 'sbs_min', bg: 'rgba(14,17,24,0.88)', border: 'rgba(255,255,255,0.1)', accent: '#94a3b8' },
    { id: 'university_menu', en: 'University Menu', ar: 'قائمة جامعية منظمة', layout: 'uni', bg: 'rgba(24,26,36,0.94)', border: 'rgba(255,255,255,0.2)', accent: '#f59e0b' },
  ];

  let pers = $derived(store.data?.config.themes.personalization ?? null);
  let activePreset = $derived<StartMenuStylePreset>(pers?.start_menu_style ?? 'initial_setting');
  let hotkey = $derived(pers?.start_menu_hotkey ?? 'Ctrl+Alt+Space');

  let previewBackdrop = $derived.by(() => {
    const activeWp = store.data?.config.wallpaper.default_image;
    const match = (store.data?.catalogs.wallpapers ?? []).find((w) => w.path === activeWp);
    return match?.thumb_url ?? store.data?.catalogs.wallpapers?.[0]?.thumb_url ?? null;
  });

  async function selectPreset(id: StartMenuStylePreset) {
    await store.updatePersonalization(
      (p) => {
        p.start_menu_style = id;
      },
      store.l(
        `Start Menu preset set to ${PRESETS.find((x) => x.id === id)?.en ?? id}`,
        `تم ضبط نمط قائمة ابدأ`,
      ),
    );
  }

  async function openStartPreview() {
    if (!store.connected) {
      store.notify(store.l('Start Engine to open Deskr Start Launcher', 'شغّل المحرك لفتح قائمة ابدأ'));
      return;
    }
    if (activePreset === 'initial_setting') {
      await selectPreset('fluent2_inspired');
    }
    await store.runIpc('OpenDeskrStartMenu');
  }
</script>

<section class="start-note sheet">
  <div class="note-body">
    <Info size={15} strokeWidth={1.7} />
    <p>
      {store.l(
        `Deskr Start presets open in under 10 ms from the Deskr Taskbar Start button or hotkey (${hotkey}), keeping the physical Win key hook-free for system stability. Select Initial Setting anytime to use native Windows Start.`,
        `تفتح أنماط قائمة ابدأ من Deskr في أقل من 10 مللي ثانية عبر زر ابدأ أو الاختصار (${hotkey}) بدون أي خطافات على مفتاح Win لضمان ثبات النظام.`,
      )}
    </p>
  </div>
  <div class="note-actions">
    <input
      type="text"
      class="hotkey-input tabular"
      value={hotkey}
      aria-label={store.l('Start Menu hotkey', 'اختصار قائمة ابدأ')}
      onchange={(e) => {
        const val = (e.currentTarget as HTMLInputElement).value.trim() || 'Ctrl+Alt+Space';
        void store.updatePersonalization((p) => {
          p.start_menu_hotkey = val;
        });
      }}
    />
    <button type="button" class="btn btn-cta btn-sm" onclick={openStartPreview}>
      <Play size={11.5} strokeWidth={2} />
      <span>{store.l('Open Start', 'فتح القائمة')}</span>
    </button>
  </div>
</section>

<section class="start-grid">
  {#each PRESETS as preset (preset.id)}
    {@const isActive = activePreset === preset.id}
    <button
      type="button"
      class="sm-card"
      class:active={isActive}
      onclick={() => selectPreset(preset.id)}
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
          class:wide={preset.layout === 'sbs' || preset.layout === 'sbs_rev' || preset.layout === 'sbs_min' || preset.layout === 'uni'}
          class:compact={preset.layout === 'no_rec'}
          style:background={preset.bg}
          style:border-color={preset.border}
        >
          {#if preset.layout !== 'down_aero'}
            <div class="m-search" style:border-color={preset.accent}></div>
          {/if}

          {#if preset.layout === 'sbs' || preset.layout === 'sbs_min'}
            <div class="m-split">
              <div class="m-dots">{#each Array(8) as _}<span class="m-tile"></span>{/each}</div>
              <div class="m-list">{#each Array(4) as _}<span class="m-row"></span>{/each}</div>
            </div>
          {:else if preset.layout === 'sbs_rev'}
            <div class="m-split">
              <div class="m-list">{#each Array(4) as _}<span class="m-row"></span>{/each}</div>
              <div class="m-dots">{#each Array(8) as _}<span class="m-tile"></span>{/each}</div>
            </div>
          {:else if preset.layout === 'uni'}
            <div class="m-uni">
              <div class="m-rail">{#each Array(4) as _}<span class="m-rail-item"></span>{/each}</div>
              <div class="m-dots">{#each Array(8) as _}<span class="m-tile"></span>{/each}</div>
              <div class="m-list">{#each Array(4) as _}<span class="m-row"></span>{/each}</div>
            </div>
          {:else}
            <div class="m-dots six">{#each Array(12) as _}<span class="m-tile"></span>{/each}</div>
            {#if preset.layout !== 'no_rec'}
              <div class="m-rec">{#each Array(4) as _}<span class="m-row"></span>{/each}</div>
            {/if}
          {/if}

          {#if preset.layout === 'down_aero'}
            <div class="m-search" style:border-color={preset.accent}></div>
          {/if}

          <div class="m-foot">
            <span class="m-user"></span>
            <span class="m-pwr" style:background={preset.accent}></span>
          </div>
        </div>
      </div>

      <span class="sm-label">{store.l(preset.en, preset.ar)}</span>
    </button>
  {/each}
</section>

<style>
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

  .note-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .hotkey-input {
    width: 132px;
    height: 30px;
    padding-inline: 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
  }

  .start-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(195px, 1fr));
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
    width: 72%;
    height: 84%;
    border-radius: 8px;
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

  .mini-start-panel.compact {
    height: 68%;
  }

  .m-search {
    height: 7px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.32);
    border: 1px solid;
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

  .m-uni {
    display: grid;
    grid-template-columns: 0.42fr 1fr 0.85fr;
    gap: 5px;
    flex: 1;
  }

  .m-rail {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 3px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.08);
  }

  .m-rail-item {
    height: 5px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.26);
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

  .sm-label {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
    padding-inline: 2px;
  }
</style>
