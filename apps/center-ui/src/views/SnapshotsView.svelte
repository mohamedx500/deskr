<script lang="ts">
  import History from '@lucide/svelte/icons/history';
  import Plus from '@lucide/svelte/icons/plus';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import { store } from '../lib/store.svelte';
  import type { SnapshotSummary } from '../lib/types';

  let snapshotName = $state('');
  let snapshots = $derived(store.data?.snapshots ?? []);

  function snapshotLabel(s: SnapshotSummary): { title: string; badge: string } {
    if (s.kind && typeof s.kind === 'object') {
      if ('Named' in s.kind) {
        const named = (s.kind as { Named: { name?: string } }).Named;
        return {
          title: named.name || `Snapshot #${s.id}`,
          badge: store.l('Named', 'يدوي'),
        };
      }
      if ('AutoBeforeDestructive' in s.kind) {
        const auto = (s.kind as { AutoBeforeDestructive: { reason?: string } })
          .AutoBeforeDestructive;
        return {
          title: `${store.l('Auto safety before', 'حفظ تلقائي قبل')} ${auto.reason ?? 'change'}`,
          badge: store.l('Auto', 'تلقائي'),
        };
      }
    }
    return { title: `Snapshot #${s.id}`, badge: store.l('Snapshot', 'لقطة') };
  }

  function formatEpoch(secs: number): string {
    try {
      return new Date(secs * 1000).toLocaleString(store.locale === 'ar' ? 'ar' : 'en-US', {
        dateStyle: 'medium',
        timeStyle: 'short',
      });
    } catch {
      return String(secs);
    }
  }

  async function createSnapshot() {
    const name = snapshotName.trim() || store.l('Manual Layout Backup', 'نسخة تخطيط يدوية');
    const ok = await store.runIpc(
      { CreateSnapshot: { name } },
      store.l('Workspace snapshot saved', 'تم حفظ لقطة مساحة العمل'),
    );
    if (ok) snapshotName = '';
  }
</script>

<div class="view-stack">
  <section class="panel">
    <div class="panel-head">
      <h2>
        <History size={15} strokeWidth={1.5} />
        <span>{store.l('Create Named Layout Snapshot', 'إنشاء لقطة تخطيط مسماة')}</span>
      </h2>
    </div>

    <form
      class="snap-form"
      onsubmit={(e) => {
        e.preventDefault();
        void createSnapshot();
      }}
    >
      <input
        class="field-input"
        type="text"
        placeholder={store.l('Snapshot label (e.g. Dual Monitor Work)...', 'اسم اللقطة...')}
        bind:value={snapshotName}
        disabled={!store.connected || store.busy}
      />
      <button type="submit" class="btn btn-primary" disabled={!store.connected || store.busy}>
        <Plus size={14} strokeWidth={1.6} />
        <span>{store.l('Save Snapshot', 'حفظ اللقطة')}</span>
      </button>
    </form>
  </section>

  <section class="panel">
    <div class="panel-head">
      <h2>{store.l('Retained Snapshots', 'اللقطات المحفوظة')}</h2>
      <span class="badge tabular"><bdi>{snapshots.length}</bdi></span>
    </div>

    {#if snapshots.length === 0}
      <p class="muted empty-msg">
        {store.connected
          ? store.l('No snapshots recorded yet.', 'لا توجد لقطات مسجلة بعد.')
          : store.l('Start Deskr Engine to browse and restore layout snapshots.', 'شغّل المحرك لاستعراض اللقطات واستعادتها.')}
      </p>
    {:else}
      <div class="snap-list">
        {#each snapshots as snap (snap.id)}
          {@const meta = snapshotLabel(snap)}
          <div class="snap-row">
            <div class="snap-info">
              <div class="snap-title-row">
                <span class="snap-title">{meta.title}</span>
                <span class="badge">{meta.badge}</span>
              </div>
              <span class="snap-sub">
                <bdi>{formatEpoch(snap.created_epoch_secs)}</bdi> ·
                <bdi>{snap.box_count}</bdi> {store.l('boxes', 'صناديق')}
              </span>
            </div>

            <button
              type="button"
              class="btn btn-sm"
              disabled={!store.connected || store.busy}
              onclick={() =>
                store.runIpc(
                  { RestoreSnapshot: { snapshot_id: snap.id } },
                  store.l('Snapshot restored', 'تمت استعادة اللقطة'),
                )}
            >
              <RotateCcw size={13} strokeWidth={1.5} />
              <span>{store.l('Restore', 'استعادة')}</span>
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .snap-form {
    display: flex;
    gap: var(--space-2);
    max-width: 520px;
  }

  .snap-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .snap-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 10px 12px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .snap-info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .snap-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .snap-title {
    font-size: var(--text-base);
    font-weight: 500;
  }

  .snap-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .empty-msg {
    margin: 0;
    font-size: var(--text-sm);
  }
</style>
