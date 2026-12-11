<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import CloudDownload from '@lucide/svelte/icons/cloud-download';
  import Film from '@lucide/svelte/icons/film';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Globe from '@lucide/svelte/icons/globe';
  import ImageIcon from '@lucide/svelte/icons/image';
  import Moon from '@lucide/svelte/icons/moon';
  import Pause from '@lucide/svelte/icons/pause';
  import Play from '@lucide/svelte/icons/play';
  import Search from '@lucide/svelte/icons/search';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Upload from '@lucide/svelte/icons/upload';
  import InspectorDrawer from '../components/ui/InspectorDrawer.svelte';
  import MediaImage from '../components/ui/MediaImage.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type {
    LiveWallpaperDto,
    OnlineCatalogDto,
    WallpaperDto,
    WallpaperFit,
    WallpaperMode,
  } from '../lib/types';

  type GalleryTab = 'library' | 'live' | 'online';

  const CATEGORY_LABELS: Record<string, { en: string; ar: string }> = {
    all: { en: 'All', ar: 'الكل' },
    nature: { en: 'Nature', ar: 'طبيعة' },
    landscapes: { en: 'Landscapes', ar: 'مناظر طبيعية' },
    ocean: { en: 'Ocean', ar: 'محيط' },
    minimal: { en: 'Minimal', ar: 'بسيط' },
    city_night: { en: 'City & Night', ar: 'المدينة والليل' },
    automotive: { en: 'Automotive', ar: 'سيارات' },
    space_aurora: { en: 'Space & Aurora', ar: 'فضاء وشفق' },
    architecture: { en: 'Architecture', ar: 'عمارة' },
    dark_oled: { en: 'Dark / OLED', ar: 'داكن OLED' },
    warm_aesthetic: { en: 'Warm & Aesthetic', ar: 'دافئ وجمالي' },
    live_wallpapers: { en: 'Live Wallpapers', ar: 'خلفيات حية' },
    live: { en: 'Live Video', ar: 'فيديو حي' },
  };

  let activeTab = $state<GalleryTab>('library');
  let categoryFilter = $state<string>('all');
  let onlineQuery = $state<string>('');
  let selectedId = $state<string | null>(null);
  let selectedLiveId = $state<string | null>(null);
  let previewPlaying = $state(true);
  let previewingTileId = $state<string | null>(null);
  let previewErrorIds = $state<Record<string, boolean>>({});
  let heroVideoEl = $state<HTMLVideoElement | null>(null);
  let settingsOpen = $state(false);

  let wallpapers = $derived(store.data?.catalogs.wallpapers ?? []);
  let liveWallpapers = $derived(store.data?.catalogs.live_wallpapers ?? []);
  let onlineWallpapers = $derived(
    (store.data?.catalogs.online_catalog ?? []).filter(
      (e) => e.kind === 'wallpaper' || e.kind === 'live_wallpaper',
    ),
  );
  let cfg = $derived(store.data?.config.wallpaper ?? null);
  let status = $derived(store.data?.wallpaper_status ?? null);

  let libraryCategories = $derived([
    'all',
    ...Array.from(new Set(wallpapers.map((w) => w.category).filter(Boolean))),
  ]);

  let onlineCategories = $derived([
    'all',
    ...Array.from(new Set(onlineWallpapers.map((o) => o.category).filter(Boolean))),
  ]);

  let filteredWallpapers = $derived(
    categoryFilter === 'all'
      ? wallpapers
      : wallpapers.filter((w) => w.category === categoryFilter),
  );

  let filteredOnline = $derived.by(() => {
    const q = onlineQuery.trim().toLowerCase();
    return onlineWallpapers.filter((item) => {
      if (categoryFilter !== 'all' && item.category !== categoryFilter) return false;
      if (!q) return true;
      return (
        item.title.toLowerCase().includes(q) ||
        item.author.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q) ||
        item.quality_tier.toLowerCase().includes(q)
      );
    });
  });

  let selected = $derived<WallpaperDto | null>(
    wallpapers.find((w) => w.id === selectedId) ??
      wallpapers.find((w) => w.path === cfg?.default_image) ??
      filteredWallpapers[0] ??
      wallpapers[0] ??
      null,
  );

  let selectedLive = $derived<LiveWallpaperDto | null>(
    liveWallpapers.find((l) => l.id === selectedLiveId) ??
      liveWallpapers.find((l) => l.video_path === cfg?.live_video_path) ??
      liveWallpapers[0] ??
      null,
  );

  let scheduleMins = $derived(
    cfg && typeof cfg.schedule === 'object' && 'interval_secs' in cfg.schedule
      ? Math.max(1, Math.round(cfg.schedule.interval_secs / 60))
      : 30,
  );

  function formatPauseBadge(reason: string | null | undefined): string | null {
    if (!reason || reason === 'desktop_covered') return null;
    switch (reason) {
      case 'fullscreen':
      case 'fullscreen_app':
        return store.l('Paused · Fullscreen App', 'متوقف مؤقتاً · تطبيق بملء الشاشة');
      case 'battery_saver':
        return store.l('Paused · Battery Saver', 'متوقف مؤقتاً · موفر البطارية');
      case 'screen_off_or_locked':
        return store.l('Paused · Screen Locked', 'متوقف مؤقتاً · الشاشة مقفلة');
      case 'remote_session':
        return store.l('Paused · Remote Session', 'متوقف مؤقتاً · جلسة عن بُعد');
      case 'user_idle':
        return store.l('Paused · Idle', 'متوقف مؤقتاً · وضع الخمول');
      case 'safe_mode':
        return store.l('Paused · Safe Mode', 'متوقف مؤقتاً · الوضع الآمن');
      default:
        return null;
    }
  }

  let pauseBadge = $derived(formatPauseBadge(status?.paused_reason));

  function catLabel(cat: string): string {
    const entry = CATEGORY_LABELS[cat];
    return entry ? store.l(entry.en, entry.ar) : cat.replace(/_/g, ' ');
  }

  function formatSize(bytes: number): string {
    if (bytes <= 0) return '';
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function switchTab(tab: GalleryTab) {
    activeTab = tab;
    categoryFilter = 'all';
    if (tab !== 'live') {
      previewingTileId = null;
    }
  }

  function selectAndPreviewLive(live: LiveWallpaperDto, playInTile = false) {
    const sameTile = previewingTileId === live.id;
    selectedLiveId = live.id;
    if (playInTile && sameTile && previewPlaying) {
      previewPlaying = false;
      previewingTileId = null;
      return;
    }
    previewPlaying = true;
    previewingTileId = playInTile ? live.id : null;
  }

  function toggleHeroPreview() {
    previewPlaying = !previewPlaying;
    if (!previewPlaying) {
      previewingTileId = null;
    }
  }

  function markVideoError(id: string) {
    previewErrorIds = { ...previewErrorIds, [id]: true };
  }

  $effect(() => {
    const el = heroVideoEl;
    const playing = previewPlaying;
    const active = activeTab === 'live';
    const currentId = selectedLive?.id;
    if (!el || !active || !currentId) return;
    el.muted = true;
    if (playing) {
      void el.play().catch(() => {});
    } else {
      el.pause();
    }
  });

  async function applyStatic(wp: WallpaperDto) {
    await store.updateConfig(
      (c) => {
        c.wallpaper.mode = 'static_per_monitor';
        c.wallpaper.default_image = wp.path;
      },
      store.l(`Applied ${wp.title}`, `تم تطبيق ${wp.title}`),
    );
  }

  async function applyLive(live: LiveWallpaperDto) {
    await store.updateConfig(
      (c) => {
        c.wallpaper.mode = 'live_video';
        c.wallpaper.live_video_path = live.video_path;
        c.wallpaper.live_poster_path = live.poster_path;
        c.wallpaper.live_fps_cap = Math.min(60, Math.max(15, live.fps || 30));
      },
      store.l(`Live wallpaper active: ${live.title}`, `تم تفعيل الخلفية الحية: ${live.title}`),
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

  async function downloadAndApplyOnline(item: OnlineCatalogDto) {
    if (item.installed) {
      if (item.kind === 'live_wallpaper') {
        const local = liveWallpapers.find((l) => l.id === item.id);
        if (local) await applyLive(local);
      } else {
        const local = wallpapers.find((w) => w.id === item.id);
        if (local) await applyStatic(local);
      }
      return;
    }
    const done = await store.downloadFromCatalog(item.id, item.title);
    if (!done?.installed_path) return;
    if (item.kind === 'live_wallpaper') {
      await store.updateConfig(
        (c) => {
          c.wallpaper.mode = 'live_video';
          c.wallpaper.live_video_path = done.installed_path;
          c.wallpaper.live_fps_cap = item.fps ?? 30;
        },
        store.l(`Live wallpaper active: ${item.title}`, `تم تفعيل الخلفية الحية: ${item.title}`),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.wallpaper.mode = 'static_per_monitor';
          c.wallpaper.default_image = done.installed_path;
        },
        store.l(`Applied ${item.title}`, `تم تطبيق ${item.title}`),
      );
    }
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
          '4K & 1440p photography, hardware-accelerated live loops, and a verified on-demand catalog.',
          'خلفيات 4K و1440p وخلفيات حية مسرّعة بالعتاد ومكتبة عبر الإنترنت موثقة ببصمة SHA-256.',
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

  <div class="mode-tabs" role="tablist">
    <button
      type="button"
      role="tab"
      class="mode-tab"
      class:active={activeTab === 'library'}
      aria-selected={activeTab === 'library'}
      onclick={() => switchTab('library')}
    >
      <ImageIcon size={14} strokeWidth={1.7} />
      <span>{store.l('4K Library', 'مكتبة 4K')}</span>
      <span class="tab-count">{wallpapers.length}</span>
    </button>
    <button
      type="button"
      role="tab"
      class="mode-tab"
      class:active={activeTab === 'live'}
      aria-selected={activeTab === 'live'}
      onclick={() => switchTab('live')}
    >
      <Film size={14} strokeWidth={1.7} />
      <span>{store.l('Live Wallpapers', 'الخلفيات الحية')}</span>
      <span class="tab-count">{liveWallpapers.length}</span>
    </button>
    <button
      type="button"
      role="tab"
      class="mode-tab"
      class:active={activeTab === 'online'}
      aria-selected={activeTab === 'online'}
      onclick={() => switchTab('online')}
    >
      <Globe size={14} strokeWidth={1.7} />
      <span>{store.l('Online Catalog', 'المكتبة عبر الإنترنت')}</span>
      <span class="tab-count">{onlineWallpapers.length}</span>
    </button>
  </div>

  {#if activeTab === 'library'}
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
              {#if selected.quality_tier}
                <span class="glass-tag tier"><bdi>{selected.quality_tier}</bdi></span>
              {/if}
              <span class="glass-tag mono"><bdi>{selected.width}×{selected.height}</bdi></span>
              <span class="glass-tag"><bdi>{selected.license}</bdi></span>
              {#if pauseBadge}
                <span class="glass-tag warn">{pauseBadge}</span>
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
        {#each libraryCategories as cat (cat)}
          <button
            type="button"
            class="filter-pill"
            class:active={categoryFilter === cat}
            onclick={() => (categoryFilter = cat)}
          >
            {catLabel(cat)}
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
      {#each filteredWallpapers as wp (wp.id)}
        {@const isActive = cfg?.mode !== 'live_video' && cfg?.default_image === wp.path}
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
            {:else if wp.quality_tier}
              <span class="tier-badge"><bdi>{wp.quality_tier}</bdi></span>
            {/if}
          </button>

          <button type="button" class="quick-apply" onclick={() => applyStatic(wp)}>
            {store.l('Apply', 'تطبيق')}
          </button>

          <div class="wp-caption">
            <span class="wp-name">{wp.title}</span>
            <span class="wp-author"><bdi>{wp.author}</bdi> · <bdi>{catLabel(wp.category)}</bdi></span>
          </div>
        </div>
      {/each}
    </div>
  {:else if activeTab === 'live'}
    {#if selectedLive}
      {@const canPlayHero = Boolean(selectedLive.video_url) && !previewErrorIds[selectedLive.id]}
      <section class="hero-stage">
        {#if canPlayHero && selectedLive.video_url}
          {#key selectedLive.id}
            <div class="hero-video-wrap">
              <video
                bind:this={heroVideoEl}
                class="hero-video"
                src={selectedLive.video_url}
                poster={selectedLive.poster_url ?? selectedLive.thumb_url ?? undefined}
                autoplay={previewPlaying}
                muted
                loop
                playsinline
                preload="auto"
                onerror={() => markVideoError(selectedLive.id)}
              ></video>
            </div>
          {/key}
        {:else}
          <MediaImage
            src={selectedLive.poster_url ?? selectedLive.thumb_url}
            alt={selectedLive.title}
            ratio="21 / 9"
            eager={true}
          />
        {/if}

        <div class="hero-scrim">
          <div class="hero-meta">
            <div class="hero-tags">
              <span class="glass-tag live-pill">
                {#if previewPlaying && canPlayHero}
                  <Pause size={10} strokeWidth={2.5} />
                {:else}
                  <Play size={10} strokeWidth={2.5} />
                {/if}
                LIVE
              </span>
              <span class="glass-tag mono"><bdi>{selectedLive.width}×{selectedLive.height} · {selectedLive.fps}fps</bdi></span>
              <span class="glass-tag mono"><bdi>{selectedLive.duration_secs.toFixed(1)}s loop</bdi></span>
              <span class="glass-tag"><bdi>{selectedLive.license}</bdi></span>
            </div>
            <h2>{selectedLive.title}</h2>
            <p><bdi>{selectedLive.author}</bdi> · {store.l('Zero-CPU pause on fullscreen & battery saver', 'إيقاف تلقائي عند الألعاب وموفر البطارية')}</p>
          </div>

          <div class="hero-actions">
            {#if canPlayHero}
              <button type="button" class="btn glass-btn" onclick={toggleHeroPreview}>
                {#if previewPlaying}
                  <Pause size={14} strokeWidth={2} />
                  <span>{store.l('Pause Preview', 'إيقاف المعاينة')}</span>
                {:else}
                  <Play size={14} strokeWidth={2} />
                  <span>{store.l('Play Preview', 'تشغيل المعاينة')}</span>
                {/if}
              </button>
            {/if}
            <button type="button" class="btn btn-cta" onclick={() => applyLive(selectedLive)}>
              <Check size={14} strokeWidth={2} />
              <span>{store.l('Set Live Wallpaper', 'تفعيل الخلفية الحية')}</span>
            </button>
          </div>
        </div>
      </section>
    {/if}

    <div class="gallery">
      {#each liveWallpapers as live (live.id)}
        {@const isActive = cfg?.mode === 'live_video' && cfg?.live_video_path === live.video_path}
        {@const isSelected = selectedLive?.id === live.id}
        {@const isTilePlaying =
          previewingTileId === live.id &&
          previewPlaying &&
          Boolean(live.video_url) &&
          !previewErrorIds[live.id]}
        <div class="wp-tile" class:selected={isSelected}>
          <button
            type="button"
            class="wp-thumb-btn"
            onclick={() => selectAndPreviewLive(live, false)}
            ondblclick={() => applyLive(live)}
            aria-label={live.title}
          >
            {#if isTilePlaying && live.video_url}
              <div class="tile-video-wrap">
                <video
                  class="tile-video"
                  src={live.video_url}
                  poster={live.thumb_url ?? live.poster_url ?? undefined}
                  autoplay
                  muted
                  loop
                  playsinline
                  preload="auto"
                  onerror={() => markVideoError(live.id)}
                ></video>
              </div>
            {:else}
              <MediaImage src={live.thumb_url ?? live.poster_url} alt={live.title} ratio="16 / 9" />
            {/if}
            {#if isActive}
              <span class="active-badge">
                <Check size={11} strokeWidth={2.5} />
                <span>{store.l('Live', 'نشط')}</span>
              </span>
            {:else}
              <span class="tier-badge live-badge">LIVE · {live.fps}fps</span>
            {/if}
          </button>

          <div class="tile-quick-actions" class:always-visible={isTilePlaying}>
            <button
              type="button"
              class="quick-pill quick-preview"
              onclick={() => selectAndPreviewLive(live, true)}
            >
              {#if isTilePlaying}
                <Pause size={11} strokeWidth={2.2} />
                <span>{store.l('Pause', 'إيقاف')}</span>
              {:else}
                <Play size={11} strokeWidth={2.2} />
                <span>{store.l('Play', 'تشغيل')}</span>
              {/if}
            </button>
            <button type="button" class="quick-pill quick-set" onclick={() => applyLive(live)}>
              {store.l('Apply', 'تطبيق')}
            </button>
          </div>

          <div class="wp-caption">
            <span class="wp-name">{live.title}</span>
            <span class="wp-author"><bdi>{live.duration_secs.toFixed(1)}s</bdi> · <bdi>{live.license}</bdi></span>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <div class="filter-bar online-bar">
      <div class="tone-pills">
        {#each onlineCategories as cat (cat)}
          <button
            type="button"
            class="filter-pill"
            class:active={categoryFilter === cat}
            onclick={() => (categoryFilter = cat)}
          >
            {catLabel(cat)}
          </button>
        {/each}
      </div>
      <div class="online-search">
        <Search size={13} strokeWidth={1.7} />
        <input
          type="search"
          bind:value={onlineQuery}
          placeholder={store.l('Search 4K & live catalog...', 'ابحث في المكتبة...')}
        />
      </div>
    </div>

    <div class="gallery">
      {#each filteredOnline as item (item.id)}
        {@const dl = store.downloads[item.id]}
        {@const isBusy = dl && (dl.phase === 'queued' || dl.phase === 'downloading' || dl.phase === 'verifying' || dl.phase === 'installing')}
        {@const pct = dl && dl.total_bytes > 0 ? Math.min(100, Math.round((dl.bytes_downloaded / dl.total_bytes) * 100)) : 0}
        <div class="wp-tile">
          <div class="wp-thumb-btn static-thumb">
            <MediaImage src={item.preview_url} alt={item.title} ratio="16 / 9" />
            {#if item.installed}
              <span class="active-badge">
                <Check size={11} strokeWidth={2.5} />
                <span>{store.l('Downloaded', 'مثبت')}</span>
              </span>
            {:else}
              <span class="tier-badge" class:live-badge={item.kind === 'live_wallpaper'}>
                <bdi>{item.quality_tier}</bdi>
              </span>
            {/if}
            {#if isBusy}
              <div class="dl-bar"><div class="dl-fill" style:width={`${Math.max(8, pct)}%`}></div></div>
            {/if}
          </div>

          <button
            type="button"
            class="quick-apply always-visible"
            disabled={isBusy}
            onclick={() => downloadAndApplyOnline(item)}
          >
            {#if isBusy}
              <span>{dl.phase === 'verifying' ? store.l('Verifying…', 'تحقق…') : `${pct}%`}</span>
            {:else if item.installed}
              <span>{store.l('Apply', 'تطبيق')}</span>
            {:else}
              <CloudDownload size={12} strokeWidth={2} />
              <span>{store.l('Download', 'تنزيل')}</span>
            {/if}
          </button>

          <div class="wp-caption">
            <span class="wp-name">{item.title}</span>
            <span class="wp-author">
              <bdi>{formatSize(item.expected_bytes)}</bdi> · <bdi>{item.license}</bdi> · <bdi>{catLabel(item.category)}</bdi>
            </span>
          </div>
        </div>
      {/each}
    </div>
  {/if}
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
              { value: 'live_video', label: store.l('Live', 'حي') },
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

        {#if cfg.mode === 'live_video'}
          <div class="drawer-block">
            <span class="drawer-lbl">{store.l('Live FPS Cap', 'معدل الإطارات الأقصى')}</span>
            <SegmentedControl
              ariaLabel={store.l('Live FPS cap', 'معدل الإطارات')}
              value={String(cfg.live_fps_cap || 30)}
              options={[
                { value: '24', label: '24 fps' },
                { value: '30', label: '30 fps' },
                { value: '60', label: '60 fps' },
              ]}
              onchange={(v) =>
                store.updateConfig((c) => {
                  c.wallpaper.live_fps_cap = Number(v);
                })}
            />
          </div>
        {/if}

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
    gap: 18px;
  }

  .page-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .page-sub {
    margin: 4px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mode-tabs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: var(--surface-elevated);
    align-self: flex-start;
  }

  .mode-tab {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding-inline: 15px;
    border-radius: calc(var(--radius-md) - 3px);
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-secondary);
    transition: background var(--dur-fast) ease, color var(--dur-fast) ease;
  }

  .mode-tab:hover {
    color: var(--text-primary);
  }

  .mode-tab.active {
    background: var(--surface-interactive);
    color: var(--text-primary);
    font-weight: 600;
  }

  .tab-count {
    font-size: 12px;
    padding: 1.5px 8px;
    border-radius: var(--radius-pill);
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .mode-tab.active .tab-count {
    color: var(--text-primary);
  }

  .hero-stage {
    position: relative;
    border-radius: var(--radius-lg);
    overflow: hidden;
    max-height: 250px;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
  }

  .hero-video-wrap {
    width: 100%;
    aspect-ratio: 21 / 9;
    max-height: 250px;
    background: #090a0d;
  }

  .hero-video {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tile-video-wrap {
    width: 100%;
    aspect-ratio: 16 / 9;
    background: #090a0d;
  }

  .tile-video {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tile-quick-actions {
    position: absolute;
    top: 8px;
    inset-inline-end: 8px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-spring);
  }

  .wp-tile:hover .tile-quick-actions,
  .tile-quick-actions:focus-within,
  .tile-quick-actions.always-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .quick-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding-inline: 10px;
    border-radius: var(--radius-pill);
    font-size: 11px;
    font-weight: 600;
    transition: transform var(--dur-instant) var(--ease-press), background var(--dur-fast) ease;
  }

  .quick-pill:active {
    transform: scale(0.95);
  }

  .quick-preview {
    background: rgba(9, 10, 13, 0.78);
    color: #f8fafc;
  }

  .quick-preview:hover {
    background: rgba(24, 28, 38, 0.92);
  }

  .quick-set {
    background: var(--cta-bg);
    color: var(--cta-text);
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
      rgba(9, 10, 13, 0.9) 0%,
      rgba(9, 10, 13, 0.28) 55%,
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
    gap: 4px;
    height: 21px;
    padding-inline: 8px;
    border-radius: var(--radius-pill);
    background: rgba(9, 10, 13, 0.68);
    color: #e2e8f0;
    font-size: 10.5px;
    font-weight: 500;
  }

  .glass-tag.tier {
    background: rgba(59, 130, 246, 0.34);
    color: #dbeafe;
    font-weight: 650;
  }

  .glass-tag.live-pill {
    background: rgba(16, 185, 129, 0.28);
    color: #a7f3d0;
    font-weight: 650;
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
    flex-wrap: wrap;
  }

  .tone-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .filter-pill {
    height: 34px;
    padding-inline: 14px;
    border-radius: var(--radius-pill);
    font-size: var(--text-sm);
    font-weight: 500;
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

  .online-search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding-inline: 13px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: var(--surface-elevated);
    color: var(--text-secondary);
    min-width: 240px;
  }

  .online-search input {
    background: transparent;
    border: 0;
    outline: 0;
    color: var(--text-primary);
    font-size: var(--text-sm);
    width: 100%;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
    gap: 20px;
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

  .active-badge,
  .tier-badge {
    position: absolute;
    top: 10px;
    inset-inline-start: 10px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 25px;
    padding-inline: 10px;
    border-radius: var(--radius-pill);
    background: rgba(9, 10, 13, 0.78);
    font-size: 11.5px;
    font-weight: 600;
  }

  .active-badge {
    color: var(--status-live);
  }

  .tier-badge {
    color: #dbeafe;
  }

  .tier-badge.live-badge {
    color: #a7f3d0;
  }

  .dl-bar {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    height: 3px;
    background: rgba(255, 255, 255, 0.16);
  }

  .dl-fill {
    height: 100%;
    background: var(--accent-bright);
    transition: width 120ms linear;
  }

  .quick-apply {
    position: absolute;
    top: 10px;
    inset-inline-end: 10px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 31px;
    padding-inline: 13px;
    border-radius: var(--radius-pill);
    background: var(--cta-bg);
    color: var(--cta-text);
    font-size: 12.5px;
    font-weight: 600;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-spring);
  }

  .wp-tile:hover .quick-apply,
  .quick-apply:focus-visible,
  .quick-apply.always-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .quick-apply:active {
    transform: scale(0.95);
  }

  .quick-apply:disabled {
    opacity: 0.72;
    cursor: default;
  }

  .wp-caption {
    display: flex;
    flex-direction: column;
    padding-inline: 2px;
    gap: 2px;
  }

  .wp-name {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wp-author {
    font-size: var(--text-xs);
    color: var(--text-secondary);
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
