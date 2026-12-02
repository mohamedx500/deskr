<script lang="ts">
  import { onMount, tick } from 'svelte';
  import FoundationStage from './components/FoundationStage.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Titlebar from './components/Titlebar.svelte';
  import { markReadyAndShow } from './lib/ipc';
  import { store } from './lib/store.svelte';

  let searchInputEl = $state<HTMLInputElement | null>(null);

  onMount(() => {
    let revealed = false;
    const revealOnce = async () => {
      if (revealed) return;
      revealed = true;
      await tick();
      void markReadyAndShow().catch(() => {});
    };

    const onError = (ev: ErrorEvent) => {
      store.startupError = ev.message || 'Unexpected runtime error';
      revealOnce();
    };
    const onRejection = (ev: PromiseRejectionEvent) => {
      store.startupError = String(ev.reason ?? 'Unhandled async error');
      revealOnce();
    };
    const onFocus = () => (store.windowFocused = true);
    const onBlur = () => (store.windowFocused = false);
    const onContextMenu = (ev: MouseEvent) => {
      if (!(ev.target as HTMLElement)?.closest('input, textarea')) {
        ev.preventDefault();
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      // Disable browser DevTools shortcuts in release builds
      if (
        !import.meta.env.DEV &&
        (ev.key === 'F12' || (ev.ctrlKey && ev.shiftKey && ev.key.toLowerCase() === 'i'))
      ) {
        ev.preventDefault();
        return;
      }
      if (ev.key === '/' && document.activeElement?.tagName !== 'INPUT') {
        ev.preventDefault();
        searchInputEl?.focus();
        searchInputEl?.select();
      } else if (ev.key === 'Escape' && store.searchQuery) {
        ev.preventDefault();
        store.searchQuery = '';
      }
    };

    window.addEventListener('error', onError);
    window.addEventListener('unhandledrejection', onRejection);
    window.addEventListener('focus', onFocus);
    window.addEventListener('blur', onBlur);
    window.addEventListener('contextmenu', onContextMenu);
    window.addEventListener('keydown', onKeyDown);

    void store.init().finally(revealOnce);

    return () => {
      window.removeEventListener('error', onError);
      window.removeEventListener('unhandledrejection', onRejection);
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('contextmenu', onContextMenu);
      window.removeEventListener('keydown', onKeyDown);
      store.destroy();
    };
  });
</script>

<div class="shell" class:window-unfocused={!store.windowFocused}>
  <Titlebar bind:searchInputEl />
  <div class="workspace">
    <Sidebar />
    <FoundationStage />
  </div>
</div>

<style>
  .shell {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
  }

  .workspace {
    flex: 1;
    min-height: 0;
    display: flex;
  }
</style>
