<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Lock from '@lucide/svelte/icons/lock';
  import Plus from '@lucide/svelte/icons/plus';
  import { store } from '../../lib/store.svelte';
  import type { BoxSummary, DesktopWallpaperDto } from '../../lib/types';

  interface Props {
    box: BoxSummary;
    accentRgb: number;
    frostedGlass: boolean;
    wallpaper: DesktopWallpaperDto | null;
    wallpaperFailed?: boolean;
    onWallpaperError?: () => void;
  }

  let {
    box,
    accentRgb,
    frostedGlass,
    wallpaper,
    wallpaperFailed = false,
    onWallpaperError,
  }: Props = $props();

  function unpackRgb(rgb: number): [number, number, number] {
    return [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
  }

  let baseRgb = $derived<[number, number, number]>(
    box.color_rgb !== null && box.color_rgb !== undefined
      ? unpackRgb(box.color_rgb)
      : store.resolvedTheme === 'light'
        ? [242, 244, 248]
        : [34, 34, 40],
  );

  let isLight = $derived(
    0.2126 * baseRgb[0] + 0.7152 * baseRgb[1] + 0.0722 * baseRgb[2] >= 152,
  );

  let opacity = $derived(box.opacity ?? 0.82);
  let accentCss = $derived.by(() => {
    const [r, g, b] = unpackRgb(accentRgb);
    return `rgb(${r}, ${g}, ${b})`;
  });
  let accentSoftCss = $derived.by(() => {
    const [r, g, b] = unpackRgb(accentRgb);
    return `rgba(${r}, ${g}, ${b}, ${isLight ? 0.18 : 0.3})`;
  });

  let isCollapsed = $derived(Boolean(box.placement?.rolled_up));
  let isAutoRollup = $derived(Boolean(box.auto_rollup));
  let tabLabels = $derived(
    box.tab_names && box.tab_names.length > 0
      ? box.tab_names.slice(0, 3)
      : [store.l('Main', 'الرئيسية')],
  );
  let titleVis = $derived(box.title_visibility ?? 'Always');
  let showTitle = $derived(titleVis !== 'Never' || isCollapsed);
  let inTabMode = $derived(titleVis === 'InTabMode');

  let miniStyle = $derived.by(() => {
    const [r, g, b] = baseRgb;
    const alpha = Math.min(Math.max(opacity, 0.12), 1);
    const blur = frostedGlass && alpha < 0.99 ? 'blur(12px) saturate(130%)' : 'none';
    return [
      `background: rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`,
      `backdrop-filter: ${blur}`,
      `-webkit-backdrop-filter: ${blur}`,
      `border-color: ${isLight ? 'rgba(15, 23, 42, 0.16)' : 'rgba(255, 255, 255, 0.14)'}`,
      `--m-fg: ${isLight ? 'rgba(15, 23, 42, 0.92)' : 'rgba(248, 250, 252, 0.94)'}`,
      `--m-sub: ${isLight ? 'rgba(15, 23, 42, 0.56)' : 'rgba(226, 232, 240, 0.6)'}`,
      `--m-pill: ${isLight ? 'rgba(15, 23, 42, 0.08)' : 'rgba(255, 255, 255, 0.09)'}`,
      `--m-accent: ${accentCss}`,
      `--m-accent-soft: ${accentSoftCss}`,
    ].join('; ');
  });
</script>

<div class="thumb-stage" style:background={wallpaper?.bg_color_hex ?? '#10131c'}>
  {#if wallpaper?.url && !wallpaperFailed}
    <img
      class="thumb-wp"
      src={wallpaper.url}
      alt=""
      draggable="false"
      onerror={() => onWallpaperError?.()}
    />
  {:else}
    <div class="thumb-wp-fallback" aria-hidden="true"></div>
  {/if}

  <div class="thumb-scrim" aria-hidden="true"></div>

  <div class="thumb-badges">
    {#if isAutoRollup}
      <span class="thumb-badge">{store.l('Auto-Rollup', 'طي تلقائي')}</span>
    {/if}
    {#if box.placement?.frozen}
      <span class="thumb-badge icon-only" title={store.l('Frozen', 'مثبّت')}>
        <Lock size={10} strokeWidth={2} />
      </span>
    {/if}
  </div>

  <div class="mini-box" class:collapsed={isCollapsed} style={miniStyle}>
    {#if showTitle}
      <div class="mini-head">
        {#if inTabMode}
          <div class="mini-tabs inline">
            {#each tabLabels as name, i (i)}
              <span class="mini-tab" class:active={i === 0}>{name}</span>
            {/each}
            <span class="mini-add"><Plus size={8} strokeWidth={2.2} /></span>
          </div>
        {:else}
          <span class="mini-title">{box.title}</span>
        {/if}
        <span class="mini-chev" aria-hidden="true">
          {#if isCollapsed || isAutoRollup}
            <ChevronUp size={10} strokeWidth={2} />
          {:else}
            <ChevronDown size={10} strokeWidth={2} />
          {/if}
        </span>
      </div>
    {/if}

    {#if !isCollapsed && !inTabMode}
      <div class="mini-tabs">
        {#each tabLabels as name, i (i)}
          <span class="mini-tab" class:active={i === 0}>{name}</span>
        {/each}
        <span class="mini-add"><Plus size={8} strokeWidth={2.2} /></span>
      </div>
    {/if}

    {#if !isCollapsed}
      <div class="mini-body">
        {#if box.item_count > 0}
          <div class="mini-slots">
            {#each Array(Math.min(box.item_count, 6)) as _, idx (idx)}
              <span class="mini-slot"></span>
            {/each}
          </div>
        {:else}
          <div class="mini-drop">
            <span class="mini-drop-dot"></span>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .thumb-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: 10px;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.08);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
  }

  .thumb-wp {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
    transition: transform 280ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  :global(.box-card:hover) .thumb-wp {
    transform: scale(1.03);
  }

  .thumb-wp-fallback {
    position: absolute;
    inset: 0;
    background:
      radial-gradient(circle at 25% 25%, rgba(56, 189, 248, 0.22), transparent 54%),
      radial-gradient(circle at 75% 78%, rgba(124, 58, 237, 0.22), transparent 56%),
      linear-gradient(145deg, #0b0e17 0%, #151b2a 100%);
  }

  .thumb-scrim {
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(0, 0, 0, 0.14) 0%, rgba(0, 0, 0, 0.28) 100%);
    pointer-events: none;
  }

  .thumb-badges {
    position: absolute;
    top: 8px;
    inset-inline-end: 8px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .thumb-badge {
    height: 20px;
    padding-inline: 7px;
    border-radius: 999px;
    background: rgba(10, 10, 14, 0.76);
    backdrop-filter: blur(8px);
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: rgba(248, 250, 252, 0.9);
    font-size: 10px;
    font-weight: 550;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .thumb-badge.icon-only {
    width: 20px;
    padding: 0;
    justify-content: center;
  }

  .mini-box {
    position: relative;
    z-index: 1;
    width: 78%;
    max-width: 214px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    box-shadow: 0 10px 24px rgba(0, 0, 0, 0.4);
    padding: 6px 8px 7px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    color: var(--m-fg);
  }

  .mini-box.collapsed {
    padding-block: 5px;
  }

  .mini-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .mini-title {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--m-fg);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mini-chev {
    color: var(--m-sub);
    display: inline-flex;
    flex-shrink: 0;
  }

  .mini-tabs {
    display: flex;
    align-items: center;
    gap: 3px;
    overflow: hidden;
  }

  .mini-tabs.inline {
    flex: 1;
    min-width: 0;
  }

  .mini-tab {
    position: relative;
    height: 15px;
    padding-inline: 5px;
    border-radius: 4px;
    background: var(--m-pill);
    color: var(--m-sub);
    font-size: 8.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    max-width: 58px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mini-tab.active {
    background: var(--m-accent-soft);
    color: var(--m-fg);
    box-shadow: inset 0 -1.5px 0 var(--m-accent);
  }

  .mini-add {
    width: 15px;
    height: 15px;
    border-radius: 4px;
    background: var(--m-pill);
    color: var(--m-sub);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .mini-body {
    min-height: 46px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-slots {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 5px;
  }

  .mini-slot {
    height: 18px;
    border-radius: 4px;
    background: var(--m-pill);
  }

  .mini-drop {
    width: 100%;
    height: 42px;
    border-radius: 6px;
    border: 1px solid var(--m-pill);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-drop-dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.25px solid var(--m-accent);
  }
</style>
