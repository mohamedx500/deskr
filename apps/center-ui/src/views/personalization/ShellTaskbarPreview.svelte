<script lang="ts">
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Search from '@lucide/svelte/icons/search';
  import Volume2 from '@lucide/svelte/icons/volume-2';
  import Wifi from '@lucide/svelte/icons/wifi';
  import { DESKTOP_PREVIEW_ICONS } from '../../lib/previewAssets';
  import { store } from '../../lib/store.svelte';
  import type { TaskbarAlignment } from '../../lib/types';

  export interface LiveSurfaceStyle {
    surfaceBg: string;
    borderColor: string;
    boxShadow: string;
    backdropFilter: string;
    darkInk: boolean;
    ink: string;
    inkMuted: string;
    pillBg: string;
    pillBorder: string;
    tileBg: string;
    tileBorder: string;
  }

  interface Props {
    shape: 'bar' | 'bubbles' | 'dock' | 'matter' | 'squircle';
    alignment?: TaskbarAlignment;
    surface: LiveSurfaceStyle;
    startActive?: boolean;
    compact?: boolean;
  }

  let {
    shape,
    alignment = 'center',
    surface,
    startActive = false,
    compact = false,
  }: Props = $props();

  const BAR_APPS = [
    DESKTOP_PREVIEW_ICONS[0], // Edge
    DESKTOP_PREVIEW_ICONS[1], // Store
    DESKTOP_PREVIEW_ICONS[2], // Terminal
    DESKTOP_PREVIEW_ICONS[3], // Settings
    DESKTOP_PREVIEW_ICONS[7], // VS Code
  ];
</script>

{#snippet startAndApps()}
  <span
    class="tb-slot tb-start"
    class:start-active={startActive}
    style:background={startActive ? surface.pillBg : undefined}
  >
    <svg width={compact ? 15 : 17} height={compact ? 15 : 17} viewBox="0 0 16 16" aria-hidden="true">
      <defs>
        <linearGradient id="w11-tb-g" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stop-color="#60c8ff" />
          <stop offset="100%" stop-color="#1976d2" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="6.4" height="6.4" rx="0.9" fill="url(#w11-tb-g)" />
      <rect x="8.6" y="1" width="6.4" height="6.4" rx="0.9" fill="url(#w11-tb-g)" opacity="0.94" />
      <rect x="1" y="8.6" width="6.4" height="6.4" rx="0.9" fill="url(#w11-tb-g)" opacity="0.92" />
      <rect x="8.6" y="8.6" width="6.4" height="6.4" rx="0.9" fill="url(#w11-tb-g)" opacity="0.86" />
    </svg>
  </span>

  <span
    class="tb-search"
    class:compact
    style:background={surface.pillBg}
    style:border-color={surface.pillBorder}
    style:color={surface.inkMuted}
  >
    <Search size={compact ? 10.5 : 11.5} strokeWidth={2} />
    <span>{store.l('Search', 'بحث')}</span>
  </span>

  <!-- Crisp Windows 11 File Explorer folder SVG -->
  <span class="tb-slot tb-app" class:running={!startActive}>
    <svg width={compact ? 16 : 18} height={compact ? 16 : 18} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M3 6.5A2.5 2.5 0 0 1 5.5 4h3.6c.7 0 1.3.3 1.8.8l1.2 1.2H18.5A2.5 2.5 0 0 1 21 8.5v1.2H3V6.5z" fill="#e5a00d" />
      <rect x="2.5" y="7.8" width="19" height="12.2" rx="2.4" fill="#fbbf24" />
      <rect x="2.5" y="10.2" width="19" height="9.8" rx="2.2" fill="#f59e0b" opacity="0.45" />
      <rect x="7" y="16.4" width="10" height="1.5" rx="0.75" fill="#92400e" opacity="0.45" />
    </svg>
  </span>

  {#each BAR_APPS as app, idx (app.id)}
    <span class="tb-slot tb-app" class:running={!startActive && idx === 0} class:open={idx === 2}>
      <img
        src={app.src}
        alt=""
        width={compact ? 16 : 18}
        height={compact ? 16 : 18}
        decoding="async"
        draggable="false"
      />
    </span>
  {/each}
{/snippet}

{#snippet weatherCluster()}
  <span class="weather-ico" aria-hidden="true">
    <svg width={compact ? 14 : 16} height={compact ? 14 : 16} viewBox="0 0 20 20">
      <circle cx="8" cy="8.5" r="4.2" fill="#fbbf24" />
      <path d="M7.5 15.5h7.2a2.8 2.8 0 0 0 .3-5.58 4 4 0 0 0-7.55-1.1A3.3 3.3 0 0 0 7.5 15.5z" fill="#e2e8f0" />
    </svg>
  </span>
  <span class="weather-lines">
    <span class="weather-temp tabular" style:color={surface.ink}>18°C</span>
    {#if !compact}
      <span class="weather-desc" style:color={surface.inkMuted}>
        {store.l('Mostly clear', 'صافٍ غالباً')}
      </span>
    {/if}
  </span>
{/snippet}

{#snippet trayCluster()}
  <ChevronUp size={compact ? 10 : 11} strokeWidth={1.9} />
  <span class="tray-lang" style:color={surface.inkMuted}>ENG</span>
  <Wifi size={compact ? 10.5 : 11.5} strokeWidth={1.85} />
  <Volume2 size={compact ? 10.5 : 11.5} strokeWidth={1.85} />
  <span class="tray-clock tabular">
    <span class="clock-time" style:color={surface.ink}>12:00 AM</span>
    {#if !compact}
      <span class="clock-date" style:color={surface.inkMuted}>12/11/2026</span>
    {/if}
  </span>
{/snippet}

<div
  class="tb-root"
  class:compact
  class:floating-pills={shape === 'bubbles' || shape === 'dock'}
  class:floating-strip={shape === 'matter' || shape === 'squircle'}
>
  {#if shape === 'bubbles' || shape === 'dock'}
    <div
      class="tb-capsule tb-weather-cap"
      class:dock-shape={shape === 'dock'}
      style:background={surface.surfaceBg}
      style:border-color={surface.borderColor}
      style:backdrop-filter={surface.backdropFilter}
      style:box-shadow={surface.boxShadow}
      style:color={surface.ink}
    >
      {@render weatherCluster()}
    </div>

    <div
      class="tb-capsule tb-center-cap"
      class:dock-shape={shape === 'dock'}
      style:background={surface.surfaceBg}
      style:border-color={surface.borderColor}
      style:backdrop-filter={surface.backdropFilter}
      style:box-shadow={surface.boxShadow}
      style:color={surface.ink}
    >
      {@render startAndApps()}
    </div>

    <div
      class="tb-capsule tb-tray-cap"
      class:dock-shape={shape === 'dock'}
      style:background={surface.surfaceBg}
      style:border-color={surface.borderColor}
      style:backdrop-filter={surface.backdropFilter}
      style:box-shadow={surface.boxShadow}
      style:color={surface.ink}
    >
      {@render trayCluster()}
    </div>
  {:else}
    <div
      class="tb-full"
      class:compact
      class:shape-matter={shape === 'matter'}
      class:shape-squircle={shape === 'squircle'}
      style:background={surface.surfaceBg}
      style:border-color={surface.borderColor}
      style:backdrop-filter={surface.backdropFilter}
      style:box-shadow={surface.boxShadow}
      style:color={surface.ink}
    >
      <div class="tb-zone-start">
        {#if alignment === 'center'}
          {@render weatherCluster()}
        {/if}
      </div>

      <div class="tb-zone-center" class:align-left={alignment === 'left'}>
        {@render startAndApps()}
      </div>

      <div class="tb-zone-end">
        {@render trayCluster()}
      </div>
    </div>
  {/if}
</div>

<style>
  .tb-root {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    width: 100%;
    z-index: 4;
    display: flex;
    align-items: center;
    justify-content: space-between;
    pointer-events: none;
  }

  .tb-root.floating-pills {
    padding: 0 12px 10px;
    gap: 10px;
  }

  .tb-root.floating-strip {
    padding: 0 12px 9px;
  }

  .tb-full {
    width: 100%;
    height: 44px;
    padding-inline: 12px;
    border-top: 1px solid;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 8px;
    transition:
      background 75ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .tb-full.compact {
    height: 36px;
    padding-inline: 10px;
  }

  .tb-full.shape-matter {
    border: 1px solid;
    border-radius: 11px;
    height: 42px;
  }

  .tb-full.shape-squircle {
    border: 1px solid;
    border-radius: 19px;
    height: 42px;
  }

  .tb-capsule {
    height: 40px;
    padding-inline: 11px;
    border-radius: var(--radius-pill);
    border: 1px solid;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    transition:
      background 75ms linear,
      border-color 120ms ease,
      backdrop-filter 120ms ease;
  }

  .tb-capsule.dock-shape {
    border-radius: 13px;
  }

  .tb-center-cap {
    padding-inline: 10px;
    gap: 5px;
  }

  .tb-tray-cap {
    gap: 6px;
    padding-inline: 11px;
  }

  .tb-zone-start {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .tb-zone-center {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
  }

  .tb-zone-center.align-left {
    grid-column: 1 / 3;
    justify-content: flex-start;
  }

  .tb-zone-end {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    min-width: 0;
  }

  .tb-slot {
    position: relative;
    width: 28px;
    height: 28px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .compact .tb-slot {
    width: 24px;
    height: 24px;
  }

  .tb-slot.start-active {
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.14);
  }

  .tb-app.running::after {
    content: '';
    position: absolute;
    bottom: 1px;
    width: 11px;
    height: 2.5px;
    border-radius: var(--radius-pill);
    background: #60a5fa;
  }

  .tb-app.open::after {
    content: '';
    position: absolute;
    bottom: 1px;
    width: 4.5px;
    height: 2.5px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.55);
  }

  .tb-search {
    height: 25px;
    padding-inline: 9px 28px;
    border-radius: var(--radius-pill);
    border: 1px solid;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 450;
    white-space: nowrap;
    margin-inline: 2px;
  }

  .tb-search.compact {
    height: 21px;
    padding-inline: 8px 20px;
    font-size: 10px;
  }

  .weather-ico {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .weather-lines {
    display: flex;
    flex-direction: column;
    line-height: 1.12;
  }

  .weather-temp {
    font-size: 10.5px;
    font-weight: 600;
  }

  .weather-desc {
    font-size: 8.5px;
    white-space: nowrap;
  }

  .tray-lang {
    font-size: 9.5px;
    font-weight: 550;
    letter-spacing: 0.02em;
  }

  .tray-clock {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    line-height: 1.15;
    margin-inline-start: 2px;
  }

  .clock-time {
    font-size: 10px;
    font-weight: 550;
    white-space: nowrap;
  }

  .clock-date {
    font-size: 8.5px;
    white-space: nowrap;
  }
</style>
