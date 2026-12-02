<script lang="ts">
  import Calendar from '@lucide/svelte/icons/calendar';
  import Clock from '@lucide/svelte/icons/clock';
  import FileText from '@lucide/svelte/icons/file-text';
  import Pin from '@lucide/svelte/icons/pin';
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Timer from '@lucide/svelte/icons/timer';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import Upload from '@lucide/svelte/icons/upload';
  import EmptyState from '../components/ui/EmptyState.svelte';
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
        return store.l('Pomodoro', 'بومودورو');
    }
  }

  async function addWidget(kind: WidgetKind) {
    if (!store.connected) {
      store.notify(store.l('Start Engine to add desktop widgets', 'شغّل المحرك لإضافة الأدوات المصغرة'));
      return;
    }
    await store.runIpc(
      { AddWidget: { kind } },
      store.l(`Added ${kindLabel(kind)}`, `تمت إضافة ${kindLabel(kind)}`),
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
      store.l('Calendar imported', 'تم استيراد التقويم'),
    );
  }

  function formatSecs(total: number): string {
    const m = Math.floor(total / 60);
    const s = total % 60;
    return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{store.l('Desktop Widgets', 'الأدوات المصغرة')}</h1>
      <p class="page-sub">
        {store.l(
          'Native Direct2D widgets rendered inside the pure-Rust engine with zero browser overhead.',
          'أدوات سطح مكتب أصلية تعمل مباشرة داخل محرك Rust دون أي عبء إضافي.',
        )}
      </p>
    </div>

    <div class="head-actions">
      <button type="button" class="btn btn-sm" disabled={!store.connected} onclick={() => addWidget('clock')}>
        <Clock size={13} strokeWidth={1.6} />
        <span>{store.l('Clock', 'ساعة')}</span>
      </button>
      <button
        type="button"
        class="btn btn-sm"
        disabled={!store.connected}
        onclick={() => addWidget('date_calendar')}
      >
        <Calendar size={13} strokeWidth={1.6} />
        <span>{store.l('Calendar', 'تقويم')}</span>
      </button>
      <button type="button" class="btn btn-sm" disabled={!store.connected} onclick={() => addWidget('notes')}>
        <FileText size={13} strokeWidth={1.6} />
        <span>{store.l('Notes', 'ملاحظات')}</span>
      </button>
      <button
        type="button"
        class="btn btn-sm"
        disabled={!store.connected}
        onclick={() => addWidget('pomodoro')}
      >
        <Timer size={13} strokeWidth={1.6} />
        <span>{store.l('Pomodoro', 'بومودورو')}</span>
      </button>
    </div>
  </div>

  {#if cfg}
    <div class="sheet">
      <Toggle
        checked={cfg.enabled}
        label={store.l('Enable Desktop Widgets', 'تفعيل الأدوات المصغرة')}
        description={store.l(
          'Show active widgets directly on your Windows desktop layer.',
          'عرض الأدوات النشطة مباشرة على طبقة سطح المكتب.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.widgets.enabled = v;
          })}
      />
    </div>

    {#if cfg.instances.length === 0}
      <EmptyState
        title={store.l('No active widgets', 'لا توجد أدوات نشطة')}
        subtitle={store.l(
          'Add a Clock, Calendar, Quick Notes, or Pomodoro timer to your desktop.',
          'أضف ساعة أو تقويماً أو ملاحظات سريعة أو مؤقت بومودورو إلى سطح مكتبك.',
        )}
      >
        {#snippet icon()}
          <Sparkles size={24} strokeWidth={1.5} />
        {/snippet}
        {#snippet action()}
          {#if store.connected}
            <button type="button" class="btn btn-cta" onclick={() => addWidget('clock')}>
              <Plus size={15} strokeWidth={2} />
              <span>{store.l('Add Clock Widget', 'إضافة أداة الساعة')}</span>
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
      <div class="widget-grid">
        {#each cfg.instances as w (w.id)}
          {@const running = status?.running_pomodoros.includes(w.id) ?? false}
          <section class="sheet widget-card">
            <div class="widget-top">
              <div class="widget-title">
                <h2>{kindLabel(w.kind)}</h2>
                <span class="tag mono"><bdi>#{w.id}</bdi></span>
              </div>
              <div class="widget-actions">
                <button
                  type="button"
                  class="btn btn-icon"
                  class:pinned={w.pinned}
                  title={w.pinned ? store.l('Pinned', 'مثبّت') : store.l('Pin position', 'تثبيت')}
                  aria-label={w.pinned ? store.l('Pinned', 'مثبّت') : store.l('Pin', 'تثبيت')}
                  onclick={() =>
                    mutateWidget(w.id, (t) => {
                      t.pinned = !t.pinned;
                    })}
                >
                  <Pin size={14} strokeWidth={1.6} />
                </button>
                <button
                  type="button"
                  class="btn btn-icon danger-ico"
                  aria-label={store.l('Remove widget', 'إزالة الأداة')}
                  onclick={() => removeWidget(w.id)}
                >
                  <Trash2 size={14} strokeWidth={1.6} />
                </button>
              </div>
            </div>

            {#if w.kind === 'clock'}
              <div class="setting-row">
                <span class="setting-title">{store.l('Skin', 'المظهر')}</span>
                <SegmentedControl
                  ariaLabel={store.l('Clock skin', 'مظهر الساعة')}
                  value={w.clock.skin}
                  options={[
                    { value: 'digital', label: store.l('Digital', 'رقمي') },
                    { value: 'analog_minimal', label: store.l('Minimal', 'مبسط') },
                    { value: 'analog_classic', label: store.l('Classic', 'كلاسيكي') },
                  ]}
                  onchange={(v) =>
                    mutateWidget(w.id, (t) => {
                      t.clock.skin = v as ClockSkin;
                    })}
                />
              </div>
              <Toggle
                checked={w.clock.use_24h}
                label={store.l('24-Hour Time', 'تنسيق 24 ساعة')}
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
            {:else if w.kind === 'date_calendar'}
              <div class="setting-row">
                <div class="setting-copy">
                  <span class="setting-title">{store.l('Calendar Feed (.ics)', 'ملف التقويم (.ics)')}</span>
                  <span class="setting-desc">
                    <bdi>{w.calendar.ics_source_path?.split(/[\\/]/).pop() ?? store.l('No file imported', 'لم يتم الاستيراد')}</bdi>
                  </span>
                </div>
                <button type="button" class="btn btn-sm" onclick={() => importIcs(w.id)}>
                  <Upload size={12} strokeWidth={1.6} />
                  <span>{store.l('Import', 'استيراد')}</span>
                </button>
              </div>
            {:else if w.kind === 'notes'}
              <div class="note-pad">
                <input
                  class="field-input"
                  type="text"
                  placeholder={store.l('Note title...', 'عنوان الملاحظة...')}
                  value={w.notes.title}
                  onchange={(e) => {
                    const val = (e.target as HTMLInputElement).value;
                    void mutateWidget(w.id, (t) => {
                      t.notes.title = val;
                    });
                  }}
                />
                <textarea
                  class="field-textarea"
                  placeholder={store.l('Write a quick note...', 'اكتب ملاحظة سريعة...')}
                  value={w.notes.body}
                  onchange={(e) => {
                    const val = (e.target as HTMLTextAreaElement).value;
                    void mutateWidget(w.id, (t) => {
                      t.notes.body = val;
                    });
                  }}
                ></textarea>
              </div>
            {:else if w.kind === 'pomodoro'}
              <div class="pomo-stage">
                <div class="pomo-clock">
                  <span class="pomo-digits mono"><bdi>{formatSecs(w.pomodoro.remaining_secs)}</bdi></span>
                  <span class="tag tag-accent">
                    {w.pomodoro.phase === 'focus'
                      ? store.l('Focus', 'تركيز')
                      : store.l('Break', 'استراحة')}
                  </span>
                </div>

                <div class="pomo-actions">
                  <button
                    type="button"
                    class="btn btn-cta btn-sm"
                    disabled={!store.connected}
                    onclick={() =>
                      store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'toggle_run' } })}
                  >
                    <Play size={11.5} strokeWidth={2} />
                    <span>{running ? store.l('Pause', 'إيقاف') : store.l('Start', 'بدء')}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn-icon"
                    title={store.l('Reset', 'إعادة')}
                    aria-label={store.l('Reset', 'إعادة')}
                    disabled={!store.connected}
                    onclick={() =>
                      store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'reset' } })}
                  >
                    <RotateCcw size={14} strokeWidth={1.6} />
                  </button>
                  <button
                    type="button"
                    class="btn btn-icon"
                    title={store.l('Skip phase', 'تخطي')}
                    aria-label={store.l('Skip phase', 'تخطي')}
                    disabled={!store.connected}
                    onclick={() =>
                      store.runIpc({ PomodoroControl: { widget_id: w.id, action: 'skip_phase' } })}
                  >
                    <SkipForward size={14} strokeWidth={1.6} />
                  </button>
                </div>
              </div>

              <div class="pomo-sliders">
                <label class="slider-col">
                  <span class="slider-lbl">
                    {store.l('Focus', 'التركيز')} · <bdi class="mono">{w.pomodoro.focus_mins}m</bdi>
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
                <label class="slider-col">
                  <span class="slider-lbl">
                    {store.l('Break', 'الاستراحة')} · <bdi class="mono">{w.pomodoro.break_mins}m</bdi>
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
            {/if}
          </section>
        {/each}
      </div>
    {/if}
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

  .head-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .widget-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(340px, 1fr));
    gap: 16px;
    align-items: start;
  }

  .widget-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px var(--space-5) 10px;
  }

  .widget-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .widget-title h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .widget-actions {
    display: flex;
    gap: 2px;
  }

  .pinned {
    color: var(--accent-bright);
    background: var(--accent-soft);
  }

  .danger-ico:hover {
    color: var(--status-danger);
    background: var(--status-danger-bg);
  }

  .note-pad {
    padding: 4px var(--space-5) var(--space-5);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .pomo-stage {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 12px var(--space-5);
  }

  .pomo-clock {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .pomo-digits {
    font-size: 24px;
    font-weight: 650;
  }

  .pomo-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .pomo-sliders {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    padding: 4px var(--space-5) 18px;
  }

  .slider-col {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .slider-lbl {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
</style>
