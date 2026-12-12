<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Maximize2 from '@lucide/svelte/icons/maximize-2';
  import Minimize2 from '@lucide/svelte/icons/minimize-2';
  import Minus from '@lucide/svelte/icons/minus';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import { onMount } from 'svelte';
  import { store } from '../lib/store.svelte';

  let isMaximized = $state(false);
  const appWindow = getCurrentWindow();

  onMount(() => {
    void appWindow.isMaximized().then((v) => {
      isMaximized = v;
    });
    const unlisten = appWindow.onResized(async () => {
      isMaximized = await appWindow.isMaximized();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  });
</script>

<header class="titlebar titlebar-chrome" data-tauri-drag-region>
  <div class="leading" data-tauri-drag-region>
    <svg class="mark" width="22" height="22" viewBox="0 0 16 16" aria-hidden="true">
      <rect x="1" y="1" width="6" height="6" rx="1.8" fill="var(--text-primary)" />
      <rect x="9" y="1" width="6" height="6" rx="1.8" fill="var(--text-secondary)" opacity="0.45" />
      <rect x="1" y="9" width="6" height="6" rx="1.8" fill="var(--text-secondary)" opacity="0.28" />
      <rect x="9" y="9" width="6" height="6" rx="1.8" fill="var(--accent-bright)" />
    </svg>
    <span class="wordmark">Deskr</span>
    <span
      class="status-dot"
      class:live={store.connected}
      title={store.connected
        ? store.l('Engine live', 'المحرك متصل')
        : store.startingEngine
          ? store.l('Starting engine...', 'جارٍ تشغيل المحرك...')
          : store.l('Engine paused', 'المحرك متوقف')}
    ></span>
  </div>

  <div class="center-slot" data-tauri-drag-region>
    <button
      type="button"
      class="cmd-trigger"
      onclick={() => store.openCommandPalette()}
      aria-label={store.l('Open command search', 'فتح البحث السريع')}
    >
      <Search size={17} strokeWidth={1.75} />
      <span class="cmd-label">{store.l('Quick search...', 'بحث سريع...')}</span>
      <kbd class="kbd">Ctrl K</kbd>
    </button>
  </div>

  <div class="caption-controls">
    <button
      type="button"
      class="cap-btn"
      aria-label="Minimize"
      onclick={() => appWindow.minimize()}
    >
      <Minus size={18} strokeWidth={1.7} />
    </button>
    <button
      type="button"
      class="cap-btn"
      aria-label={isMaximized ? 'Restore' : 'Maximize'}
      onclick={async () => {
        await appWindow.toggleMaximize();
        isMaximized = await appWindow.isMaximized();
      }}
    >
      {#if isMaximized}
        <Minimize2 size={16} strokeWidth={1.7} />
      {:else}
        <Maximize2 size={16} strokeWidth={1.7} />
      {/if}
    </button>
    <button
      type="button"
      class="cap-btn close"
      aria-label="Close"
      onclick={() => appWindow.close()}
    >
      <X size={18} strokeWidth={1.7} />
    </button>
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: grid;
    grid-template-columns: var(--sidebar-w) 1fr auto;
    align-items: center;
    background: var(--bg-void);
    border-bottom: 1px solid var(--hairline-subtle);
    transition: opacity var(--dur-fast) ease;
    flex-shrink: 0;
  }

  .leading {
    display: flex;
    align-items: center;
    gap: 11px;
    padding-inline-start: 20px;
    height: 100%;
  }

  .mark {
    flex-shrink: 0;
  }

  .wordmark {
    font-size: 17px;
    font-weight: 680;
    letter-spacing: -0.018em;
    color: var(--text-primary);
  }

  .status-dot {
    width: 8.5px;
    height: 8.5px;
    border-radius: 50%;
    background: var(--status-warn);
    flex-shrink: 0;
    transition: background var(--dur-spatial) ease;
  }

  .status-dot.live {
    background: var(--status-live);
    box-shadow: 0 0 0 3px var(--status-live-soft);
  }

  .center-slot {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    padding-inline: var(--space-4);
  }

  .cmd-trigger {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    height: 37px;
    width: min(440px, 100%);
    padding-inline: 16px 8px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: var(--surface-elevated);
    color: var(--text-secondary);
    font-size: var(--text-base);
    transition:
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      color var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .cmd-trigger:hover {
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    color: var(--text-secondary);
  }

  .cmd-trigger:active {
    transform: scale(0.975);
  }

  .cmd-label {
    flex: 1;
    text-align: start;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .caption-controls {
    display: flex;
    align-items: stretch;
    height: 100%;
  }

  .cap-btn {
    width: 52px;
    height: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition:
      background var(--dur-instant) ease,
      color var(--dur-instant) ease;
  }

  .cap-btn:hover {
    background: var(--surface-interactive);
    color: var(--text-primary);
  }

  .cap-btn.close:hover {
    background: var(--chrome-close-hover);
    color: var(--chrome-close-text);
  }
</style>
