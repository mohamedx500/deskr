<script lang="ts">
  import Calendar from '@lucide/svelte/icons/calendar';
  import Clock from '@lucide/svelte/icons/clock';
  import FileText from '@lucide/svelte/icons/file-text';
  import Pin from '@lucide/svelte/icons/pin';
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import Timer from '@lucide/svelte/icons/timer';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import Upload from '@lucide/svelte/icons/upload';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { ClockSkin, WidgetInstance, WidgetKind } from '../lib/types';

  let cfg = $derived(store.data?.config.widgets ?? null);
  let status = $derived(store.data?.widget_status ?? null);

  function kindLabel(kind: WidgetKind): string {
    switch (kind) {
      case 'clock':
        return store.l('Clock', 'الساعة');
      case 'date_calendar':
        return store.l('Date & Calendar', 'التاريخ والتقويم');
      case 'notes':
        return store.l('Quick Notes', 'ملاحظات سريعة');
      case 'pomodoro':
        return store.l('Pomodoro Timer', 'مؤقت بومودورو');
    }
  }

  async function addWidget(kind: WidgetKind) {
    if (!store.connected) {
      store.notify(store.l('Start Deskr Engine to add desktop widgets', 'شغّل المحرك لإضافة الأدوات المصغرة'));
      return;
    }
    await store.runIpc(
      { AddWidget: { kind } },
      store.l(`Added ${kindLabel(kind)} widget`, `تمت إضافة أداة ${kindLabel(kind)}`),
    );
  }

  async function removeWidget(id: number) {
    if (store.connected) {
      await store.runIpc({ RemoveWidget: { widget_id: id } }, store.l('Widget removed', 'تمت إزالة الأداة'));
    } else {
      await store.updateConfig((c) => {
        c.widgets.instances = c.widgets.instances.filter((w) => w.id !== id);
      });
    }
  }

  async function mutateWidget(id: number, fn: (w: WidgetInstance) => void) {
    await store.updateConfig((c) => {
      const target = c.widgets.instances.find((w) => w.id === id);
      if (target) fn(target);
    });
  }

  async function importIcs(widgetId: number) {
    const paths = await store.pickDialog('ics_file');
    if (paths.length === 0) return;
    if (!store.connected) {
      await mutateWidget(widgetId, (w) => {
        w.calendar.ics_source_path = paths[0];
      });
      return;
    }
    await store.runIpc(
      { ImportCalendarIcs: { widget_id: widgetId, path: paths[0] } },
      store.l('Calendar .ics imported', 'تم استيراد ملف التقويم .ics'),
    );
  }

  function formatSecs(total: number): string {
    const m = Math.floor(total / 60);
    const s = total % 60;
    return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
</script>

<div class="view-stack">
  {#if cfg}
    <section class="panel">
      <div class="panel-head">
        <h2>{store.l('Pure-Rust Desktop Widgets Host', 'مضيف الأدوات المصغرة (Rust الخالص)')}</h2>
        {#if status}
          <span class="badge tabular">
            <bdi>{status.active_count}</bdi> {store.l('active', 'نشط')}
          </span>
        {/if}
      </div>

      <Toggle
        checked={cfg.enabled}
        label={store.l('Enable Desktop Widgets', 'تفعيل الأدوات المصغرة على سطح المكتب')}
        description={store.l(
          'Widgets render natively in deskr.exe via Direct2D with zero WebView2 overhead.',
          'تُعرض الأدوات أصلياً عبر Direct2D داخل المحرك دون استهلاك WebView2.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.widgets.enabled = v;
          })}
      />

      <div class="add-grid">
        <button type="button" class="add-card" disabled={!store.connected} onclick={() => addWidget('clock')}>
          <Clock size={16} strokeWidth={1.5} />
          <span>{store.l('Add Clock', 'إضافة ساعة')}</span>
          <Plus size={13} strokeWidth={1.6} />
        </button>
        <button
          type="button"
          class="add-card"
          disabled={!store.connected}
          onclick={() => addWidget('date_calendar')}
        >
          <Calendar size={16} strokeWidth={1.5} />
          <span>{store.l('Add Calendar', 'إضافة تقويم')}</span>
          <Plus size={13} strokeWidth={1.6} />
        </button>
        <button type="button" class="add-card" disabled={!store.connected} onclick={() => addWidget('notes')}>
          <FileText size={16} strokeWidth={1.5} />
          <span>{store.l('Add Notes', 'إضافة ملاحظات')}</span>
          <Plus size={13} strokeWidth={1.6} />
        </button>
        <button
          type="button"
          class="add-card"
          disabled={!store.connected}
          onclick={() => addWidget('pomodoro')}
        >
          <Timer size={16} strokeWidth={1.5} />
          <span>{store.l('Add Pomodoro', 'إضافة بومودورو')}</span>
          <Plus size={13} strokeWidth={1.6} />
        </button>
      </div>
    </section>

    {#if cfg.instances.length === 0}
      <section class="panel">
        <p class="muted zero-msg">
          {store.l(
            'No desktop widgets configured. Add a Clock, Calendar, Notes, or Pomodoro widget above.',
            'لا توجد أدوات مصغرة مضافة حالياً. أضف أداة من الأزرار أعلاه.',
          )}
        </p>
      </section>
    {:else}
      <div class="widget-list">
        {#each cfg.instances as w (w.id)}
          {@const running = status?.running_pomodoros.includes(w.id) ?? false}
          <section class="panel widget-card">
            <div class="panel-head">
              <h2>
                <span>{kindLabel(w.kind)}</span>
                <span class="badge mono"><bdi>#{w.id}</bdi></span>
              </h2>
              <div class="widget-head-actions">
                <button
                  type="button"
                  class="btn btn-sm"
                  class:btn-primary={w.pinned}
                  onclick={() =>
                    mutateWidget(w.id, (t) => {
                      t.pinned = !t.pinned;
                    })}
                >
                  <Pin size={12} strokeWidth={1.5} />
                  <span>{w.pinned ? store.l('Pinned', 'مثبّت') : store.l('Pin', 'تثبيت')}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-danger btn-sm"
                  aria-label={store.l('Remove widget', 'إزالة الأداة')}
                  onclick={() => removeWidget(w.id)}
                >
                  <Trash2 size={12} strokeWidth={1.5} />
                </button>
              </div>
            </div>

            {#if w.kind === 'clock'}
              <div class="widget-body">
                <div class="field-label">
                  <span>{store.l('Clock Skin', 'مظهر الساعة')}</span>
                  <SegmentedControl
                    ariaLabel={store.l('Clock skin', 'مظهر الساعة')}
                    value={w.clock.skin}
                    options={[
                      { value: 'digital', label: store.l('Digital', 'رقمي') },
                      { value: 'analog_minimal', label: store.l('Minimal Analog', 'تناظري مبسط') },
                      { value: 'analog_classic', label: store.l('Classic Analog', 'تناظري كلاسيكي') },
                    ]}
                    onchange={(v) =>
                      mutateWidget(w.id, (t) => {
                        t.clock.skin = v as ClockSkin;
                      })}
                  />
                </div>
                <Toggle
                  checked={w.clock.use_24h}
                  label={store.l('24-Hour Format', 'تنسيق 24 ساعة')}
                  onchange={(v) =>
                    mutateWidget(w.id, (t) => {
                      t.clock.use_24h = v;
                    })}
                />
                <Toggle
                  checked={w.clock.show_seconds}
                  label={store.l('Show Seconds', 'إظهار الثواني')}
                  onchange={(v) =>
                    mutateWidget(w.id, (t) => {
                      t.clock.show_seconds = v;
                    })}
                />
                <Toggle
                  checked={w.clock.arabic_indic_digits}
                  label={store.l('Arabic-Indic Numerals', 'الأرقام العربية الشرقية')}
                  onchange={(v) =>
                    mutateWidget(w.id, (t) => {
                      t.clock.arabic_indic_digits = v;
                    })}
                />
              </div>
            {:else if w.kind === 'date_calendar'}
              <div class="widget-body">
                <div class="field-row">
                  <div class="ics-meta">
                    <span>{store.l('Local .ics Calendar Source', 'مصدر ملف التقويم المحلي .ics')}</span>
                    <span class="mono muted">
                      <bdi>{w.calendar.ics_source_path ?? store.l('None imported', 'لم يتم الاستيراد')}</bdi>
                    </span>
                  </div>
                  <button type="button" class="btn btn-sm" onclick={() => importIcs(w.id)}>
                    <Upload size={12} strokeWidth={1.5} />
                    <span>{store.l('Import .ics', 'استيراد .ics')}</span>
                  </button>
                </div>
              </div>
            {:else if w.kind === 'notes'}
              <div class="widget-body">
                <label class="field-label">
                  <span>{store.l('Note Title', 'عنوان الملاحظة')}</span>
                  <input
                    class="field-input"
                    type="text"
                    value={w.notes.title}
                    onchange={(e) => {
                      const val = (e.target as HTMLInputElement).value;
                      void mutateWidget(w.id, (t) => {
                        t.notes.title = val;
                      });
                    }}
                  />
                </label>
                <label class="field-label">
                  <span>{store.l('Note Content', 'محتوى الملاحظة')}</span>
                  <textarea
                    class="field-textarea"
                    value={w.notes.body}
                    onchange={(e) => {
                      const val = (e.target as HTMLTextAreaElement).value;
                      void mutateWidget(w.id, (t) => {
                        t.notes.body = val;
                      });
                    }}
                  ></textarea>
                </label>
              </div>
            {:else if w.kind === 'pomodoro'}
              <div class="widget-body">
                <div class="pomo-bar">
                  <div class="pomo-readout">
                    <span class="pomo-time mono"><bdi>{formatSecs(w.pomodoro.remaining_secs)}</bdi></span>
                    <span class="badge">
                      {w.pomodoro.phase === 'focus'
                        ? store.l('Focus', 'تركيز')
                        : store.l('Break', 'استراحة')}
                    </span>
                    <span class="muted mono">
                      <bdi>{w.pomodoro.completed_sessions}</bdi> {store.l('sessions', 'جلسات')}
                    </span>
                  </div>

                  <div class="pomo-btns">
                    <button
                      type="button"
                      class="btn btn-primary btn-sm"
                      disabled={!store.connected}
                      onclick={() =>
                        store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'toggle_run' } })}
                    >
                      <Play size={12} strokeWidth={1.6} />
                      <span>{running ? store.l('Pause', 'إيقاف') : store.l('Start', 'بدء')}</span>
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={!store.connected}
                      onclick={() =>
                        store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'reset' } })}
                    >
                      <RotateCcw size={12} strokeWidth={1.5} />
                      <span>{store.l('Reset', 'إعادة')}</span>
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={!store.connected}
                      onclick={() =>
                        store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'skip_phase' } })}
                    >
                      <SkipForward size={12} strokeWidth={1.5} />
                      <span>{store.l('Skip', 'تخطي')}</span>
                    </button>
                  </div>
                </div>

                <div class="pomo-sliders">
                  <label class="field-label">
                    <span>
                      {store.l('Focus Duration', 'مدة التركيز')} ·
                      <bdi class="mono">{w.pomodoro.focus_mins} min</bdi>
                    </span>
                    <input
                      class="field-range"
                      type="range"
                      min="5"
                      max="90"
                      step="5"
                      value={w.pomodoro.focus_mins}
                      onchange={(e) => {
                        const mins = Number((e.target as HTMLInputElement).value);
                        void mutateWidget(w.id, (t) => {
                          t.pomodoro.focus_mins = mins;
                        });
                      }}
                    />
                  </label>
                  <label class="field-label">
                    <span>
                      {store.l('Break Duration', 'مدة الاستراحة')} ·
                      <bdi class="mono">{w.pomodoro.break_mins} min</bdi>
                    </span>
                    <input
                      class="field-range"
                      type="range"
                      min="1"
                      max="30"
                      step="1"
                      value={w.pomodoro.break_mins}
                      onchange={(e) => {
                        const mins = Number((e.target as HTMLInputElement).value);
                        void mutateWidget(w.id, (t) => {
                          t.pomodoro.break_mins = mins;
                        });
                      }}
                    />
                  </label>
                </div>
              </div>
            {/if}
          </section>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .add-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(165px, 1fr));
    gap: var(--space-2);
    margin-top: var(--space-3);
  }

  .add-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 10px 12px;
    border-radius: var(--radius-control);
    border: 1px solid var(--border-strong);
    background: var(--surface-1);
    font-size: var(--text-sm);
    font-weight: 500;
  }

  .add-card:hover:not(:disabled) {
    background: var(--surface-3);
  }

  .add-card:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .widget-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(340px, 1fr));
    gap: var(--space-4);
  }

  .widget-head-actions {
    display: flex;
    gap: 6px;
  }

  .widget-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .ics-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--text-xs);
    min-width: 0;
  }

  .pomo-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background: var(--surface-1);
  }

  .pomo-readout {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .pomo-time {
    font-size: var(--text-xl);
    font-weight: 600;
  }

  .pomo-btns {
    display: flex;
    gap: 6px;
  }

  .pomo-sliders {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-3);
    margin-top: var(--space-1);
  }

  .zero-msg {
    margin: 0;
    font-size: var(--text-sm);
  }
</style>
