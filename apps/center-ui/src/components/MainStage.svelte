<script lang="ts">
  import AlertCircle from '@lucide/svelte/icons/alert-circle';
  import Play from '@lucide/svelte/icons/play';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import X from '@lucide/svelte/icons/x';
  import { store } from '../lib/store.svelte';
  import AboutView from '../views/AboutView.svelte';
  import BoxesView from '../views/BoxesView.svelte';
  import DiagnosticsView from '../views/DiagnosticsView.svelte';
  import FirstRunWizard from '../views/FirstRunWizard.svelte';
  import PersonalizationView from '../views/PersonalizationView.svelte';
  import SettingsView from '../views/SettingsView.svelte';
  import SnapshotsView from '../views/SnapshotsView.svelte';
  import WallpapersView from '../views/WallpapersView.svelte';
  import WidgetsView from '../views/WidgetsView.svelte';
</script>

<main class="canvas scroll-y">
  <div class="canvas-inner">
    {#if store.startupError}
      <div class="strip strip-danger" role="alert">
        <div class="strip-left">
          <AlertCircle size={15} strokeWidth={1.6} />
          <span>{store.startupError}</span>
        </div>
        <button type="button" class="btn btn-sm" onclick={() => store.init()}>
          <RefreshCw size={12} strokeWidth={1.6} />
          <span>{store.l('Retry', 'إعادة المحاولة')}</span>
        </button>
      </div>
    {/if}

    {#if !store.connected && !store.loading}
      {#if store.startingEngine}
        <div class="strip strip-offline" role="status">
          <div class="strip-left">
            <span class="pulse-dot"></span>
            <span>
              {store.l(
                'Starting Deskr Engine in the background...',
                'جارٍ تشغيل محرك Deskr في الخلفية...',
              )}
            </span>
          </div>
        </div>
      {:else}
        <div class="strip strip-offline" role="status">
          <div class="strip-left">
            <span class="pulse-dot"></span>
            <span>
              {store.l(
                'Deskr Engine is paused — changes save directly to your preferences.',
                'محرك Deskr متوقف حالياً — تُحفظ التغييرات مباشرة في تفضيلاتك.',
              )}
            </span>
          </div>
          <button
            type="button"
            class="btn btn-cta btn-sm"
            disabled={store.startingEngine}
            onclick={() => store.startEngine()}
          >
            <Play size={11.5} strokeWidth={2} />
            <span>
              {store.startingEngine
                ? store.l('Starting...', 'جار التشغيل...')
                : store.l('Start Engine', 'تشغيل المحرك')}
            </span>
          </button>
        </div>
      {/if}
    {/if}

    {#key store.activeTab}
      <div class="view-frame view-enter">
        {#if store.activeTab === 'boxes'}
          <BoxesView />
        {:else if store.activeTab === 'wallpapers'}
          <WallpapersView />
        {:else if store.activeTab === 'personalization' || store.activeTab === 'themes' || store.activeTab === 'cursors'}
          <PersonalizationView />
        {:else if store.activeTab === 'widgets'}
          <WidgetsView />
        {:else if store.activeTab === 'snapshots'}
          <SnapshotsView />
        {:else if store.activeTab === 'settings'}
          <SettingsView />
        {:else if store.activeTab === 'diagnostics'}
          <DiagnosticsView />
        {:else if store.activeTab === 'about'}
          <AboutView />
        {/if}
      </div>
    {/key}
  </div>

  {#if store.statusNotice}
    <div class="toast" role="status">
      <span>{store.statusNotice}</span>
      <button
        type="button"
        class="toast-close"
        aria-label={store.l('Dismiss', 'إغلاق')}
        onclick={() => (store.statusNotice = null)}
      >
        <X size={13} strokeWidth={1.7} />
      </button>
    </div>
  {/if}
</main>

<FirstRunWizard />

<style>
  .canvas {
    position: relative;
    flex: 1;
    min-width: 0;
    background: var(--bg-canvas);
    display: flex;
    flex-direction: column;
  }

  .canvas-inner {
    width: 100%;
    padding: 24px 32px 44px;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  @media (max-width: 960px) {
    .canvas-inner {
      padding: 18px 22px 36px;
    }
  }

  .view-frame {
    flex: 1;
    display: flex;
    flex-direction: column;
  }

  .strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 10px 14px;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
  }

  .strip-offline {
    background: var(--surface-elevated);
    color: var(--text-secondary);
  }

  .strip-danger {
    background: var(--status-danger-bg);
    color: var(--text-primary);
  }

  .strip-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .pulse-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--status-warn);
    flex-shrink: 0;
  }

  @keyframes toastIn {
    from {
      opacity: 0;
      transform: translate(-50%, 10px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translate(-50%, 0) scale(1);
    }
  }

  .toast {
    position: fixed;
    bottom: 22px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 60;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 9px 15px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-strong);
    background: var(--surface-glass);
    backdrop-filter: blur(18px) saturate(140%);
    color: var(--text-primary);
    font-size: var(--text-sm);
    box-shadow: var(--shadow-popover);
    animation: toastIn var(--dur-fast) var(--ease-spring) both;
  }

  .toast-close {
    display: inline-flex;
    color: var(--text-secondary);
  }

  .toast-close:hover {
    color: var(--text-primary);
  }
</style>
