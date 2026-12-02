<script lang="ts">
  interface Props {
    open: boolean;
    title: string;
    body: string;
    confirmLabel: string;
    cancelLabel: string;
    danger?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  }

  let {
    open,
    title,
    body,
    confirmLabel,
    cancelLabel,
    danger = false,
    onconfirm,
    oncancel,
  }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);

  $effect(() => {
    if (!dialogEl) return;
    if (open && !dialogEl.open) {
      dialogEl.showModal();
    } else if (!open && dialogEl.open) {
      dialogEl.close();
    }
  });
</script>

<dialog
  bind:this={dialogEl}
  class="confirm-dialog"
  oncancel={(e) => {
    e.preventDefault();
    oncancel();
  }}
>
  <div class="dialog-sheet">
    <h3>{title}</h3>
    <p>{body}</p>
    <div class="dialog-actions">
      <button type="button" class="btn btn-ghost" onclick={oncancel}>{cancelLabel}</button>
      <button
        type="button"
        class="btn"
        class:btn-danger-solid={danger}
        class:btn-cta={!danger}
        onclick={onconfirm}
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</dialog>

<style>
  @keyframes modalPop {
    from {
      opacity: 0;
      transform: scale(0.95) translateY(6px);
    }
    to {
      opacity: 1;
      transform: scale(1) translateY(0);
    }
  }

  .confirm-dialog {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    max-width: 400px;
    width: calc(100% - 32px);
    overflow: visible;
  }

  .confirm-dialog::backdrop {
    background: var(--surface-scrim);
  }

  .dialog-sheet {
    background: var(--surface-elevated);
    border-radius: var(--radius-lg);
    padding: var(--space-6);
    box-shadow: var(--shadow-popover);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    animation: modalPop var(--dur-fast) var(--ease-spring) both;
  }

  h3 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  p {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: var(--leading-normal);
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }

  .btn-danger-solid {
    background: var(--status-danger-solid);
    color: #ffffff;
    font-weight: 600;
  }
</style>
