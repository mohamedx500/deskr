<script lang="ts">
  import Activity from '@lucide/svelte/icons/activity';
  import Clock from '@lucide/svelte/icons/clock';
  import History from '@lucide/svelte/icons/history';
  import ImageIcon from '@lucide/svelte/icons/image';
  import Info from '@lucide/svelte/icons/info';
  import LayoutGrid from '@lucide/svelte/icons/layout-grid';
  import MousePointer2 from '@lucide/svelte/icons/mouse-pointer-2';
  import Palette from '@lucide/svelte/icons/palette';
  import Settings from '@lucide/svelte/icons/settings';
  import { onMount } from 'svelte';
  import { createSpring, SPRING_SPATIAL, type SpringController } from '../lib/motion';
  import { store } from '../lib/store.svelte';
  import type { NavTabId } from '../lib/types';

  interface NavItem {
    id: NavTabId;
    label: string;
    group: 'workspace' | 'system';
    count?: number;
  }

  let navItems = $derived<NavItem[]>([
    {
      id: 'boxes',
      label: store.t('center', 'nav_boxes', 'Boxes'),
      group: 'workspace',
      count: store.data?.boxes.length ?? 0,
    },
    {
      id: 'wallpapers',
      label: store.t('center', 'nav_wallpapers', 'Wallpapers'),
      group: 'workspace',
      count: store.data?.catalogs.wallpapers.length ?? 0,
    },
    {
      id: 'cursors',
      label: store.t('center', 'nav_cursors', 'Cursors'),
      group: 'workspace',
      count: store.data?.catalogs.cursor_packs.length ?? 0,
    },
    {
      id: 'themes',
      label: store.t('center', 'nav_themes', 'Themes'),
      group: 'workspace',
      count: store.data?.catalogs.themes.length ?? 0,
    },
    {
      id: 'widgets',
      label: store.t('center', 'nav_widgets', 'Widgets'),
      group: 'workspace',
      count: store.data?.widget_status?.active_count ?? 0,
    },
    {
      id: 'snapshots',
      label: store.t('center', 'snapshots_heading', 'Snapshots'),
      group: 'system',
      count: store.data?.snapshots.length ?? 0,
    },
    {
      id: 'settings',
      label: store.t('center', 'nav_settings', 'Settings'),
      group: 'system',
    },
    {
      id: 'diagnostics',
      label: store.locale === 'ar' ? 'التشخيص' : 'Diagnostics',
      group: 'system',
    },
    {
      id: 'about',
      label: store.locale === 'ar' ? 'حول البرنامج' : 'About',
      group: 'system',
    },
  ]);

  let listEl: HTMLElement | null = $state(null);
  let itemEls: Partial<Record<NavTabId, HTMLButtonElement>> = {};
  let indicatorY = $state(0);
  let indicatorVisible = $state(false);
  let spring: SpringController | null = null;

  function measureIndicator(tab: NavTabId, instant = false) {
    const btn = itemEls[tab];
    if (!btn || !listEl) return;
    const listRect = listEl.getBoundingClientRect();
    const btnRect = btn.getBoundingClientRect();
    const y = btnRect.top - listRect.top + (btnRect.height - 18) / 2;
    if (!indicatorVisible) {
      indicatorVisible = true;
      spring?.setTarget(y, true);
    } else {
      spring?.setTarget(y, instant);
    }
  }

  onMount(() => {
    spring = createSpring(
      0,
      SPRING_SPATIAL,
      (v) => {
        indicatorY = v;
      },
      () => store.reducedMotion,
    );
    requestAnimationFrame(() => measureIndicator(store.activeTab, true));
    return () => {
      spring?.destroy();
    };
  });

  $effect(() => {
    const tab = store.activeTab;
    const _dir = store.direction;
    void _dir;
    requestAnimationFrame(() => measureIndicator(tab, false));
  });

  function handleKeydown(ev: KeyboardEvent) {
    const idx = navItems.findIndex((item) => item.id === store.activeTab);
    if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      const next = navItems[(idx + 1) % navItems.length];
      store.selectTab(next.id);
      itemEls[next.id]?.focus();
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      const prev = navItems[(idx - 1 + navItems.length) % navItems.length];
      store.selectTab(prev.id);
      itemEls[prev.id]?.focus();
    }
  }
</script>

<aside class="sidebar" aria-label="Primary navigation">
  <nav class="nav-list scroll-y" bind:this={listEl}>
    {#if indicatorVisible}
      <span
        class="active-rail"
        style:transform={`translate3d(0, ${indicatorY}px, 0)`}
        aria-hidden="true"
      ></span>
    {/if}

    {#each navItems as item, idx (item.id)}
      {#if idx === 5}
        <div class="nav-sep" role="separator"></div>
      {/if}
      <button
        type="button"
        class="nav-item"
        class:active={store.activeTab === item.id}
        aria-current={store.activeTab === item.id ? 'page' : undefined}
        bind:this={itemEls[item.id]}
        onclick={() => store.selectTab(item.id)}
        onkeydown={handleKeydown}
      >
        <span class="nav-icon" aria-hidden="true">
          {#if item.id === 'boxes'}
            <LayoutGrid size={16} strokeWidth={1.5} />
          {:else if item.id === 'wallpapers'}
            <ImageIcon size={16} strokeWidth={1.5} />
          {:else if item.id === 'cursors'}
            <MousePointer2 size={16} strokeWidth={1.5} />
          {:else if item.id === 'themes'}
            <Palette size={16} strokeWidth={1.5} />
          {:else if item.id === 'widgets'}
            <Clock size={16} strokeWidth={1.5} />
          {:else if item.id === 'snapshots'}
            <History size={16} strokeWidth={1.5} />
          {:else if item.id === 'settings'}
            <Settings size={16} strokeWidth={1.5} />
          {:else if item.id === 'diagnostics'}
            <Activity size={16} strokeWidth={1.5} />
          {:else}
            <Info size={16} strokeWidth={1.5} />
          {/if}
        </span>
        <span class="nav-label">{item.label}</span>
        {#if item.count !== undefined}
          <span class="nav-count tabular"><bdi>{item.count}</bdi></span>
        {/if}
      </button>
    {/each}
  </nav>

  <footer class="sidebar-foot">
    <span class="foot-meta mono">
      <bdi>v1.0.0</bdi> · <bdi>{store.data?.is_portable ? 'Portable' : 'Installed'}</bdi>
    </span>
  </footer>
</aside>

<style>
  .sidebar {
    width: var(--sidebar-w);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface-1);
    border-inline-end: 1px solid var(--border-hairline);
  }

  .nav-list {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3) var(--space-2);
  }

  .active-rail {
    position: absolute;
    inset-inline-start: 4px;
    top: 0;
    width: 3px;
    height: 18px;
    border-radius: var(--radius-pill);
    background: var(--accent-interactive);
    pointer-events: none;
    will-change: transform;
  }

  .nav-sep {
    height: 1px;
    background: var(--border-hairline);
    margin: var(--space-2) var(--space-2);
  }

  .nav-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 34px;
    padding-inline: 10px;
    border-radius: var(--radius-control);
    color: var(--text-secondary);
    font-size: var(--text-base);
    font-weight: 450;
    text-align: start;
    transition:
      background var(--dur-fast) var(--ease-fast),
      color var(--dur-fast) var(--ease-fast);
  }

  .nav-item:hover {
    background: var(--surface-3);
    color: var(--text-primary);
  }

  .nav-item.active {
    background: var(--surface-3);
    color: var(--text-primary);
    font-weight: 550;
  }

  .nav-item.active .nav-icon {
    color: var(--accent-interactive);
  }

  .nav-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    flex-shrink: 0;
    color: var(--text-muted);
    transition: color var(--dur-fast) var(--ease-fast);
  }

  .nav-label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .nav-count {
    font-size: var(--text-xs);
    color: var(--text-muted);
    padding-inline: 5px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-keycap);
    background: var(--surface-2);
    border: 1px solid var(--border-hairline);
  }

  .sidebar-foot {
    padding: var(--space-2) var(--space-3);
    border-top: 1px solid var(--border-hairline);
  }

  .foot-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
