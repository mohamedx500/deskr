<script lang="ts">
  import Activity from '@lucide/svelte/icons/activity';
  import History from '@lucide/svelte/icons/history';
  import ImageIcon from '@lucide/svelte/icons/image';
  import Info from '@lucide/svelte/icons/info';
  import Languages from '@lucide/svelte/icons/languages';
  import LayoutGrid from '@lucide/svelte/icons/layout-grid';
  import Moon from '@lucide/svelte/icons/moon';
  import MousePointer2 from '@lucide/svelte/icons/mouse-pointer-2';
  import Palette from '@lucide/svelte/icons/palette';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Sun from '@lucide/svelte/icons/sun';
  import { onDestroy, tick } from 'svelte';
  import { createSpring, SPRING_SPATIAL, type SpringController } from '../lib/motion';
  import { store } from '../lib/store.svelte';
  import type { NavTabId } from '../lib/types';

  interface NavItem {
    id: NavTabId;
    label: string;
    count: number;
  }

  let primaryItems = $derived<NavItem[]>([
    {
      id: 'boxes',
      label: store.t('center', 'nav_boxes', store.l('Boxes', 'الصناديق')),
      count: store.data?.boxes.length ?? 0,
    },
    {
      id: 'wallpapers',
      label: store.t('center', 'nav_wallpapers', store.l('Wallpapers', 'الخلفيات')),
      count: store.data?.catalogs.wallpapers.length ?? 0,
    },
    {
      id: 'personalization',
      label: store.l('Personalization', 'التخصيص'),
      count:
        (store.data?.catalogs.themes ?? []).filter((t) => !t.is_builtin).length +
        (store.data?.catalogs.cursor_packs.length ?? 0),
    },
    {
      id: 'widgets',
      label: store.t('center', 'nav_widgets', store.l('Widgets', 'الأدوات')),
      count: store.data?.config.widgets.instances.length ?? 0,
    },
    {
      id: 'snapshots',
      label: store.t('center', 'snapshots_heading', store.l('Snapshots', 'اللقطات')),
      count: store.data?.snapshots.length ?? 0,
    },
  ]);

  let utilityItems = $derived<NavItem[]>([
    {
      id: 'settings',
      label: store.t('center', 'nav_settings', store.l('Settings', 'الإعدادات')),
      count: 0,
    },
    {
      id: 'diagnostics',
      label: store.l('Diagnostics', 'التشخيص'),
      count: 0,
    },
    {
      id: 'about',
      label: store.l('About', 'حول'),
      count: 0,
    },
  ]);

  let navEl = $state<HTMLElement | null>(null);
  let itemEls = $state<Record<string, HTMLButtonElement | null>>({});
  let pillY = $state(0);
  let pillH = $state(42);
  let pillReady = $state(false);

  let ySpring: SpringController | null = null;

  function syncIndicator(instant = false) {
    const activeEl = itemEls[store.activeTab];
    if (!activeEl || !navEl) return;
    const navRect = navEl.getBoundingClientRect();
    const elRect = activeEl.getBoundingClientRect();
    const y = elRect.top - navRect.top;
    pillH = elRect.height;

    if (!ySpring) {
      pillY = y;
      pillReady = true;
      ySpring = createSpring(y, SPRING_SPATIAL, (v) => (pillY = v), () => store.reducedMotion);
      return;
    }
    ySpring.setTarget(y, instant);
  }

  $effect(() => {
    void store.activeTab;
    void store.locale;
    void tick().then(() => syncIndicator(false));
  });

  onDestroy(() => {
    ySpring?.destroy();
  });
</script>

<aside class="sidebar">
  <nav class="nav-shell" bind:this={navEl} aria-label="Control Center navigation">
    {#if pillReady}
      <div
        class="active-pill"
        style:transform={`translate3d(0, ${pillY}px, 0)`}
        style:height={`${pillH}px`}
      ></div>
    {/if}

    <div class="nav-group">
      {#each primaryItems as item (item.id)}
        {@const active = store.activeTab === item.id}
        <button
          type="button"
          bind:this={itemEls[item.id]}
          class="nav-btn"
          class:active
          aria-current={active ? 'page' : undefined}
          onclick={() => store.selectTab(item.id)}
        >
          <span class="nav-ico">
            {#if item.id === 'boxes'}
              <LayoutGrid size={18} strokeWidth={1.65} />
            {:else if item.id === 'wallpapers'}
              <ImageIcon size={18} strokeWidth={1.65} />
            {:else if item.id === 'personalization'}
              <Palette size={18} strokeWidth={1.65} />
            {:else if item.id === 'cursors'}
              <MousePointer2 size={18} strokeWidth={1.65} />
            {:else if item.id === 'themes'}
              <Palette size={18} strokeWidth={1.65} />
            {:else if item.id === 'widgets'}
              <Sparkles size={18} strokeWidth={1.65} />
            {:else}
              <History size={18} strokeWidth={1.65} />
            {/if}
          </span>
          <span class="nav-label">{item.label}</span>
          {#if item.count > 0}
            <span class="nav-count tabular"><bdi>{item.count}</bdi></span>
          {/if}
        </button>
      {/each}
    </div>

    <div class="nav-spacer"></div>

    <div class="nav-group utility-group">
      {#each utilityItems as item (item.id)}
        {@const active = store.activeTab === item.id}
        <button
          type="button"
          bind:this={itemEls[item.id]}
          class="nav-btn subtle"
          class:active
          aria-current={active ? 'page' : undefined}
          onclick={() => store.selectTab(item.id)}
        >
          <span class="nav-ico">
            {#if item.id === 'settings'}
              <SlidersHorizontal size={17} strokeWidth={1.6} />
            {:else if item.id === 'diagnostics'}
              <Activity size={17} strokeWidth={1.6} />
            {:else}
              <Info size={17} strokeWidth={1.6} />
            {/if}
          </span>
          <span class="nav-label">{item.label}</span>
        </button>
      {/each}
    </div>
  </nav>

  <div class="sidebar-dock">
    <button
      type="button"
      class="dock-btn"
      title={store.l('Switch language', 'تبديل اللغة')}
      onclick={() => store.toggleLocale()}
    >
      <Languages size={16} strokeWidth={1.6} />
      <span>{store.locale === 'ar' ? 'EN' : 'عربي'}</span>
    </button>

    <button
      type="button"
      class="dock-btn icon-only"
      title={store.l('Switch theme', 'تبديل المظهر')}
      aria-label={store.l('Switch theme', 'تبديل المظهر')}
      onclick={() => store.cycleThemeMode()}
    >
      {#if store.resolvedTheme === 'light'}
        <Moon size={16} strokeWidth={1.6} />
      {:else}
        <Sun size={16} strokeWidth={1.6} />
      {/if}
    </button>
  </div>
</aside>

<style>
  .sidebar {
    width: var(--sidebar-w);
    flex-shrink: 0;
    background: var(--bg-void);
    border-inline-end: 1px solid var(--hairline-subtle);
    display: flex;
    flex-direction: column;
    padding: 14px 12px;
    gap: 10px;
  }

  .nav-shell {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .active-pill {
    position: absolute;
    top: 0;
    inset-inline: 0;
    border-radius: 11px;
    background: var(--surface-interactive);
    border: 1px solid var(--border-subtle);
    pointer-events: none;
    will-change: transform;
  }

  .nav-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .nav-spacer {
    flex: 1;
    min-height: 20px;
  }

  .nav-btn {
    position: relative;
    z-index: 1;
    width: 100%;
    height: 42px;
    padding-inline: 13px;
    border-radius: 11px;
    display: flex;
    align-items: center;
    gap: 12px;
    color: var(--text-secondary);
    font-size: var(--text-base);
    font-weight: 500;
    transition:
      color var(--dur-fast) var(--ease-press),
      background var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .nav-btn:hover:not(.active) {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.035);
  }

  :root[data-theme='light'] .nav-btn:hover:not(.active) {
    background: rgba(15, 23, 42, 0.04);
  }

  .nav-btn:active {
    transform: scale(0.975);
  }

  .nav-btn.active {
    color: var(--text-primary);
    font-weight: 600;
  }

  .nav-btn.subtle {
    height: 38px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }

  .nav-btn.subtle.active {
    color: var(--text-primary);
  }

  .nav-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    opacity: 0.85;
  }

  .nav-btn.active .nav-ico {
    opacity: 1;
    color: var(--accent-bright);
  }

  .nav-label {
    flex: 1;
    text-align: start;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .nav-count {
    font-size: 12px;
    font-weight: 550;
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
  }

  :root[data-theme='light'] .nav-count {
    background: rgba(15, 23, 42, 0.06);
  }

  .nav-btn.active .nav-count {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .sidebar-dock {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-inline: 2px;
    padding-top: 12px;
    border-top: 1px solid var(--hairline-subtle);
  }

  .dock-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    height: 34px;
    padding-inline: 11px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-secondary);
    transition:
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      color var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .dock-btn.icon-only {
    width: 34px;
    padding-inline: 0;
  }

  .dock-btn:hover {
    background: var(--surface-interactive);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .dock-btn:active {
    transform: scale(0.95);
  }
</style>
