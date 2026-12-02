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
  <div class="dialog-box">
    <h3>{title}</h3>
    <p>{body}</p>
    <div class="dialog-actions">
      <button type="button" class="btn" onclick={oncancel}>{cancelLabel}</button>
      <button
        type="button"
        class="btn"
        class:btn-danger={danger}
        class:btn-primary={!danger}
        onclick={onconfirm}
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</dialog>

<style>
  .confirm-dialog {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    max-width: 420px;
    width: calc(100% - 32px);
  }

  .confirm-dialog::backdrop {
    background: rgba(0, 0, 0, 0.56);
  }

  .dialog-box {
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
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
    margin-top: var(--space-2);
  }

  .btn-danger {
    background: var(--status-danger);
    border-color: transparent;
    color: #ffffff;
  }
</style>
