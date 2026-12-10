<script lang="ts">
  interface Props {
    ns: string;
  }

  let { ns }: Props = $props();
</script>

<!-- Shared inline SVG gradient definitions (zero external URLs, unique namespace per tab). -->
<svg
  class="fluent-svg-defs"
  width="0"
  height="0"
  aria-hidden="true"
  focusable="false"
>
  <defs>
    <linearGradient id="{ns}-win" gradientUnits="userSpaceOnUse" x1="2" y1="2" x2="22" y2="22">
      <stop offset="0%" stop-color="#60d8ff" />
      <stop offset="52%" stop-color="#1f9ef4" />
      <stop offset="100%" stop-color="#0067c0" />
    </linearGradient>

    <linearGradient id="{ns}-folder-back" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="18">
      <stop offset="0%" stop-color="#f2b938" />
      <stop offset="100%" stop-color="#c98512" />
    </linearGradient>

    <linearGradient id="{ns}-folder-front" gradientUnits="userSpaceOnUse" x1="3" y1="7" x2="21" y2="21">
      <stop offset="0%" stop-color="#ffe27a" />
      <stop offset="55%" stop-color="#f7be38" />
      <stop offset="100%" stop-color="#df9716" />
    </linearGradient>

    <linearGradient id="{ns}-edge-top" gradientUnits="userSpaceOnUse" x1="4" y1="3" x2="20" y2="16">
      <stop offset="0%" stop-color="#4de8a8" />
      <stop offset="55%" stop-color="#1ec5f2" />
      <stop offset="100%" stop-color="#0f7ae5" />
    </linearGradient>

    <linearGradient id="{ns}-edge-bot" gradientUnits="userSpaceOnUse" x1="4" y1="6" x2="20" y2="21">
      <stop offset="0%" stop-color="#1d8ff2" />
      <stop offset="100%" stop-color="#0a48a8" />
    </linearGradient>

    <linearGradient id="{ns}-gear" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#cbd5e1" />
      <stop offset="52%" stop-color="#8b9ab0" />
      <stop offset="100%" stop-color="#475569" />
    </linearGradient>

    <linearGradient id="{ns}-term" gradientUnits="userSpaceOnUse" x1="3" y1="4" x2="21" y2="21">
      <stop offset="0%" stop-color="#334155" />
      <stop offset="100%" stop-color="#0f172a" />
    </linearGradient>

    <linearGradient id="{ns}-mail" gradientUnits="userSpaceOnUse" x1="3" y1="5" x2="21" y2="20">
      <stop offset="0%" stop-color="#4cc2ff" />
      <stop offset="100%" stop-color="#0072cc" />
    </linearGradient>

    <linearGradient id="{ns}-music" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#fb7185" />
      <stop offset="54%" stop-color="#d946ef" />
      <stop offset="100%" stop-color="#6366f1" />
    </linearGradient>

    <linearGradient id="{ns}-photos" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#38bdf8" />
      <stop offset="100%" stop-color="#2563eb" />
    </linearGradient>

    <linearGradient id="{ns}-code" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#22a5f5" />
      <stop offset="100%" stop-color="#1d4ed8" />
    </linearGradient>

    <linearGradient id="{ns}-chat" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#a78bfa" />
      <stop offset="100%" stop-color="#6d28d9" />
    </linearGradient>

    <linearGradient id="{ns}-shield" gradientUnits="userSpaceOnUse" x1="4" y1="2" x2="20" y2="22">
      <stop offset="0%" stop-color="#34d399" />
      <stop offset="100%" stop-color="#059669" />
    </linearGradient>

    <linearGradient id="{ns}-notes" gradientUnits="userSpaceOnUse" x1="3" y1="3" x2="21" y2="21">
      <stop offset="0%" stop-color="#fde047" />
      <stop offset="100%" stop-color="#f59e0b" />
    </linearGradient>
  </defs>
</svg>

<style>
  .fluent-svg-defs {
    position: absolute;
    width: 0;
    height: 0;
    overflow: hidden;
    pointer-events: none;
  }
</style>
