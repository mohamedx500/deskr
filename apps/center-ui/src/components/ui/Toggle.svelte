<script lang="ts">
  interface Props {
    checked: boolean;
    disabled?: boolean;
    compact?: boolean;
    label: string;
    description?: string;
    onchange: (next: boolean) => void;
  }

  let { checked, disabled = false, compact = false, label, description, onchange }: Props = $props();

  function toggle() {
    if (disabled) return;
    onchange(!checked);
  }
</script>

{#if compact}
  <div class="toggle-compact" class:disabled>
    <span class="compact-label">{label}</span>
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      {disabled}
      class="switch switch-compact"
      class:on={checked}
      onclick={toggle}
    >
      <span class="thumb"></span>
    </button>
  </div>
{:else}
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
{/if}

<style>
  .toggle-wrap.disabled,
  .toggle-compact.disabled {
    opacity: 0.45;
  }

  .toggle-compact {
    display: inline-flex;
    align-items: center;
    gap: 11px;
  }

  .compact-label {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .switch {
    position: relative;
    flex-shrink: 0;
    width: 46px;
    height: 26px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: var(--surface-active);
    transition:
      background var(--dur-fast) var(--ease-press),
      border-color var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .switch:active:not(:disabled) {
    transform: scale(0.95);
  }

  .switch.on {
    background: var(--accent);
    border-color: transparent;
  }

  .thumb {
    position: absolute;
    top: 2px;
    inset-inline-start: 2px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.34);
    transition:
      transform 220ms cubic-bezier(0.22, 1.18, 0.36, 1),
      width var(--dur-instant) var(--ease-press);
  }

  .switch:active:not(:disabled) .thumb {
    width: 23px;
  }

  .switch.on .thumb {
    transform: translateX(20px);
  }

  .switch.on:active:not(:disabled) .thumb {
    transform: translateX(17px);
  }

  :global([dir='rtl']) .switch.on .thumb {
    transform: translateX(-20px);
  }

  :global([dir='rtl']) .switch.on:active:not(:disabled) .thumb {
    transform: translateX(-17px);
  }
</style>
