<script lang="ts">
  import History from '@lucide/svelte/icons/history';
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import EmptyState from '../components/ui/EmptyState.svelte';
  import { store } from '../lib/store.svelte';
  import type { SnapshotSummary } from '../lib/types';

  let creating = $state(false);
  let snapshotName = $state('');
  let snapshots = $derived(store.data?.snapshots ?? []);

  function snapshotLabel(s: SnapshotSummary): { title: string; auto: boolean } {
    if (s.kind && typeof s.kind === 'object') {
      if ('Named' in s.kind) {
        const named = (s.kind as { Named: { name?: string } }).Named;
        return { title: named.name || `Snapshot #${s.id}`, auto: false };
      }
      if ('AutoBeforeDestructive' in s.kind) {
        const auto = (s.kind as { AutoBeforeDestructive: { reason?: string } })
          .AutoBeforeDestructive;
        return {
          title: `${store.l('Safety backup before', 'نسخة أمان قبل')} ${auto.reason ?? 'change'}`,
          auto: true,
        };
      }
    }
    return { title: `Snapshot #${s.id}`, auto: false };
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
    const name = snapshotName.trim() || store.l('Layout Backup', 'نسخة التخطيط');
    const ok = await store.runIpc(
      { CreateSnapshot: { name } },
      store.l('Snapshot saved', 'تم حفظ اللقطة'),
    );
    if (ok) {
      snapshotName = '';
      creating = false;
    }
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{store.l('Snapshots', 'اللقطات')}</h1>
      <p class="page-sub">
        {store.l(
          'Instant restore points captured manually or automatically before layout changes.',
          'نقاط استعادة فورية تُحفظ يدوياً أو تلقائياً قبل أي تغيير في التخطيط.',
        )}
      </p>
    </div>

    {#if store.connected}
      <button
        type="button"
        class="btn btn-cta"
        disabled={store.busy}
        onclick={() => (creating = !creating)}
      >
        <Plus size={15} strokeWidth={2} />
        <span>{store.l('Save Snapshot', 'حفظ لقطة')}</span>
      </button>
    {/if}
  </div>

  {#if creating && store.connected}
    <form
      class="snap-bar sheet-pad view-enter"
      onsubmit={(e) => {
        e.preventDefault();
        void createSnapshot();
      }}
    >
      <input
        class="field-input"
        type="text"
        placeholder={store.l('Label this layout snapshot (e.g. Dual Monitor)...', 'تسمية اللقطة...')}
        bind:value={snapshotName}
      />
      <button type="submit" class="btn btn-cta" disabled={store.busy}>
        {store.l('Save', 'حفظ')}
      </button>
      <button type="button" class="btn btn-ghost" onclick={() => (creating = false)}>
        {store.l('Cancel', 'إلغاء')}
      </button>
    </form>
  {/if}

  {#if snapshots.length === 0}
    <EmptyState
      title={store.connected
        ? store.l('No layout snapshots yet', 'لا توجد لقطات تخطيط بعد')
        : store.l('Start Engine to view snapshots', 'شغّل المحرك لاستعراض اللقطات')}
      subtitle={store.l(
        'Save your desktop box arrangement anytime and restore it in a single click.',
        'احفظ ترتيب صناديقك في أي وقت واستعده بنقرة واحدة.',
      )}
    >
      {#snippet icon()}
        <History size={24} strokeWidth={1.5} />
      {/snippet}
      {#snippet action()}
        {#if store.connected}
          <button type="button" class="btn btn-cta" onclick={() => (creating = true)}>
            <Plus size={15} strokeWidth={2} />
            <span>{store.l('Create First Snapshot', 'إنشاء أول لقطة')}</span>
          </button>
        {:else}
          <button
            type="button"
            class="btn btn-cta"
            disabled={store.startingEngine}
            onclick={() => store.startEngine()}
          >
            <Play size={13} strokeWidth={2} />
            <span>{store.l('Start Engine', 'تشغيل المحرك')}</span>
          </button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <div class="sheet">
      {#each snapshots as snap (snap.id)}
        {@const meta = snapshotLabel(snap)}
        <div class="setting-row">
          <div class="setting-copy">
            <div class="snap-head">
              <span class="setting-title">{meta.title}</span>
              <span class="tag" class:tag-accent={!meta.auto}>
                {meta.auto ? store.l('Auto', 'تلقائي') : store.l('Named', 'يدوي')}
              </span>
            </div>
            <span class="setting-desc">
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
            <RotateCcw size={12.5} strokeWidth={1.6} />
            <span>{store.l('Restore', 'استعادة')}</span>
          </button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .page-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .page-sub {
    margin: 5px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .snap-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
  }

  .snap-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
