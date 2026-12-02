<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Moon from '@lucide/svelte/icons/moon';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Upload from '@lucide/svelte/icons/upload';
  import InspectorDrawer from '../components/ui/InspectorDrawer.svelte';
  import MediaImage from '../components/ui/MediaImage.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { WallpaperDto, WallpaperFit, WallpaperMode } from '../lib/types';

  let toneFilter = $state<string>('all');
  let selectedId = $state<string | null>(null);
  let settingsOpen = $state(false);

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let cfg = $derived(store.data?.config.wallpaper ?? null);
  let status = $derived(store.data?.wallpaper_status ?? null);

  let filtered = $derived(
    toneFilter === 'all' ? wallpapers : wallpapers.filter((w) => w.tone === toneFilter),
  );

  let selected = $derived<WallpaperDto | null>(
    wallpapers.find((w) => w.id === selectedId) ??
      wallpapers.find((w) => w.path === cfg?.default_image) ??
      filtered[0] ??
      wallpapers[0] ??
      null,
  );

  let scheduleMins = $derived(
    cfg && typeof cfg.schedule === 'object' && 'interval_secs' in cfg.schedule
      ? Math.max(1, Math.round(cfg.schedule.interval_secs / 60))
      : 30,
  );

  async function applyStatic(wp: WallpaperDto) {
    await store.updateConfig(
      (c) => {
        c.wallpaper.mode = 'static_per_monitor';
        c.wallpaper.default_image = wp.path;
      },
      store.l(`Applied ${wp.title}`, `تم تطبيق ${wp.title}`),
    );
  }

  async function applyDayNightPair(wp: WallpaperDto) {
    if (!wp.night_pair_path) return;
    await store.updateConfig(
      (c) => {
        c.wallpaper.mode = 'day_night';
        c.wallpaper.day_image = wp.path;
        c.wallpaper.night_image = wp.night_pair_path;
      },
      store.l('Day & Night wallpaper pair active', 'تم تفعيل زوج خلفية النهار والليل'),
    );
  }

  async function importFiles() {
    const paths = await store.pickDialog('wallpapers');
    if (paths.length === 0) return;
    if (store.connected) {
      await store.runIpc(
        { ImportWallpaperPaths: { paths } },
        store.l(`Imported ${paths.length} wallpaper(s)`, `تم استيراد ${paths.length} خلفية`),
      );
      await store.reloadCatalogs();
    } else {
      await store.updateConfig(
        (c) => {
          c.wallpaper.imported_images = Array.from(new Set([...c.wallpaper.imported_images, ...paths]));
          c.wallpaper.default_image = paths[0];
          c.wallpaper.mode = 'static_per_monitor';
        },
        store.l('Saved wallpaper selection', 'تم حفظ الخلفية المختارة'),
      );
    }
  }

  async function importPicturesFolder() {
    if (!store.connected) {
      store.notify(store.l('Start Engine to import your Pictures folder', 'شغّل المحرك لاستيراد مجلد الصور'));
      return;
    }
    await store.runIpc(
      { ImportWallpaperPaths: { paths: [] } },
      store.l('Imported Pictures folder', 'تم استيراد مجلد الصور'),
    );
    await store.reloadCatalogs();
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{store.l('Wallpapers', 'الخلفيات')}</h1>
      <p class="page-sub">
        {store.l(
          'Curated CC0 photography with zero-waste pause on games, fullscreen, and battery saver.',
          'مجموعة صور عالية الدقة بترخيص CC0 مع إيقاف تلقائي ذكي أثناء الألعاب وموفر البطارية.',
        )}
      </p>
    </div>

    <div class="head-actions">
      <button type="button" class="btn btn-ghost" onclick={importFiles}>
        <Upload size={14} strokeWidth={1.6} />
        <span>{store.l('Import', 'استيراد')}</span>
      </button>
      <button
        type="button"
        class="btn btn-icon"
        title={store.l('Import Pictures folder', 'استيراد مجلد الصور')}
        aria-label={store.l('Import Pictures folder', 'استيراد مجلد الصور')}
        disabled={!store.connected}
        onclick={importPicturesFolder}
      >
        <FolderOpen size={16} strokeWidth={1.6} />
      </button>
      <button type="button" class="btn" onclick={() => (settingsOpen = true)}>
        <SlidersHorizontal size={14} strokeWidth={1.6} />
        <span>{store.l('Engine', 'المحرك')}</span>
      </button>
    </div>
  </div>

  {#if selected}
    <section class="hero-stage">
      <MediaImage
        src={selected.image_url ?? selected.thumb_url}
        alt={selected.title}
        ratio="21 / 9"
        eager={true}
      />

      <div class="hero-scrim">
        <div class="hero-meta">
          <div class="hero-tags">
            <span class="glass-tag mono"><bdi>{selected.width}×{selected.height}</bdi></span>
            <span class="glass-tag"><bdi>{selected.license}</bdi></span>
            {#if status?.paused_reason}
              <span class="glass-tag warn">{status.paused_reason}</span>
            {/if}
          </div>
          <h2>{selected.title}</h2>
          <p><bdi>{selected.author}</bdi></p>
        </div>

        <div class="hero-actions">
          {#if selected.night_pair_path}
            <button type="button" class="btn glass-btn" onclick={() => applyDayNightPair(selected)}>
              <Moon size={14} strokeWidth={1.6} />
              <span>{store.l('Day / Night', 'نهار / ليل')}</span>
            </button>
          {/if}
          <button type="button" class="btn btn-cta" onclick={() => applyStatic(selected)}>
            <Check size={14} strokeWidth={2} />
            <span>{store.l('Set Wallpaper', 'تعيين كخلفية')}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  <div class="filter-bar">
    <div class="tone-pills">
      {#each ['all', 'dark', 'dusk', 'light', 'neutral', 'warm'] as tone (tone)}
        <button
          type="button"
          class="filter-pill"
          class:active={toneFilter === tone}
          onclick={() => (toneFilter = tone)}
        >
          {tone === 'all' ? store.l('All', 'الكل') : tone}
        </button>
      {/each}
    </div>
    {#if cfg?.mode === 'slideshow' && store.connected}
      <button
        type="button"
        class="btn btn-ghost btn-sm"
        onclick={() => store.runIpc('NextWallpaperSlide')}
      >
        <SkipForward size={13} strokeWidth={1.6} />
        <span>{store.l('Next Slide', 'الصورة التالية')}</span>
      </button>
    {/if}
  </div>

  <div class="gallery">
    {#each filtered as wp (wp.id)}
      {@const isActive = cfg?.default_image === wp.path}
      {@const isSelected = selected?.id === wp.id}
      <div class="wp-tile" class:selected={isSelected}>
        <button
          type="button"
          class="wp-thumb-btn"
          onclick={() => (selectedId = wp.id)}
          ondblclick={() => applyStatic(wp)}
          aria-label={wp.title}
        >
          <MediaImage src={wp.thumb_url} alt={wp.title} ratio="16 / 9" />
          {#if isActive}
            <span class="active-badge">
              <Check size={11} strokeWidth={2.5} />
              <span>{store.l('Active', 'نشط')}</span>
            </span>
          {/if}
        </button>

        <button
          type="button"
          class="quick-apply"
          onclick={() => applyStatic(wp)}
        >
          {store.l('Apply', 'تطبيق')}
        </button>

        <div class="wp-caption">
          <span class="wp-name">{wp.title}</span>
          <span class="wp-author"><bdi>{wp.author}</bdi></span>
        </div>
      </div>
    {/each}
  </div>
</div>

<InspectorDrawer
  open={settingsOpen && cfg !== null}
  title={store.l('Wallpaper Engine', 'إعدادات محرك الخلفيات')}
  subtitle={store.l('Mode, fit, schedule & zero-waste pause', 'الوضع والملاءمة والإيقاف الذكي')}
  onclose={() => (settingsOpen = false)}
>
  {#if cfg}
    <section>
      <p class="group-label">{store.l('Playback & Fit', 'الوضع والملاءمة')}</p>
      <div class="sheet">
        <div class="drawer-block">
          <span class="drawer-lbl">{store.l('Mode', 'الوضع')}</span>
          <SegmentedControl
            ariaLabel={store.l('Wallpaper mode', 'وضع الخلفية')}
            value={cfg.mode}
            options={[
              { value: 'disabled', label: store.l('Off', 'معطل') },
              { value: 'static_per_monitor', label: store.l('Static', 'ثابت') },
              { value: 'slideshow', label: store.l('Slides', 'شرائح') },
              { value: 'day_night', label: store.l('Day/Night', 'نهار/ليل') },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.wallpaper.mode = v as WallpaperMode;
              })}
          />
        </div>

        <div class="drawer-block">
          <span class="drawer-lbl">{store.l('Fit Style', 'الاحتواء')}</span>
          <SegmentedControl
            ariaLabel={store.l('Fit style', 'الاحتواء')}
            value={cfg.fit}
            options={[
              { value: 'fill', label: store.l('Fill', 'ملء') },
              { value: 'fit', label: store.l('Fit', 'ملاءمة') },
              { value: 'stretch', label: store.l('Stretch', 'تمديد') },
              { value: 'center', label: store.l('Center', 'وسط') },
              { value: 'span', label: store.l('Span', 'امتداد') },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.wallpaper.fit = v as WallpaperFit;
              })}
          />
        </div>

        {#if cfg.mode === 'slideshow'}
          <div class="drawer-block">
            <div class="range-head">
              <span class="drawer-lbl">{store.l('Slide Interval', 'الفاصل الزمني')}</span>
              <span class="mono muted"><bdi>{scheduleMins} min</bdi></span>
            </div>
            <input
              class="field-range"
              type="range"
              min="1"
              max="180"
              step="1"
              value={scheduleMins}
              onchange={(e) => {
                const mins = Number((e.target as HTMLInputElement).value);
                void store.updateConfig((c) => {
                  c.wallpaper.schedule = { interval_secs: mins * 60 };
                });
              }}
            />
          </div>

          <Toggle
            checked={cfg.shuffle}
            label={store.l('Shuffle Slides', 'ترتيب عشوائي')}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.wallpaper.shuffle = v;
              })}
          />
        {/if}
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Auto-Pause Policy', 'الإيقاف التلقائي الذكي')}</p>
      <div class="sheet">
        <Toggle
          checked={cfg.auto_pause.pause_on_fullscreen}
          label={store.l('Fullscreen apps & games', 'التطبيقات والألعاب بملء الشاشة')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_fullscreen = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_covered_desktop}
          label={store.l('Covered desktop', 'عند تغطية سطح المكتب')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_covered_desktop = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_battery_saver}
          label={store.l('Battery Saver', 'موفر البطارية')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_battery_saver = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_screen_off_or_locked}
          label={store.l('Screen locked or off', 'عند قفل الشاشة')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_screen_off_or_locked = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_remote_session}
          label={store.l('Remote Desktop sessions', 'جلسات سطح المكتب البعيد')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_remote_session = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_user_idle}
          label={store.l('User idle', 'خمول المستخدم')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_user_idle = v;
            })}
        />
      </div>
    </section>
  {/if}
</InspectorDrawer>

<style>
  .page {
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
    align-items: center;
    gap: 6px;
  }

  .hero-stage {
    position: relative;
    border-radius: var(--radius-lg);
    overflow: hidden;
    max-height: 310px;
  }

  .hero-scrim {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 24px;
    background: linear-gradient(
      to top,
      rgba(9, 10, 13, 0.88) 0%,
      rgba(9, 10, 13, 0.25) 55%,
      transparent 100%
    );
  }

  .hero-meta {
    min-width: 0;
  }

  .hero-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 8px;
  }

  .glass-tag {
    display: inline-flex;
    align-items: center;
    height: 21px;
    padding-inline: 8px;
    border-radius: var(--radius-pill);
    background: rgba(9, 10, 13, 0.62);
    color: #e2e8f0;
    font-size: 10.5px;
    font-weight: 500;
  }

  .glass-tag.warn {
    background: rgba(245, 158, 11, 0.28);
    color: #fde68a;
  }

  .hero-meta h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    color: #ffffff;
  }

  .hero-meta p {
    margin: 3px 0 0;
    font-size: var(--text-xs);
    color: rgba(255, 255, 255, 0.72);
  }

  .hero-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .glass-btn {
    background: rgba(9, 10, 13, 0.62);
    color: #f5f7fa;
  }

  .glass-btn:hover {
    background: rgba(24, 28, 38, 0.85);
  }

  .filter-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .tone-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .filter-pill {
    height: 28px;
    padding-inline: 12px;
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    font-weight: 500;
    text-transform: capitalize;
    color: var(--text-secondary);
    transition:
      background var(--dur-fast) var(--ease-press),
      color var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .filter-pill:hover {
    background: var(--surface-elevated);
    color: var(--text-primary);
  }

  .filter-pill:active {
    transform: scale(0.96);
  }

  .filter-pill.active {
    background: var(--surface-interactive);
    color: var(--text-primary);
    font-weight: 600;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 16px;
  }

  .wp-tile {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .wp-thumb-btn {
    position: relative;
    width: 100%;
    border-radius: var(--radius-md);
    overflow: hidden;
    transition:
      transform var(--dur-fast) var(--ease-spring),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .wp-tile:hover .wp-thumb-btn {
    transform: translateY(-2px);
    box-shadow: var(--shadow-card-hover);
  }

  .wp-thumb-btn:active {
    transform: scale(0.98);
  }

  .wp-tile.selected .wp-thumb-btn {
    box-shadow:
      0 0 0 2px var(--bg-canvas),
      0 0 0 3.5px var(--accent-bright);
  }

  .active-badge {
    position: absolute;
    top: 8px;
    inset-inline-start: 8px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding-inline: 8px;
    border-radius: var(--radius-pill);
    background: rgba(9, 10, 13, 0.78);
    color: var(--status-live);
    font-size: 10.5px;
    font-weight: 600;
  }

  .quick-apply {
    position: absolute;
    top: 8px;
    inset-inline-end: 8px;
    height: 26px;
    padding-inline: 11px;
    border-radius: var(--radius-pill);
    background: var(--cta-bg);
    color: var(--cta-text);
    font-size: 11px;
    font-weight: 600;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-spring);
  }

  .wp-tile:hover .quick-apply,
  .quick-apply:focus-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .quick-apply:active {
    transform: scale(0.95);
  }

  .wp-caption {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
    gap: 1px;
  }

  .wp-name {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wp-author {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .drawer-block {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 14px var(--space-5);
    position: relative;
  }

  .drawer-block + .drawer-block::before {
    content: '';
    position: absolute;
    top: 0;
    inset-inline: var(--space-5);
    height: 1px;
    background: var(--hairline);
  }

  .drawer-lbl {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-secondary);
  }

  .range-head {
    display: flex;
    justify-content: space-between;
    font-size: var(--text-xs);
  }
</style>
