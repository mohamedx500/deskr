<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import Lock from '@lucide/svelte/icons/lock';
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import { DESKTOP_PREVIEW_ICONS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type {
    BoxViewKind,
    DesktopWallpaperDto,
    TitleVisibility,
  } from '../../lib/types';

  export type BoxPreviewMode = 'active' | 'away' | 'rolled';

  interface PreviewTab {
    id: number;
    name: string;
    item_count?: number;
  }

  interface Props {
    title: string;
    titleVisibility: TitleVisibility;
    titleFontSize: number;
    opacity: number;
    awayOpacity: number;
    colorRgb: number | null;
    autoRollup: boolean;
    frozen: boolean;
    tabs: PreviewTab[];
    activeTabId: number;
    viewKind: BoxViewKind;
    iconSize: 'Small' | 'Medium' | 'Large';
    showNames: boolean;
    accentRgb: number;
    frostedGlass: boolean;
    wallpaper: DesktopWallpaperDto | null;
    wallpaperFailed?: boolean;
    previewMode?: BoxPreviewMode;
    showSampleItems?: boolean;
    onPreviewModeChange?: (mode: BoxPreviewMode) => void;
    onToggleSampleItems?: (show: boolean) => void;
    onSelectTab?: (tabId: number) => void;
    onAddTab?: () => void;
    onWallpaperError?: () => void;
  }

  let {
    title,
    titleVisibility,
    titleFontSize,
    opacity,
    awayOpacity,
    colorRgb,
    autoRollup,
    frozen,
    tabs,
    activeTabId,
    viewKind,
    iconSize,
    showNames,
    accentRgb,
    frostedGlass,
    wallpaper,
    wallpaperFailed = false,
    previewMode = 'active',
    showSampleItems = true,
    onPreviewModeChange,
    onToggleSampleItems,
    onSelectTab,
    onAddTab,
    onWallpaperError,
  }: Props = $props();

  let hoveringBox = $state(false);
  let leaveTimer: ReturnType<typeof setTimeout> | null = null;
  let hoverExpanded = $state(false);

  $effect(() => {
    if (previewMode !== 'away' || !autoRollup) {
      hoverExpanded = false;
      if (leaveTimer) {
        clearTimeout(leaveTimer);
        leaveTimer = null;
      }
    }
  });

  function handleBoxEnter() {
    hoveringBox = true;
    if (leaveTimer) {
      clearTimeout(leaveTimer);
      leaveTimer = null;
    }
    if (previewMode === 'away' && autoRollup) {
      hoverExpanded = true;
    }
  }

  function handleBoxLeave() {
    hoveringBox = false;
    if (previewMode === 'away' && autoRollup) {
      if (leaveTimer) clearTimeout(leaveTimer);
      leaveTimer = setTimeout(() => {
        leaveTimer = null;
        if (!hoveringBox) hoverExpanded = false;
      }, 320);
    }
  }

  function unpackRgb(rgb: number): [number, number, number] {
    return [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
  }

  function rgbCss(rgb: number): string {
    const [r, g, b] = unpackRgb(rgb);
    return `rgb(${r}, ${g}, ${b})`;
  }

  function surfaceBaseRgb(): [number, number, number] {
    if (colorRgb !== null) return unpackRgb(colorRgb);
    if (store.resolvedTheme === 'light') return [242, 244, 248];
    return [34, 34, 40];
  }

  let isRolledUp = $derived(
    previewMode === 'rolled' || (previewMode === 'away' && autoRollup && !hoverExpanded),
  );

  let isPointerVisualInside = $derived(previewMode === 'active' || hoveringBox);

  let effectiveOpacity = $derived(
    previewMode === 'active' || hoverExpanded ? opacity : awayOpacity,
  );

  let baseRgb = $derived(surfaceBaseRgb());

  let isLightSurface = $derived.by(() => {
    const [r, g, b] = baseRgb;
    return 0.2126 * r + 0.7152 * g + 0.0722 * b >= 152;
  });

  let accentHex = $derived(rgbCss(accentRgb));
  let accentSoft = $derived.by(() => {
    const [r, g, b] = unpackRgb(accentRgb);
    return `rgba(${r}, ${g}, ${b}, ${isLightSurface ? 0.16 : 0.28})`;
  });

  let headerHeightPx = $derived(
    titleVisibility === 'InTabMode'
      ? 36
      : Math.max(36, Math.round(Math.min(Math.max(titleFontSize, 8), 32) * 1.4 + 12)),
  );

  let showTitleBar = $derived(
    titleVisibility === 'Always' ||
      titleVisibility === 'InTabMode' ||
      (titleVisibility === 'Mouseover' && (isPointerVisualInside || isRolledUp)) ||
      (titleVisibility === 'Never' && isRolledUp),
  );

  let inTabMode = $derived(titleVisibility === 'InTabMode');

  let showSeparateTabStrip = $derived(
    !inTabMode && !isRolledUp && (tabs.length > 1 || showTitleBar),
  );

  let boxSurfaceStyle = $derived.by(() => {
    const [r, g, b] = baseRgb;
    const alpha = Math.min(Math.max(effectiveOpacity, 0.05), 1);
    const glassOn = frostedGlass && alpha < 0.99;
    const blur = glassOn ? 'blur(18px) saturate(135%)' : 'none';
    const border = isLightSurface
      ? 'rgba(15, 23, 42, 0.16)'
      : 'rgba(255, 255, 255, 0.13)';
    return [
      `background: rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`,
      `backdrop-filter: ${blur}`,
      `-webkit-backdrop-filter: ${blur}`,
      `border-color: ${border}`,
      `--bx-fg: ${isLightSurface ? 'rgba(15, 23, 42, 0.94)' : 'rgba(248, 250, 252, 0.95)'}`,
      `--bx-fg-sub: ${isLightSurface ? 'rgba(15, 23, 42, 0.62)' : 'rgba(226, 232, 240, 0.64)'}`,
      `--bx-pill-bg: ${isLightSurface ? 'rgba(15, 23, 42, 0.07)' : 'rgba(255, 255, 255, 0.08)'}`,
      `--bx-pill-border: ${isLightSurface ? 'rgba(15, 23, 42, 0.12)' : 'rgba(255, 255, 255, 0.11)'}`,
      `--bx-accent: ${accentHex}`,
      `--bx-accent-soft: ${accentSoft}`,
    ].join('; ');
  });

  let sampleApps = $derived(DESKTOP_PREVIEW_ICONS.slice(0, 6));

  let gridIconPx = $derived(iconSize === 'Small' ? 28 : iconSize === 'Large' ? 44 : 36);

  let visibleTabs = $derived(tabs.length > 0 ? tabs : [{ id: 1, name: store.l('Main', 'الرئيسية') }]);

  let wallpaperFitClass = $derived(
    wallpaper?.fit === 'contain' ? 'fit-contain' : 'fit-cover',
  );
</script>

<div class="preview-wrap">
  <div
    class="wallpaper-stage"
    style:background={wallpaper?.bg_color_hex ?? '#11141c'}
  >
    {#if wallpaper?.url && !wallpaperFailed}
      <img
        class="wp-img {wallpaperFitClass}"
        src={wallpaper.url}
        alt=""
        draggable="false"
        onerror={() => onWallpaperError?.()}
      />
    {:else}
      <div class="wp-fallback" aria-hidden="true"></div>
    {/if}

    <div class="stage-vignette" aria-hidden="true"></div>

    <div
      class="live-box"
      class:rolled={isRolledUp}
      class:light={isLightSurface}
      style="{boxSurfaceStyle}; --box-hdr-h: {headerHeightPx}px;"
      role="region"
      aria-label={store.l('Live desktop box preview', 'معاينة حية لصندوق سطح المكتب')}
      onmouseenter={handleBoxEnter}
      onmouseleave={handleBoxLeave}
    >
      {#if showTitleBar}
        <div class="box-header" style:min-height="{headerHeightPx}px">
          {#if inTabMode}
            <div class="inline-tabs">
              {#each visibleTabs.slice(0, 4) as tab (tab.id)}
                <button
                  type="button"
                  class="box-tab"
                  class:active={tab.id === activeTabId}
                  onclick={() => onSelectTab?.(tab.id)}
                >
                  <span>{tab.name}</span>
                </button>
              {/each}
              <button
                type="button"
                class="box-add-tab"
                title={store.l('Add tab', 'إضافة تبويب')}
                aria-label={store.l('Add tab', 'إضافة تبويب')}
                onclick={() => onAddTab?.()}
              >
                <Plus size={12} strokeWidth={2} />
              </button>
            </div>
          {:else}
            <div class="box-title-slot">
              <span
                class="box-title-text"
                style:font-size="{Math.min(Math.max(titleFontSize, 9), 26)}px"
              >
                {title.trim() || store.l('Untitled Box', 'صندوق بلا عنوان')}
              </span>
              {#if frozen}
                <span class="box-lock-badge" title={store.l('Frozen', 'مثبّت')}>
                  <Lock size={11} strokeWidth={1.8} />
                </span>
              {/if}
            </div>
          {/if}

          <div class="box-actions" aria-hidden="true">
            <span class="hdr-ico"><Search size={13} strokeWidth={1.7} /></span>
            <span class="hdr-ico">
              {#if isRolledUp}
                <ChevronUp size={14} strokeWidth={1.8} />
              {:else}
                <ChevronDown size={14} strokeWidth={1.8} />
              {/if}
            </span>
            <span class="hdr-ico"><Ellipsis size={14} strokeWidth={1.8} /></span>
          </div>
        </div>
      {/if}

      {#if showSeparateTabStrip}
        <div class="tab-strip">
          {#each visibleTabs.slice(0, 5) as tab (tab.id)}
            <button
              type="button"
              class="box-tab"
              class:active={tab.id === activeTabId}
              onclick={() => onSelectTab?.(tab.id)}
            >
              <span>{tab.name}</span>
            </button>
          {/each}
          <button
            type="button"
            class="box-add-tab"
            title={store.l('Add tab', 'إضافة تبويب')}
            aria-label={store.l('Add tab', 'إضافة تبويب')}
            onclick={() => onAddTab?.()}
          >
            <Plus size={12} strokeWidth={2} />
          </button>
        </div>
      {/if}

      {#if !isRolledUp}
        <div class="box-body">
          {#if showSampleItems}
            {#if viewKind === 'List'}
              <div class="items-list">
                {#each sampleApps.slice(0, 4) as app (app.id)}
                  <div class="list-row">
                    <img class="list-ico" src={app.src} alt="" draggable="false" />
                    <span class="list-label">{store.locale === 'ar' ? app.labelAr : app.labelEn}</span>
                    <span class="list-meta">{store.l('App', 'تطبيق')}</span>
                  </div>
                {/each}
              </div>
            {:else}
              <div
                class="items-grid"
                class:size-sm={iconSize === 'Small'}
                class:size-lg={iconSize === 'Large'}
              >
                {#each sampleApps as app (app.id)}
                  <div class="grid-tile">
                    <img
                      class="grid-ico"
                      src={app.src}
                      alt=""
                      draggable="false"
                      style:width="{gridIconPx}px"
                      style:height="{gridIconPx}px"
                    />
                    {#if showNames}
                      <span class="grid-label">
                        {store.locale === 'ar' ? app.labelAr : app.labelEn}
                      </span>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          {:else}
            <div class="drop-zone">
              <div class="drop-circle">
                <Plus size={14} strokeWidth={1.9} />
              </div>
              <span class="drop-hint">{store.l('Drop files here', 'أسقط الملفات هنا')}</span>
            </div>
          {/if}
        </div>
      {/if}
    </div>

    {#if autoRollup && previewMode === 'away'}
      <div class="stage-hint">
        {hoverExpanded
          ? store.l('Expanded on hover · Move cursor away to roll up', 'مفتوح عند التمرير · أبعد المؤشر للطي')
          : store.l('Auto-rolled up · Hover the box above to expand', 'مطوي تلقائياً · مرّر المؤشر فوق الصندوق للفتح')}
      </div>
    {/if}
  </div>

  <div class="preview-toolbar">
    <div class="mode-pills" role="radiogroup" aria-label={store.l('Preview state', 'حالة المعاينة')}>
      <button
        type="button"
        role="radio"
        aria-checked={previewMode === 'active'}
        class="mode-pill"
        class:active={previewMode === 'active'}
        onclick={() => onPreviewModeChange?.('active')}
      >
        {store.l('Active', 'نشط')}
        <span class="pill-val tabular"><bdi>{Math.round(opacity * 100)}%</bdi></span>
      </button>
      <button
        type="button"
        role="radio"
        aria-checked={previewMode === 'away'}
        class="mode-pill"
        class:active={previewMode === 'away'}
        onclick={() => onPreviewModeChange?.('away')}
      >
        {store.l('Away', 'ابتعاد')}
        {#if autoRollup}
          <span class="rollup-dot" aria-hidden="true"></span>
        {/if}
        <span class="pill-val tabular"><bdi>{Math.round(awayOpacity * 100)}%</bdi></span>
      </button>
      <button
        type="button"
        role="radio"
        aria-checked={previewMode === 'rolled'}
        class="mode-pill"
        class:active={previewMode === 'rolled'}
        onclick={() => onPreviewModeChange?.('rolled')}
      >
        {store.l('Rolled Up', 'مطوي')}
      </button>
    </div>

    <div class="content-pills">
      <button
        type="button"
        class="mini-pill"
        class:active={showSampleItems}
        onclick={() => onToggleSampleItems?.(true)}
      >
        {store.l('Items', 'عناصر')}
      </button>
      <button
        type="button"
        class="mini-pill"
        class:active={!showSampleItems}
        onclick={() => onToggleSampleItems?.(false)}
      >
        {store.l('Empty', 'فارغ')}
      </button>
    </div>
  </div>
</div>

<style>
  .preview-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .wallpaper-stage {
    position: relative;
    width: 100%;
    height: clamp(340px, 46vh, 440px);
    border-radius: 14px;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.09);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.48);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 28px;
  }

  .wp-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    user-select: none;
  }

  .wp-img.fit-cover {
    object-fit: cover;
  }

  .wp-img.fit-contain {
    object-fit: contain;
  }

  .wp-fallback {
    position: absolute;
    inset: 0;
    background:
      radial-gradient(circle at 22% 24%, rgba(56, 189, 248, 0.24), transparent 52%),
      radial-gradient(circle at 78% 72%, rgba(124, 58, 237, 0.24), transparent 56%),
      linear-gradient(145deg, #0b0e17 0%, #151a28 55%, #0c0e14 100%);
  }

  .stage-vignette {
    position: absolute;
    inset: 0;
    background: radial-gradient(circle at center, transparent 48%, rgba(0, 0, 0, 0.34) 100%);
    pointer-events: none;
  }

  .live-box {
    position: relative;
    z-index: 1;
    width: min(370px, 92%);
    min-height: 248px;
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.13);
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.44),
      inset 0 1px 0 rgba(255, 255, 255, 0.07);
    color: var(--bx-fg);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    transition:
      min-height 240ms cubic-bezier(0.22, 1, 0.36, 1),
      background 160ms ease,
      border-color 160ms ease,
      box-shadow 200ms ease;
  }

  .live-box.rolled {
    min-height: var(--box-hdr-h, 36px);
  }

  .box-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 4px 10px 4px 12px;
    flex-shrink: 0;
  }

  .box-title-slot {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .box-title-text {
    font-weight: 600;
    color: var(--bx-fg);
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .box-lock-badge {
    display: inline-flex;
    color: var(--bx-fg-sub);
    flex-shrink: 0;
  }

  .box-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--bx-fg-sub);
    flex-shrink: 0;
  }

  .hdr-ico {
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 6px;
  }

  .inline-tabs,
  .tab-strip {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
  }

  .tab-strip {
    padding: 0 12px 6px;
    flex-shrink: 0;
  }

  .inline-tabs {
    flex: 1;
    padding-block: 2px;
  }

  .box-tab {
    position: relative;
    height: 24px;
    min-width: 48px;
    max-width: 112px;
    padding-inline: 10px;
    border-radius: 6px;
    background: var(--bx-pill-bg);
    color: var(--bx-fg-sub);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: background 140ms ease, color 140ms ease;
    overflow: hidden;
  }

  .box-tab span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .box-tab.active {
    background: var(--bx-accent-soft);
    color: var(--bx-fg);
    font-weight: 600;
  }

  .box-tab.active::after {
    content: '';
    position: absolute;
    bottom: 0;
    inset-inline: 6px;
    height: 2.5px;
    border-radius: 2px;
    background: var(--bx-accent);
  }

  .box-add-tab {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    border-radius: 6px;
    background: var(--bx-pill-bg);
    border: 1px solid var(--bx-pill-border);
    color: var(--bx-fg-sub);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .box-add-tab:hover {
    background: var(--bx-accent-soft);
    color: var(--bx-fg);
    border-color: var(--bx-accent);
  }

  .box-body {
    flex: 1;
    padding: 4px 10px 12px;
    display: flex;
    flex-direction: column;
    min-height: 172px;
  }

  .items-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px 6px;
    padding: 4px 2px;
  }

  .items-grid.size-sm {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }

  .items-grid.size-lg {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px 8px;
  }

  .grid-tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 6px 4px;
    border-radius: 7px;
  }

  .grid-tile:hover {
    background: var(--bx-pill-bg);
  }

  .grid-ico {
    object-fit: contain;
    filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.28));
  }

  .grid-label {
    font-size: 11px;
    color: var(--bx-fg);
    text-align: center;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .items-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 2px;
  }

  .list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 7px;
  }

  .list-row:hover {
    background: var(--bx-pill-bg);
  }

  .list-ico {
    width: 20px;
    height: 20px;
    object-fit: contain;
    flex-shrink: 0;
  }

  .list-label {
    font-size: 12px;
    color: var(--bx-fg);
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .list-meta {
    font-size: 10.5px;
    color: var(--bx-fg-sub);
  }

  .drop-zone {
    flex: 1;
    margin: 4px;
    border-radius: 10px;
    border: 1px solid var(--bx-pill-border);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 152px;
  }

  .drop-circle {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1.5px solid var(--bx-accent);
    color: var(--bx-accent);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .drop-hint {
    font-size: 12px;
    color: var(--bx-fg-sub);
  }

  .stage-hint {
    position: absolute;
    bottom: 12px;
    inset-inline: 16px;
    margin-inline: auto;
    width: fit-content;
    max-width: calc(100% - 32px);
    padding: 5px 12px;
    border-radius: 999px;
    background: rgba(10, 10, 14, 0.72);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: rgba(248, 250, 252, 0.86);
    font-size: 11.5px;
    text-align: center;
    pointer-events: none;
  }

  .preview-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .mode-pills,
  .content-pills {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px;
    border-radius: 10px;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
  }

  .mode-pill,
  .mini-pill {
    height: 30px;
    padding-inline: 11px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    transition: background 140ms ease, color 140ms ease;
  }

  .mode-pill:hover,
  .mini-pill:hover {
    color: var(--text-primary);
  }

  .mode-pill.active,
  .mini-pill.active {
    background: var(--surface-hover);
    color: var(--text-primary);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .rollup-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-bright);
  }

  .pill-val {
    font-size: 11px;
    color: var(--text-muted);
  }

  .mode-pill.active .pill-val {
    color: var(--text-secondary);
  }
</style>
