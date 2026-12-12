<script lang="ts">
  import { onMount, tick } from 'svelte';
  import MainStage from './components/MainStage.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Titlebar from './components/Titlebar.svelte';
  import CommandPalette from './components/ui/CommandPalette.svelte';
  import { markReadyAndShow } from './lib/ipc';
  import { store } from './lib/store.svelte';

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
      void revealOnce();
    };
    const onRejection = (ev: PromiseRejectionEvent) => {
      store.startupError = String(ev.reason ?? 'Unhandled async error');
      void revealOnce();
    };
    const onFocus = () => {
      store.windowFocused = true;
      void store.refreshAutostartStatus();
    };
    const onBlur = () => (store.windowFocused = false);
    const onContextMenu = (ev: MouseEvent) => {
      if (!(ev.target as HTMLElement)?.closest('input, textarea')) {
        ev.preventDefault();
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (
        !import.meta.env.DEV &&
        (ev.key === 'F12' || (ev.ctrlKey && ev.shiftKey && ev.key.toLowerCase() === 'i'))
      ) {
        ev.preventDefault();
        return;
      }
      if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
        ev.preventDefault();
        if (store.commandPaletteOpen) {
          store.closeCommandPalette();
        } else {
          store.openCommandPalette();
        }
        return;
      }
      const inField = ['INPUT', 'TEXTAREA', 'SELECT'].includes(
        document.activeElement?.tagName ?? '',
      );
      if (ev.key === '/' && !inField && !store.commandPaletteOpen) {
        ev.preventDefault();
        store.openCommandPalette();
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

<div class="app-frame" class:window-unfocused={!store.windowFocused}>
  <Titlebar />
  <div class="workspace">
    <Sidebar />
    <MainStage />
  </div>
  <CommandPalette />
</div>

<style>
  .app-frame {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-void);
  }

  .workspace {
    flex: 1;
    min-height: 0;
    display: flex;
  }
</style>
