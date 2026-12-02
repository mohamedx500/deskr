<script lang="ts">
  interface Props {
    src: string | null;
    alt: string;
    ratio?: string;
    fit?: 'cover' | 'contain';
    eager?: boolean;
  }

  let { src, alt, ratio = '16 / 9', fit = 'cover', eager = false }: Props = $props();
  let loaded = $state(false);
  let imgEl = $state<HTMLImageElement | null>(null);
  let lastSrc: string | null = null;

  $effect(() => {
    const current = src;
    const el = imgEl;
    if (!current) {
      lastSrc = null;
      loaded = false;
      return;
    }
    if (current !== lastSrc) {
      lastSrc = current;
      loaded = Boolean(el && el.complete && el.naturalWidth > 0);
    } else if (el && el.complete && el.naturalWidth > 0 && !loaded) {
      loaded = true;
    }
  });
</script>

<div class="media-shell" style:aspect-ratio={ratio} class:loaded>
  {#if src}
    <img
      bind:this={imgEl}
      {src}
      {alt}
      loading={eager ? 'eager' : 'lazy'}
      decoding="async"
      style:object-fit={fit}
      class:visible={loaded}
      onload={() => (loaded = true)}
      onerror={() => (loaded = true)}
    />
  {/if}
</div>

<style>
  @keyframes shimmer {
    0% {
      background-position: 200% 0;
    }
    100% {
      background-position: -200% 0;
    }
  }

  .media-shell {
    position: relative;
    width: 100%;
    overflow: hidden;
    background: linear-gradient(
      90deg,
      var(--surface-elevated) 25%,
      var(--surface-interactive) 50%,
      var(--surface-elevated) 75%
    );
    background-size: 200% 100%;
    animation: shimmer 1.6s ease-in-out infinite;
  }

  .media-shell.loaded {
    background: var(--surface-elevated);
    animation: none;
  }

  img {
    width: 100%;
    height: 100%;
    display: block;
    opacity: 0;
    transition: opacity var(--dur-fast) ease;
  }

  img.visible {
    opacity: 1;
  }
</style>
