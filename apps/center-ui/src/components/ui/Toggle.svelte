<script lang="ts">
  interface Props {
    checked: boolean;
    disabled?: boolean;
    label: string;
    description?: string;
    onchange: (next: boolean) => void;
  }

  let { checked, disabled = false, label, description, onchange }: Props = $props();

  function toggle() {
    if (disabled) return;
    onchange(!checked);
  }
</script>

<div class="setting-row toggle-wrap" class:disabled>
  <div class="setting-copy">
    <span class="setting-title">{label}</span>
    {#if description}
      <span class="setting-desc">{description}</span>
    {/if}
  </div>

  <button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={label}
    {disabled}
    class="switch"
    class:on={checked}
    onclick={toggle}
  >
    <span class="thumb"></span>
  </button>
</div>

<style>
  .toggle-wrap.disabled {
    opacity: 0.45;
  }

  .switch {
    position: relative;
    flex-shrink: 0;
    width: 42px;
    height: 24px;
    border-radius: var(--radius-pill);
    background: var(--surface-active);
    transition:
      background var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .switch:active:not(:disabled) {
    transform: scale(0.95);
  }

  .switch.on {
    background: var(--accent);
  }

  .thumb {
    position: absolute;
    top: 3px;
    inset-inline-start: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 2px 5px rgba(0, 0, 0, 0.32);
    transition:
      transform 220ms cubic-bezier(0.22, 1.18, 0.36, 1),
      width var(--dur-instant) var(--ease-press);
  }

  .switch:active:not(:disabled) .thumb {
    width: 21px;
  }

  .switch.on .thumb {
    transform: translateX(18px);
  }

  .switch.on:active:not(:disabled) .thumb {
    transform: translateX(15px);
  }

  :global([dir='rtl']) .switch.on .thumb {
    transform: translateX(-18px);
  }

  :global([dir='rtl']) .switch.on:active:not(:disabled) .thumb {
    transform: translateX(-15px);
  }
</style>
