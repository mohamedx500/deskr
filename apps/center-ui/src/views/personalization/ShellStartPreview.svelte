<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import FileText from '@lucide/svelte/icons/file-text';
  import Power from '@lucide/svelte/icons/power';
  import Search from '@lucide/svelte/icons/search';
  import User from '@lucide/svelte/icons/user';
  import { DESKTOP_PREVIEW_ICONS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { StartMenuStylePreset } from '../../lib/types';
  import type { LiveSurfaceStyle } from './ShellTaskbarPreview.svelte';

  interface Props {
    presetId: StartMenuStylePreset;
    surface: LiveSurfaceStyle;
  }

  let { presetId, surface }: Props = $props();

  const [edge, storeApp, terminal, settings, notepad, photos, calculator, vscode] =
    DESKTOP_PREVIEW_ICONS;

  interface AppTile {
    id: string;
    labelEn: string;
    labelAr: string;
    src?: string;
    svg?: 'explorer' | 'mail' | 'clock' | 'calendar';
  }

  const PINNED_12: AppTile[] = [
    { id: 'edge', labelEn: 'Edge', labelAr: 'إيدج', src: edge.src },
    { id: 'mail', labelEn: 'Outlook', labelAr: 'البريد', svg: 'mail' },
    { id: 'store', labelEn: 'Store', labelAr: 'المتجر', src: storeApp.src },
    { id: 'settings', labelEn: 'Settings', labelAr: 'الإعدادات', src: settings.src },
    { id: 'photos', labelEn: 'Photos', labelAr: 'الصور', src: photos.src },
    { id: 'explorer', labelEn: 'Explorer', labelAr: 'الملفات', svg: 'explorer' },
    { id: 'terminal', labelEn: 'Terminal', labelAr: 'الطرفية', src: terminal.src },
    { id: 'vscode', labelEn: 'VS Code', labelAr: 'الكود', src: vscode.src },
    { id: 'notepad', labelEn: 'Notepad', labelAr: 'المفكرة', src: notepad.src },
    { id: 'calc', labelEn: 'Calculator', labelAr: 'الحاسبة', src: calculator.src },
    { id: 'clock', labelEn: 'Clock', labelAr: 'الساعة', svg: 'clock' },
    { id: 'calendar', labelEn: 'Calendar', labelAr: 'التقويم', svg: 'calendar' },
  ];

  interface CategoryFolder {
    id: string;
    en: string;
    ar: string;
    items: AppTile[];
  }

  const CATEGORIES: CategoryFolder[] = [
    {
      id: 'prod',
      en: 'Productivity',
      ar: 'الإنتاجية',
      items: [PINNED_12[0], PINNED_12[1], PINNED_12[5], PINNED_12[11]],
    },
    {
      id: 'other',
      en: 'Other',
      ar: 'أخرى',
      items: [PINNED_12[2], PINNED_12[10], PINNED_12[4], PINNED_12[8]],
    },
    {
      id: 'utils',
      en: 'Utilities & Tools',
      ar: 'الأدوات',
      items: [PINNED_12[3], PINNED_12[9], PINNED_12[6], PINNED_12[5]],
    },
    {
      id: 'dev',
      en: 'Developer',
      ar: 'التطوير',
      items: [PINNED_12[6], PINNED_12[7], PINNED_12[8], PINNED_12[3]],
    },
  ];

  let spec = $derived.by(() => {
    const isSideBySide =
      presetId === 'side_by_side' ||
      presetId === 'side_by_side_reversal' ||
      presetId === 'side_by_side_minimal';
    const isMinimalSplit = presetId === 'side_by_side_minimal';
    const reversed = presetId === 'side_by_side_reversal' || isMinimalSplit;
    const isCompactCard = presetId === 'university_menu' || presetId === 'down_aero';
    const showRecent =
      presetId === 'translucent' ||
      presetId === 'liquid_glass' ||
      presetId === 'everblush' ||
      presetId === 'fluent2_inspired' ||
      presetId === 'side_by_side' ||
      presetId === 'side_by_side_reversal';
    const showCategories =
      presetId !== 'clean_pinned_focus' && presetId !== 'minimal_compact';
    const radiusPx =
      presetId === 'liquid_glass'
        ? 20
        : presetId === 'university_menu'
          ? 8
          : presetId === 'down_aero'
            ? 11
            : 13;
    const searchRadius =
      presetId === 'university_menu' || presetId === 'down_aero' ? '7px' : '999px';
    const isEverblush = presetId === 'everblush';
    const isDownAero = presetId === 'down_aero';
    const isFluent2 = presetId === 'fluent2_inspired';

    return {
      isSideBySide,
      isMinimalSplit,
      reversed,
      isCompactCard,
      showRecent,
      showCategories,
      radiusPx,
      searchRadius,
      isEverblush,
      isDownAero,
      isFluent2,
    };
  });
</script>

{#snippet appGlyph(app: AppTile, size: number)}
  {#if app.src}
    <img src={app.src} alt="" width={size} height={size} decoding="async" draggable="false" />
  {:else if app.svg === 'explorer'}
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M3 6.5A2.5 2.5 0 0 1 5.5 4h3.6c.7 0 1.3.3 1.8.8l1.2 1.2H18.5A2.5 2.5 0 0 1 21 8.5v1.2H3V6.5z" fill="#e5a00d" />
      <rect x="2.5" y="7.8" width="19" height="12.2" rx="2.4" fill="#fbbf24" />
      <rect x="2.5" y="10.2" width="19" height="9.8" rx="2.2" fill="#f59e0b" opacity="0.45" />
    </svg>
  {:else if app.svg === 'mail'}
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <rect x="2.5" y="5" width="19" height="14" rx="2.8" fill="#0ea5e9" />
      <path d="M3.5 7l8.5 6.2L20.5 7" fill="none" stroke="#e0f2fe" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
      <rect x="2.5" y="12.5" width="19" height="6.5" rx="2" fill="#0284c7" opacity="0.35" />
    </svg>
  {:else if app.svg === 'clock'}
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="9.5" fill="#e2e8f0" />
      <circle cx="12" cy="12" r="7.5" fill="#1e293b" />
      <path d="M12 7.5V12l3.4 2" fill="none" stroke="#38bdf8" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
      <circle cx="12" cy="12" r="1.2" fill="#f8fafc" />
    </svg>
  {:else}
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <rect x="3" y="4.5" width="18" height="16.5" rx="2.8" fill="#38bdf8" />
      <rect x="3" y="9" width="18" height="12" rx="2.2" fill="#f1f5f9" />
      <rect x="6.5" y="12" width="3" height="2.6" rx="0.6" fill="#0284c7" />
      <rect x="10.8" y="12" width="3" height="2.6" rx="0.6" fill="#94a3b8" />
      <rect x="15" y="12" width="3" height="2.6" rx="0.6" fill="#94a3b8" />
      <rect x="6.5" y="16" width="3" height="2.6" rx="0.6" fill="#94a3b8" />
      <rect x="10.8" y="16" width="3" height="2.6" rx="0.6" fill="#94a3b8" />
    </svg>
  {/if}
{/snippet}

{#snippet categoryTile(cat: CategoryFolder, miniSize: number)}
  <div class="cat-wrap">
    <div
      class="cat-box"
      style:background={surface.tileBg}
      style:border-color={surface.tileBorder}
    >
      {#each cat.items as item, idx (`${cat.id}-${item.id}-${idx}`)}
        <span class="cat-mini">
          {@render appGlyph(item, miniSize)}
        </span>
      {/each}
    </div>
    <span class="cat-label" style:color={surface.inkMuted}>{store.l(cat.en, cat.ar)}</span>
  </div>
{/snippet}

<div
  class="sm-panel"
  class:is-sbs={spec.isSideBySide}
  class:is-minimal-split={spec.isMinimalSplit}
  class:is-compact={spec.isCompactCard}
  class:is-pinned-only={!spec.showCategories}
  style:border-radius={`${spec.radiusPx}px`}
  style:background={surface.surfaceBg}
  style:border-color={surface.borderColor}
  style:backdrop-filter={surface.backdropFilter}
  style:box-shadow={surface.boxShadow}
  style:color={surface.ink}
>
  <!-- Top Fluent Search Bar -->
  <div
    class="sm-search"
    class:fluent-accent={spec.isFluent2}
    style:border-radius={spec.searchRadius}
    style:background={surface.pillBg}
    style:border-color={spec.isEverblush
      ? 'rgba(140, 207, 126, 0.32)'
      : spec.isFluent2
        ? 'rgba(96, 165, 250, 0.45)'
        : surface.pillBorder}
    style:color={surface.inkMuted}
  >
    <Search size={12.5} strokeWidth={1.9} />
    <span>{store.l('Search for apps, settings, and documents', 'ابحث عن التطبيقات والإعدادات والمستندات')}</span>
  </div>

  <!-- Main Body (matches each preset's authentic Windows 11 structure) -->
  <div class="sm-body">
    {#if spec.isSideBySide}
      <div
        class="sbs-layout"
        class:reversed={spec.reversed}
        class:minimal-split={spec.isMinimalSplit}
      >
        <div class="sbs-pinned-col">
          <div class="sec-head">
            <span class="sec-title" style:color={surface.ink}>{store.l('Pinned', 'المثبّتة')}</span>
            <span class="sec-action" style:color={surface.inkMuted}>
              <span>{store.l('Show all', 'عرض الكل')}</span>
              <ChevronDown size={10} strokeWidth={2} />
            </span>
          </div>

          <div class="app-grid" class:cols-4={spec.isMinimalSplit} class:cols-3={!spec.isMinimalSplit}>
            {#each PINNED_12.slice(0, spec.isMinimalSplit ? 8 : 6) as app (app.id)}
              <div class="app-tile">
                <span class="app-ico">{@render appGlyph(app, 23)}</span>
                <span class="app-lbl" style:color={surface.inkMuted}>{store.l(app.labelEn, app.labelAr)}</span>
              </div>
            {/each}
          </div>

          {#if spec.showRecent}
            <div class="recent-block">
              <span class="sec-title" style:color={surface.ink}>{store.l('Recent', 'الأخيرة')}</span>
              <div class="recent-item">
                <span class="recent-doc-ico" style:background={surface.tileBg} style:color={surface.ink}>
                  <FileText size={13} strokeWidth={1.7} />
                </span>
                <span class="recent-copy">
                  <span class="recent-name" style:color={surface.ink}>design_notes.md</span>
                  <span class="recent-sub" style:color={surface.inkMuted}>
                    {store.l('Today at 2:40 PM', 'اليوم 2:40 م')}
                  </span>
                </span>
              </div>
            </div>
          {/if}
        </div>

        <div class="sbs-cat-col">
          <div class="cat-grid" class:cols-1={spec.isMinimalSplit} class:cols-2={!spec.isMinimalSplit}>
            {#each CATEGORIES.slice(0, spec.isMinimalSplit ? 3 : 4) as cat (cat.id)}
              {@render categoryTile(cat, 17)}
            {/each}
          </div>
        </div>
      </div>
    {:else}
      <!-- Standard / Compact / Clean Pinned Start Menu -->
      <div class="std-section">
        <div class="sec-head">
          <span class="sec-title" style:color={surface.ink}>{store.l('Pinned', 'المثبّتة')}</span>
          <span class="sec-action" style:color={surface.inkMuted}>
            <span>{store.l('Show all', 'عرض الكل')}</span>
            <ChevronDown size={10} strokeWidth={2} />
          </span>
        </div>

        <div class="app-grid cols-6">
          {#each PINNED_12 as app (app.id)}
            <div class="app-tile">
              <span class="app-ico">{@render appGlyph(app, spec.isCompactCard ? 21 : 22)}</span>
              <span class="app-lbl" style:color={surface.inkMuted}>{store.l(app.labelEn, app.labelAr)}</span>
            </div>
          {/each}
        </div>
      </div>

      {#if spec.showRecent}
        <div class="std-section recent-inline">
          <span class="sec-title" style:color={surface.ink}>{store.l('Recent', 'الأخيرة')}</span>
          <div class="recent-item">
            <span class="recent-doc-ico" style:background={surface.tileBg} style:color={surface.ink}>
              <FileText size={13} strokeWidth={1.7} />
            </span>
            <span class="recent-copy">
              <span class="recent-name" style:color={surface.ink}>design_notes.md</span>
              <span class="recent-sub" style:color={surface.inkMuted}>
                {store.l('Today at 2:40 PM', 'اليوم 2:40 م')}
              </span>
            </span>
          </div>
        </div>
      {/if}

      {#if spec.showCategories}
        <div class="std-section">
          <div class="sec-head">
            <span class="sec-title" style:color={surface.ink}>{store.l('All', 'الكل')}</span>
            <span class="sec-action" style:color={surface.inkMuted}>
              <span>{store.l('View: Category', 'العرض: الفئات')}</span>
              <ChevronDown size={10} strokeWidth={2} />
            </span>
          </div>

          <div class="cat-grid" class:cols-3={spec.isCompactCard} class:cols-4={!spec.isCompactCard}>
            {#each CATEGORIES.slice(0, spec.isCompactCard ? 3 : 4) as cat (cat.id)}
              {@render categoryTile(cat, spec.isCompactCard ? 15 : 16)}
            {/each}
          </div>
        </div>
      {/if}
    {/if}

    <!-- Subtle native Windows 11 scrollbar track hint -->
    <span class="win-scroll-thumb" style:background={surface.pillBorder} aria-hidden="true"></span>
  </div>

  <!-- Authentic Windows 11 Start Footer -->
  <div class="sm-foot" style:border-top-color={surface.tileBorder}>
    <div class="user-row">
      <span class="user-orb" style:background={surface.ink} style:color={surface.darkInk ? '#f8fafc' : '#111318'}>
        <User size={11} strokeWidth={2.3} />
      </span>
      <span class="user-name" style:color={surface.ink}>Deskr User</span>
    </div>

    <div class="foot-actions">
      <span class="foot-ico" style:color={surface.inkMuted}>
        <FileText size={12.5} strokeWidth={1.7} />
      </span>
      <span
        class="foot-ico power-btn"
        class:aero-orb={spec.isDownAero}
        class:everblush-orb={spec.isEverblush}
        style:color={surface.ink}
        style:border-color={spec.isDownAero ? 'rgba(220, 242, 255, 0.55)' : undefined}
      >
        <Power size={12.5} strokeWidth={1.85} />
      </span>
    </div>
  </div>
</div>

<style>
  .sm-panel {
    position: relative;
    width: min(468px, 86%);
    border: 1px solid;
    padding: 15px 18px 11px;
    display: flex;
    flex-direction: column;
    gap: 13px;
    transition:
      background 75ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .sm-panel.is-sbs {
    width: min(472px, 88%);
  }

  .sm-panel.is-compact {
    width: min(414px, 80%);
    padding: 13px 16px 10px;
    gap: 11px;
  }

  .sm-panel.is-pinned-only {
    width: min(426px, 82%);
  }

  .sm-search {
    height: 29px;
    padding-inline: 12px;
    border: 1px solid;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 10.5px;
    white-space: nowrap;
    overflow: hidden;
  }

  .sm-body {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-inline-end: 6px;
  }

  .win-scroll-thumb {
    position: absolute;
    top: 4px;
    inset-inline-end: -4px;
    width: 2.5px;
    height: 76%;
    border-radius: var(--radius-pill);
    opacity: 0.55;
    pointer-events: none;
  }

  .std-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .sec-title {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: -0.005em;
  }

  .sec-action {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 9.5px;
    font-weight: 500;
  }

  /* App Grids */
  .app-grid {
    display: grid;
    gap: 9px 6px;
  }

  .app-grid.cols-6 {
    grid-template-columns: repeat(6, minmax(0, 1fr));
  }

  .app-grid.cols-4 {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }

  .app-grid.cols-3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 11px 6px;
  }

  .app-tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .app-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    filter: drop-shadow(0 1px 2px rgba(0, 0, 0, 0.25));
  }

  .app-lbl {
    font-size: 8.8px;
    font-weight: 450;
    line-height: 1.15;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Side-by-Side Split Layout */
  .sbs-layout {
    display: grid;
    grid-template-columns: 1fr 1.16fr;
    gap: 16px;
    align-items: start;
  }

  .sbs-layout.reversed {
    grid-template-columns: 1.16fr 1fr;
  }

  .sbs-layout.reversed .sbs-cat-col {
    order: -1;
  }

  .sbs-layout.minimal-split {
    grid-template-columns: 98px 1fr;
    gap: 14px;
  }

  .sbs-pinned-col {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .sbs-cat-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  /* Authentic Windows 11 2x2 Category Folder Tiles */
  .cat-grid {
    display: grid;
    gap: 10px 9px;
  }

  .cat-grid.cols-4 {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }

  .cat-grid.cols-3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  .cat-grid.cols-2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .cat-grid.cols-1 {
    grid-template-columns: 1fr;
    gap: 8px;
  }

  .cat-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .cat-box {
    width: 100%;
    aspect-ratio: 1.15 / 1;
    max-width: 96px;
    padding: 8px;
    border-radius: 9px;
    border: 1px solid;
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    grid-template-rows: repeat(2, 1fr);
    place-items: center;
    gap: 5px;
  }

  .cat-mini {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .cat-label {
    font-size: 8.6px;
    font-weight: 450;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Recent Block */
  .recent-block,
  .recent-inline {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .recent-item {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .recent-doc-ico {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .recent-copy {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.22;
  }

  .recent-name {
    font-size: 9.5px;
    font-weight: 550;
  }

  .recent-sub {
    font-size: 8.5px;
  }

  /* Native Windows 11 Footer */
  .sm-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 9px;
    border-top: 1px solid;
  }

  .user-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .user-orb {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    opacity: 0.92;
  }

  .user-name {
    font-size: 10px;
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .foot-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .foot-ico {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .power-btn.aero-orb {
    border-radius: 50%;
    border: 1px solid;
    background: radial-gradient(circle at 35% 28%, rgba(255, 255, 255, 0.34), rgba(56, 189, 248, 0.16));
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.5);
  }

  .power-btn.everblush-orb {
    background: rgba(229, 116, 116, 0.16);
    border: 1px solid rgba(229, 116, 116, 0.32);
    border-radius: 7px;
  }
</style>
