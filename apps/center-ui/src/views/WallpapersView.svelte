<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import ImageIcon from '@lucide/svelte/icons/image';
  import Moon from '@lucide/svelte/icons/moon';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import Upload from '@lucide/svelte/icons/upload';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { WallpaperDto, WallpaperFit, WallpaperMode } from '../lib/types';

  let toneFilter = $state<string>('all');
  let selectedId = $state<string | null>(null);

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
      store.l(`Applied wallpaper: ${wp.title}`, `تم تطبيق الخلفية: ${wp.title}`),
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
      store.l('Day/Night wallpaper pair enabled', 'تم تفعيل زوج خلفية النهار والليل'),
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
        store.l('Added local wallpaper path to config.toml', 'تمت إضافة مسار الخلفية إلى config.toml'),
      );
    }
  }

  async function importPicturesFolder() {
    if (!store.connected) {
      store.notify(store.l('Start Deskr Engine to import Pictures folder', 'شغّل المحرك لاستيراد مجلد الصور'));
      return;
    }
    await store.runIpc(
      { ImportWallpaperPaths: { paths: [] } },
      store.l('Imported Pictures folder', 'تم استيراد مجلد الصور'),
    );
    await store.reloadCatalogs();
  }
</script>

<div class="view-stack">
  {#if selected}
    <section class="panel hero-stage">
      <div class="hero-media">
        {#if selected.image_url ?? selected.thumb_url}
          <img
            src={selected.image_url ?? selected.thumb_url}
            alt={selected.title}
            width="1280"
            height="720"
            decoding="async"
          />
        {/if}
        <div class="hero-badge-row">
          <span class="badge mono"><bdi>{selected.width}x{selected.height}</bdi></span>
          <span class="badge"><bdi>{selected.license}</bdi></span>
          {#if status?.paused_reason}
            <span class="badge badge-warn">{status.paused_reason}</span>
          {/if}
        </div>
      </div>

      <div class="hero-info">
        <div class="hero-copy">
          <h2>{selected.title}</h2>
          <p class="muted">
            <bdi>{selected.author}</bdi> · <bdi>{selected.license}</bdi> ·
            <bdi>{selected.tone}</bdi>
          </p>
        </div>

        <div class="hero-actions">
          <button type="button" class="btn btn-primary" onclick={() => applyStatic(selected)}>
            <Check size={14} strokeWidth={1.6} />
            <span>{store.l('Apply Wallpaper', 'تطبيق الخلفية')}</span>
          </button>
          {#if selected.night_pair_path}
            <button type="button" class="btn" onclick={() => applyDayNightPair(selected)}>
              <Moon size={14} strokeWidth={1.5} />
              <span>{store.l('Use Day/Night Pair', 'زوج نهار/ليل')}</span>
            </button>
          {/if}
          <button type="button" class="btn" onclick={importFiles}>
            <Upload size={14} strokeWidth={1.5} />
            <span>{store.l('Import Local', 'استيراد محلي')}</span>
          </button>
          <button
            type="button"
            class="btn"
            disabled={!store.connected}
            onclick={importPicturesFolder}
          >
            <FolderOpen size={14} strokeWidth={1.5} />
            <span>{store.l('Pictures Folder', 'مجلد الصور')}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  <section class="panel">
    <div class="panel-head">
      <h2>
        <ImageIcon size={15} strokeWidth={1.5} />
        <span>{store.l('Curated CC0 Wallpaper Gallery', 'معرض الخلفيات الموثقة CC0')}</span>
      </h2>
      <div class="tone-chips">
        {#each ['all', 'dark', 'dusk', 'light', 'neutral', 'warm'] as tone (tone)}
          <button
            type="button"
            class="chip"
            class:active={toneFilter === tone}
            onclick={() => (toneFilter = tone)}
          >
            {tone === 'all' ? store.l('All', 'الكل') : tone}
          </button>
        {/each}
      </div>
    </div>

    <div class="gallery-grid">
      {#each filtered as wp (wp.id)}
        {@const isActive = cfg?.default_image === wp.path}
        <button
          type="button"
          class="wp-card"
          class:selected={selected?.id === wp.id}
          class:active={isActive}
          onclick={() => (selectedId = wp.id)}
          ondblclick={() => applyStatic(wp)}
        >
          <div class="wp-frame">
            {#if wp.thumb_url}
              <img
                src={wp.thumb_url}
                alt={wp.title}
                width="480"
                height="270"
                loading="lazy"
                decoding="async"
              />
            {/if}
            {#if isActive}
              <span class="active-pill">{store.l('Active', 'نشط')}</span>
            {/if}
          </div>
          <div class="wp-meta">
            <span class="wp-title">{wp.title}</span>
            <span class="wp-sub"><bdi>{wp.author} · {wp.license}</bdi></span>
          </div>
        </button>
      {/each}
    </div>
  </section>

  {#if cfg}
    <div class="controls-split">
      <section class="panel">
        <div class="panel-head">
          <h2>{store.l('Engine Mode & Fit', 'وضع المحرك والملاءمة')}</h2>
          {#if cfg.mode === 'slideshow'}
            <button
              type="button"
              class="btn btn-sm"
              disabled={!store.connected}
              onclick={() => store.runIpc('NextWallpaperSlide')}
            >
              <SkipForward size={13} strokeWidth={1.5} />
              <span>{store.l('Next Slide', 'الصورة التالية')}</span>
            </button>
          {/if}
        </div>

        <div class="control-stack">
          <div class="field-label">
            <span>{store.l('Wallpaper Mode', 'وضع الخلفية')}</span>
            <SegmentedControl
              ariaLabel={store.l('Wallpaper mode', 'وضع الخلفية')}
              value={cfg.mode}
              options={[
                { value: 'disabled', label: store.l('Off', 'معطل') },
                { value: 'static_per_monitor', label: store.l('Static', 'ثابت') },
                { value: 'slideshow', label: store.l('Slideshow', 'عرض شرائح') },
                { value: 'day_night', label: store.l('Day / Night', 'نهار / ليل') },
              ]}
              onchange={(v) =>
                store.updateConfig((c) => {
                  c.wallpaper.mode = v as WallpaperMode;
                })}
            />
          </div>

          <div class="field-label">
            <span>{store.l('Fit Style', 'أسلوب الاحتواء')}</span>
            <SegmentedControl
              ariaLabel={store.l('Wallpaper fit', 'أسلوب الاحتواء')}
              value={cfg.fit}
              options={[
                { value: 'fill', label: store.l('Fill', 'ملء') },
                { value: 'fit', label: store.l('Fit', 'ملاءمة') },
                { value: 'stretch', label: store.l('Stretch', 'تمديد') },
                { value: 'center', label: store.l('Center', 'توسيط') },
                { value: 'span', label: store.l('Span', 'امتداد') },
              ]}
              onchange={(v) =>
                store.updateConfig((c) => {
                  c.wallpaper.fit = v as WallpaperFit;
                })}
            />
          </div>

          {#if cfg.mode === 'slideshow'}
            <label class="field-label">
              <span>
                {store.l('Slide Interval', 'الفاصل الزمني')} ·
                <bdi class="mono">{scheduleMins} min</bdi>
              </span>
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
            </label>

            <Toggle
              checked={cfg.shuffle}
              label={store.l('Shuffle Slideshow Order', 'ترتيب عشوائي للشرائح')}
              onchange={(v) =>
                store.updateConfig((c) => {
                  c.wallpaper.shuffle = v;
                })}
            />
          {/if}
        </div>
      </section>

      <section class="panel">
        <div class="panel-head">
          <h2>{store.l('Zero-Waste Auto-Pause Policy', 'سياسة الإيقاف التلقائي الذكي')}</h2>
        </div>

        <Toggle
          checked={cfg.auto_pause.pause_on_fullscreen}
          label={store.l('Pause during fullscreen apps or games', 'إيقاف مؤقت مع التطبيقات بملء الشاشة')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_fullscreen = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_covered_desktop}
          label={store.l('Pause when desktop is covered', 'إيقاف مؤقت عند تغطية سطح المكتب')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_covered_desktop = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_battery_saver}
          label={store.l('Pause on Windows Battery Saver', 'إيقاف مؤقت عند موفر البطارية')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_battery_saver = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_screen_off_or_locked}
          label={store.l('Pause when screen is locked or off', 'إيقاف مؤقت عند قفل الشاشة')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_screen_off_or_locked = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_remote_session}
          label={store.l('Pause over Remote Desktop', 'إيقاف مؤقت عبر سطح المكتب البعيد')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_remote_session = v;
            })}
        />
        <Toggle
          checked={cfg.auto_pause.pause_on_user_idle}
          label={store.l('Pause when user is idle', 'إيقاف مؤقت عند خمول المستخدم')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.wallpaper.auto_pause.pause_on_user_idle = v;
            })}
        />
      </section>
    </div>
  {/if}
</div>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .hero-stage {
    padding: 0;
    overflow: hidden;
  }

  .hero-media {
    position: relative;
    width: 100%;
    aspect-ratio: 21 / 9;
    max-height: 290px;
    background: var(--surface-1);
    overflow: hidden;
  }

  .hero-media img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .hero-badge-row {
    position: absolute;
    inset-block-start: var(--space-3);
    inset-inline-end: var(--space-3);
    display: flex;
    gap: 6px;
  }

  .hero-info {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4);
  }

  .hero-copy h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .hero-copy p {
    margin: 3px 0 0;
    font-size: var(--text-xs);
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .tone-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .chip {
    min-height: 24px;
    padding-inline: 10px;
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    text-transform: capitalize;
    color: var(--text-secondary);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .chip.active {
    background: var(--accent-primary);
    color: var(--text-on-accent);
    border-color: transparent;
  }

  .gallery-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(192px, 1fr));
    gap: var(--space-3);
  }

  .wp-card {
    display: flex;
    flex-direction: column;
    text-align: start;
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
    border-radius: var(--radius-card);
    overflow: hidden;
    transition:
      border-color var(--dur-fast) var(--ease-fast),
      transform var(--dur-fast) var(--ease-fast);
  }

  .wp-card:hover {
    border-color: var(--border-strong);
  }

  .wp-card.selected {
    border-color: var(--accent-interactive);
    box-shadow: 0 0 0 1px var(--accent-interactive);
  }

  .wp-frame {
    position: relative;
    aspect-ratio: 16 / 9;
    background: var(--surface-3);
    overflow: hidden;
  }

  .wp-frame img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .active-pill {
    position: absolute;
    inset-block-end: 6px;
    inset-inline-start: 6px;
    padding-block: 2px;
    padding-inline: 7px;
    border-radius: var(--radius-pill);
    background: var(--accent-primary);
    color: var(--text-on-accent);
    font-size: 10px;
    font-weight: 600;
  }

  .wp-meta {
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .wp-title {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wp-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .controls-split {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: var(--space-4);
  }

  .control-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
</style>
