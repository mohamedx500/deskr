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

<div class="toggle-row" class:disabled>
  <div class="toggle-text">
    <span class="toggle-label">{label}</span>
    {#if description}
      <span class="toggle-desc">{description}</span>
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
  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding-block: 6px;
  }

  .toggle-row.disabled {
    opacity: 0.5;
  }

  .toggle-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .toggle-label {
    font-size: var(--text-base);
    font-weight: 500;
    color: var(--text-primary);
  }

  .toggle-desc {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .switch {
    position: relative;
    flex-shrink: 0;
    width: 36px;
    height: 20px;
    border-radius: var(--radius-pill);
    background: var(--surface-4);
    border: 1px solid var(--border-strong);
    transition:
      background var(--dur-fast) var(--ease-fast),
      border-color var(--dur-fast) var(--ease-fast);
  }

  .switch.on {
    background: var(--accent-primary);
    border-color: transparent;
  }

  .thumb {
    position: absolute;
    top: 2px;
    inset-inline-start: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform var(--dur-fast) var(--ease-fast);
  }

  .switch.on .thumb {
    transform: translateX(16px);
  }

  :global([dir='rtl']) .switch.on .thumb {
    transform: translateX(-16px);
  }
</style>
