<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Languages from '@lucide/svelte/icons/languages';
  import Maximize2 from '@lucide/svelte/icons/maximize-2';
  import Minimize2 from '@lucide/svelte/icons/minimize-2';
  import Minus from '@lucide/svelte/icons/minus';
  import Moon from '@lucide/svelte/icons/moon';
  import Search from '@lucide/svelte/icons/search';
  import Sun from '@lucide/svelte/icons/sun';
  import X from '@lucide/svelte/icons/x';
  import { onMount } from 'svelte';
  import { store } from '../lib/store.svelte';

  let { searchInputEl = $bindable<HTMLInputElement | null>(null) } = $props();
  let isMaximized = $state(false);
  const appWindow = getCurrentWindow();

  onMount(() => {
    void appWindow.isMaximized().then((v) => {
      isMaximized = v;
    });
    const unlistenResize = appWindow.onResized(async () => {
      isMaximized = await appWindow.isMaximized();
    });
    return () => {
      void unlistenResize.then((fn) => fn());
    };
  });

  async function minimize() {
    await appWindow.minimize();
  }

  async function toggleMaximize() {
    await appWindow.toggleMaximize();
    isMaximized = await appWindow.isMaximized();
  }

  async function closeWindow() {
    await appWindow.close();
  }
</script>

<header class="titlebar titlebar-chrome" data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <svg class="brand-mark" width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <rect x="1" y="1" width="6" height="6" rx="1.5" fill="var(--accent-interactive)" />
      <rect x="9" y="1" width="6" height="6" rx="1.5" fill="var(--text-secondary)" opacity="0.65" />
      <rect x="1" y="9" width="6" height="6" rx="1.5" fill="var(--text-secondary)" opacity="0.45" />
      <rect x="9" y="9" width="6" height="6" rx="1.5" fill="var(--accent-primary)" />
    </svg>
    <span class="brand-title">{store.t('center', 'window_title', 'Deskr Control Center')}</span>

    <span class="conn-pill" class:online={store.connected} class:offline={!store.connected}>
      <span class="conn-dot"></span>
      <span>
        {#if store.connected}
          {store.locale === 'ar' ? 'متصل' : 'Engine live'}
        {:else}
          {store.locale === 'ar' ? 'غير متصل' : 'Offline'}
        {/if}
      </span>
    </span>
  </div>

  <div class="search-slot">
    <label class="search-box" aria-label={store.t('center', 'search_placeholder', 'Search settings')}>
      <Search size={14} strokeWidth={1.5} class="search-icon" />
      <input
        bind:this={searchInputEl}
        type="search"
        value={store.searchQuery}
        oninput={(e) => (store.searchQuery = (e.currentTarget as HTMLInputElement).value)}
        placeholder={store.t('center', 'search_placeholder', 'Search boxes, assets, settings...')}
      />
      {#if store.searchQuery}
        <button
          type="button"
          class="search-clear"
          aria-label={store.t('center', 'search_clear', 'Clear')}
          onclick={() => (store.searchQuery = '')}
        >
          <X size={12} strokeWidth={1.75} />
        </button>
      {:else}
        <kbd class="kbd">/</kbd>
      {/if}
    </label>
  </div>

  <div class="chrome-actions">
    <button
      type="button"
      class="quick-pill"
      title={store.t('center', 'language', 'Language')}
      onclick={() => store.toggleLocale()}
    >
      <Languages size={14} strokeWidth={1.5} />
      <span>{store.locale === 'ar' ? 'EN' : 'عربي'}</span>
    </button>

    <button
      type="button"
      class="quick-pill icon-only"
      title={store.t('center', 'theme', 'Theme')}
      aria-label={store.t('center', 'theme', 'Switch color theme')}
      onclick={() => store.cycleThemeMode()}
    >
      {#if store.resolvedTheme === 'light'}
        <Moon size={14} strokeWidth={1.5} />
      {:else}
        <Sun size={14} strokeWidth={1.5} />
      {/if}
    </button>

    <div class="win-controls">
      <button type="button" class="win-btn" aria-label="Minimize" onclick={minimize}>
        <Minus size={14} strokeWidth={1.5} />
      </button>
      <button
        type="button"
        class="win-btn"
        aria-label={isMaximized ? 'Restore' : 'Maximize'}
        onclick={toggleMaximize}
      >
        {#if isMaximized}
          <Minimize2 size={13} strokeWidth={1.5} />
        {:else}
          <Maximize2 size={13} strokeWidth={1.5} />
        {/if}
      </button>
      <button type="button" class="win-btn close" aria-label="Close" onclick={closeWindow}>
        <X size={14} strokeWidth={1.5} />
      </button>
    </div>
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: grid;
    grid-template-columns: 1fr minmax(210px, 320px) auto;
    align-items: center;
    gap: var(--space-3);
    padding-inline-start: var(--space-3);
    padding-inline-end: 0;
    background: var(--surface-1);
    border-bottom: 1px solid var(--border-hairline);
    transition: opacity var(--dur-fast) var(--ease-fast);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .brand-mark {
    flex-shrink: 0;
  }

  .brand-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .conn-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding-inline: 8px;
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    font-weight: 500;
    white-space: nowrap;
  }

  .conn-pill.online {
    background: var(--status-positive-bg);
    color: var(--status-positive);
  }

  .conn-pill.offline {
    background: var(--status-warning-bg);
    color: var(--status-warning);
  }

  .conn-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }

  .search-slot {
    display: flex;
    align-items: center;
  }

  .search-box {
    width: 100%;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding-inline: 8px;
    border-radius: var(--radius-control);
    background: var(--surface-3);
    border: 1px solid var(--border-hairline);
    color: var(--text-muted);
    transition:
      border-color var(--dur-fast) var(--ease-fast),
      background var(--dur-fast) var(--ease-fast);
  }

  .search-box:focus-within {
    border-color: var(--border-focus);
    background: var(--surface-2);
  }

  .search-box input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .search-box input::placeholder {
    color: var(--text-muted);
  }

  .search-box input::-webkit-search-cancel-button {
    display: none;
  }

  .search-clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-keycap);
    color: var(--text-secondary);
  }

  .search-clear:hover {
    background: var(--surface-4);
    color: var(--text-primary);
  }

  .chrome-actions {
    display: flex;
    align-items: center;
    height: 100%;
    gap: 4px;
  }

  .quick-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding-inline: 8px;
    border-radius: var(--radius-control);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    transition:
      background var(--dur-fast) var(--ease-fast),
      color var(--dur-fast) var(--ease-fast);
  }

  .quick-pill.icon-only {
    width: 26px;
    padding-inline: 0;
    justify-content: center;
  }

  .quick-pill:hover {
    background: var(--surface-3);
    color: var(--text-primary);
  }

  .win-controls {
    display: flex;
    align-items: stretch;
    height: 100%;
    margin-inline-start: 4px;
  }

  .win-btn {
    width: 44px;
    height: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition:
      background var(--dur-fast) var(--ease-fast),
      color var(--dur-fast) var(--ease-fast);
  }

  .win-btn:hover {
    background: var(--surface-3);
    color: var(--text-primary);
  }

  .win-btn.close:hover {
    background: var(--chrome-close-hover);
    color: var(--chrome-close-text);
  }
</style>
