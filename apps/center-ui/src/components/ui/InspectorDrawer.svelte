<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import type { Snippet } from 'svelte';

  interface Props {
    open: boolean;
    title: string;
    subtitle?: string;
    onclose: () => void;
    children: Snippet;
  }

  let { open, title, subtitle, onclose, children }: Props = $props();

  function onKeyDown(ev: KeyboardEvent) {
    if (open && ev.key === 'Escape') {
      ev.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKeyDown} />

{#if open}
  <div class="drawer-layer" role="dialog" aria-modal="true" aria-label={title}>
    <button
      type="button"
      class="drawer-backdrop"
      aria-label="Close inspector"
      onclick={onclose}
    ></button>

    <aside class="drawer-sheet">
      <div class="drawer-head">
        <div class="drawer-titles">
          <h2>{title}</h2>
          {#if subtitle}
            <p>{subtitle}</p>
          {/if}
        </div>
        <button type="button" class="btn btn-icon" aria-label="Close" onclick={onclose}>
          <X size={16} strokeWidth={1.6} />
        </button>
      </div>

      <div class="drawer-body scroll-y">
        {@render children()}
      </div>
    </aside>
  </div>
{/if}

<style>
  @keyframes fadeBackdrop {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes slideInEnd {
    from {
      opacity: 0.4;
      transform: translate3d(28px, 0, 0);
    }
    to {
      opacity: 1;
      transform: translate3d(0, 0, 0);
    }
  }

  @keyframes slideInEndRtl {
    from {
      opacity: 0.4;
      transform: translate3d(-28px, 0, 0);
    }
    to {
      opacity: 1;
      transform: translate3d(0, 0, 0);
    }
  }

  .drawer-layer {
    position: fixed;
    inset: var(--titlebar-h) 0 0 0;
    z-index: 50;
    display: flex;
    justify-content: flex-end;
  }

  .drawer-backdrop {
    position: absolute;
    inset: 0;
    background: var(--surface-scrim);
    animation: fadeBackdrop var(--dur-fast) ease both;
    cursor: default;
  }

  .drawer-sheet {
    position: relative;
    z-index: 1;
    width: min(410px, 92vw);
    height: 100%;
    background: var(--bg-canvas);
    border-inline-start: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-drawer);
    display: flex;
    flex-direction: column;
    animation: slideInEnd var(--dur-spatial) var(--ease-spring) both;
  }

  :global([dir='rtl']) .drawer-sheet {
    animation-name: slideInEndRtl;
  }

  .drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-5) var(--space-4);
  }

  .drawer-titles {
    min-width: 0;
  }

  .drawer-titles h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .drawer-titles p {
    margin: 2px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .drawer-body {
    flex: 1;
    padding: 0 var(--space-5) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }
</style>
