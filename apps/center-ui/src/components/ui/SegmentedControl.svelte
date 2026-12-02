<script lang="ts">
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
</script>

<div class="segmented" role="radiogroup" aria-label={ariaLabel}>
  {#each options as opt (opt.value)}
    <button
      type="button"
      role="radio"
      aria-checked={value === opt.value}
      class="seg-btn"
      class:active={value === opt.value}
      {disabled}
      onclick={() => onchange(opt.value)}
    >
      {opt.label}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .seg-btn {
    min-height: 26px;
    padding-inline: 10px;
    border-radius: 4px;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-secondary);
    transition:
      background var(--dur-fast) var(--ease-fast),
      color var(--dur-fast) var(--ease-fast);
  }

  .seg-btn:hover:not(:disabled):not(.active) {
    color: var(--text-primary);
    background: var(--surface-3);
  }

  .seg-btn.active {
    background: var(--accent-primary);
    color: var(--text-on-accent);
  }

  .seg-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
