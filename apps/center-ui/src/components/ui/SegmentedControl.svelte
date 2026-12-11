<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { createSpring, SPRING_SPATIAL, type SpringController } from '../../lib/motion';
  import { store } from '../../lib/store.svelte';

  interface Option {
    value: string;
    label: string;
  }

  interface Props {
    options: Option[];
    value: string;
    disabled?: boolean;
    ariaLabel: string;
    onchange: (next: string) => void;
  }

  let { options, value, disabled = false, ariaLabel, onchange }: Props = $props();

  let trackEl = $state<HTMLDivElement | null>(null);
  let btnEls = $state<Record<string, HTMLButtonElement | null>>({});
  let pillX = $state(0);
  let pillW = $state(0);
  let ready = $state(false);

  let xSpring: SpringController | null = null;
  let wSpring: SpringController | null = null;

  function syncIndicator(instant = false) {
    const el = btnEls[value];
    if (!el || !trackEl) return;
    const x = el.offsetLeft;
    const w = el.offsetWidth;
    if (!xSpring || !wSpring) {
      pillX = x;
      pillW = w;
      ready = true;
      xSpring = createSpring(x, SPRING_SPATIAL, (v) => (pillX = v), () => store.reducedMotion);
      wSpring = createSpring(w, SPRING_SPATIAL, (v) => (pillW = v), () => store.reducedMotion);
      return;
    }
    xSpring.setTarget(x, instant);
    wSpring.setTarget(w, instant);
  }

  $effect(() => {
    void value;
    void options;
    void store.direction;
    void tick().then(() => syncIndicator(false));
  });

  $effect(() => {
    if (!trackEl || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => syncIndicator(true));
    ro.observe(trackEl);
    return () => ro.disconnect();
  });

  onDestroy(() => {
    xSpring?.destroy();
    wSpring?.destroy();
  });
</script>

<div class="seg-track" bind:this={trackEl} role="radiogroup" aria-label={ariaLabel}>
  {#if ready && pillW > 0}
    <div
      class="seg-thumb"
      style:transform={`translate3d(${pillX}px, 0, 0)`}
      style:width={`${pillW}px`}
    ></div>
  {/if}

  {#each options as opt (opt.value)}
    <button
      type="button"
      role="radio"
      bind:this={btnEls[opt.value]}
      aria-checked={value === opt.value}
      class="seg-item"
      class:active={value === opt.value}
      {disabled}
      onclick={() => onchange(opt.value)}
    >
      {opt.label}
    </button>
  {/each}
</div>

<style>
  .seg-track {
    position: relative;
    display: inline-flex;
    align-items: center;
    padding: 5px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: var(--surface-interactive);
    max-width: 100%;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .seg-track::-webkit-scrollbar {
    display: none;
  }

  .seg-thumb {
    position: absolute;
    top: 5px;
    left: 0;
    height: calc(100% - 10px);
    border-radius: var(--radius-pill);
    background: var(--cta-bg);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
    pointer-events: none;
    will-change: transform, width;
  }

  .seg-item {
    position: relative;
    z-index: 1;
    height: 39px;
    padding-inline: 20px;
    border-radius: var(--radius-pill);
    font-size: var(--text-base);
    font-weight: 560;
    white-space: nowrap;
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .seg-item:hover:not(:disabled):not(.active) {
    color: var(--text-primary);
  }

  .seg-item:active:not(:disabled) {
    transform: scale(0.96);
  }

  .seg-item.active {
    color: var(--cta-text);
  }

  .seg-item:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
