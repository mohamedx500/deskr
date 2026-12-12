<script lang="ts">
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Check from '@lucide/svelte/icons/check';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import Layers from '@lucide/svelte/icons/layers';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Pipette from '@lucide/svelte/icons/pipette';
  import Plus from '@lucide/svelte/icons/plus';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import ConfirmModal from '../components/ui/ConfirmModal.svelte';
  import EmptyState from '../components/ui/EmptyState.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { getCurrentDesktopWallpaper, sendIpc } from '../lib/ipc';
  import { store } from '../lib/store.svelte';
  import type {
    BoxDetailsInfo,
    BoxViewKind,
    DesktopWallpaperDto,
    SortMode,
    TabDetailsInfo,
    TitleVisibility,
  } from '../lib/types';
  import BoxCardThumb from './boxes/BoxCardThumb.svelte';
  import BoxLivePreview, { type BoxPreviewMode } from './boxes/BoxLivePreview.svelte';

  const COLOR_SWATCHES: Array<{ labelEn: string; labelAr: string; rgb: number | null }> = [
    { labelEn: 'Default', labelAr: 'افتراضي', rgb: null },
    { labelEn: 'Obsidian', labelAr: 'سبج', rgb: 0x13161c },
    { labelEn: 'Cobalt', labelAr: 'كوبالت', rgb: 0x162438 },
    { labelEn: 'Forest', labelAr: 'زمردي', rgb: 0x152924 },
    { labelEn: 'Amber', labelAr: 'كهرماني', rgb: 0x2d2417 },
    { labelEn: 'Burgundy', labelAr: 'عنابي', rgb: 0x2e1b22 },
    { labelEn: 'Porcelain', labelAr: 'فاتح', rgb: 0xeef2f7 },
  ];

  interface BoxSettingsPayload {
    box_id: number;
    title: string;
    frozen: boolean;
    title_visibility: TitleVisibility;
    opacity: number;
    away_opacity: number;
    color_rgb: number | null;
    title_font_family: string | null;
    title_font_size_dip: number | null;
    auto_rollup: boolean;
  }

  let creating = $state(false);
  let newBoxTitle = $state('');
  let newTabName = $state('');
  let studioOpen = $state(false);
  let confirmDeleteBoxId = $state<number | null>(null);
  let previewMode = $state<BoxPreviewMode>('active');
  let showSampleItems = $state(true);

  let wallpaper = $state<DesktopWallpaperDto | null>(null);
  let wallpaperFailed = $state(false);
  let colorInputEl = $state<HTMLInputElement | null>(null);

  let editTitle = $state('');
  let editFrozen = $state(false);
  let editAutoRollup = $state(false);
  let editTitleVis = $state<TitleVisibility>('Always');
  let editOpacity = $state(0.88);
  let editAwayOpacity = $state(0.45);
  let editColorRgb = $state<number | null>(null);
  let editFontSize = $state(13);
  let syncedBoxKey = $state('');

  let renamingTabId = $state<number | null>(null);
  let renameTabValue = $state('');

  let syncingLive = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let saveInFlight = false;
  let pendingPayload: BoxSettingsPayload | null = null;

  let boxes = $derived(store.data?.boxes ?? []);
  let selectedBox = $derived<BoxDetailsInfo | null>(store.data?.selected_box ?? null);
  let activeTabObj = $derived<TabDetailsInfo | null>(
    selectedBox?.tabs.find((t) => t.id === selectedBox.active_tab) ?? selectedBox?.tabs[0] ?? null,
  );
  let effectiveAccentRgb = $derived(
    store.data?.config.appearance.use_system_accent
      ? (store.data?.os_prefs.accent_rgb ?? 0x0078d4)
      : (store.data?.config.appearance.custom_accent_rgb ?? 0x0078d4),
  );
  let frostedGlass = $derived(store.data?.config.appearance.frosted_glass_enabled ?? true);

  let initializedLaunchBox = false;
  $effect(() => {
    if (initializedLaunchBox || !store.data) return;
    initializedLaunchBox = true;
    const targetId = store.data.launch_target.box_id;
    if (targetId !== null && store.data.boxes.some((b) => b.id === targetId)) {
      studioOpen = true;
      void store.loadBoxDetails(targetId);
    }
  });

  $effect(() => {
    let cancelled = false;
    wallpaperFailed = false;
    void getCurrentDesktopWallpaper()
      .then((dto) => {
        if (!cancelled) wallpaper = dto;
      })
      .catch(() => {
        if (!cancelled) {
          wallpaper = { url: null, bg_color_hex: '#0e1118', fit: 'fill' };
        }
      });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    if (!selectedBox) return;
    if (saveInFlight || saveTimer !== null || pendingPayload !== null) return;
    const key = [
      selectedBox.id,
      selectedBox.title,
      selectedBox.opacity,
      selectedBox.away_opacity,
      selectedBox.title_visibility,
      selectedBox.placement?.frozen,
      selectedBox.color_rgb,
      selectedBox.title_font_size_dip,
      selectedBox.auto_rollup,
    ].join(':');
    if (key !== syncedBoxKey) {
      syncedBoxKey = key;
      editTitle = selectedBox.title;
      editFrozen = selectedBox.placement?.frozen ?? false;
      editAutoRollup = selectedBox.auto_rollup ?? false;
      editTitleVis = selectedBox.title_visibility;
      editOpacity = selectedBox.opacity;
      editAwayOpacity = selectedBox.away_opacity;
      editColorRgb = selectedBox.color_rgb;
      editFontSize = selectedBox.title_font_size_dip ?? 13;
    }
  });

  $effect(() => {
    if (studioOpen && boxes.length === 0) {
      studioOpen = false;
    }
  });

  function rgbToHex(rgb: number | null): string {
    if (rgb === null) return '#222228';
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  function hexToRgb(hex: string): number {
    const parsed = Number.parseInt(hex.replace('#', ''), 16);
    return Number.isFinite(parsed) ? parsed & 0xffffff : 0x162438;
  }

  function isPresetColor(rgb: number | null): boolean {
    return COLOR_SWATCHES.some((sw) => sw.rgb === rgb);
  }

  async function openBoxStudio(boxId: number) {
    flushPendingSave();
    renamingTabId = null;
    await store.loadBoxDetails(boxId);
    studioOpen = true;
  }

  function closeBoxStudio() {
    flushPendingSave();
    renamingTabId = null;
    studioOpen = false;
  }

  function buildPayload(): BoxSettingsPayload | null {
    if (!selectedBox) return null;
    return {
      box_id: selectedBox.id,
      title: editTitle.trim() || selectedBox.title,
      frozen: editFrozen,
      title_visibility: editTitleVis,
      opacity: editOpacity,
      away_opacity: editAwayOpacity,
      color_rgb: editColorRgb,
      title_font_family: selectedBox.title_font_family,
      title_font_size_dip: editFontSize,
      auto_rollup: editAutoRollup,
    };
  }

  function queueLiveBoxSave(debounceMs = 0) {
    const payload = buildPayload();
    if (!payload) return;
    pendingPayload = payload;
    applyOptimisticBoxPatch(payload);
    if (debounceMs > 0) {
      if (!saveInFlight && saveTimer === null) {
        saveTimer = setTimeout(() => {
          saveTimer = null;
          void drainBoxSaves();
        }, debounceMs);
      }
      return;
    }
    if (saveTimer !== null) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    void drainBoxSaves();
  }

  function flushPendingSave() {
    if (saveTimer !== null) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (pendingPayload !== null && !saveInFlight) {
      void drainBoxSaves();
    }
  }

  function applyOptimisticBoxPatch(p: BoxSettingsPayload) {
    if (!store.data) return;
    const nextBoxes = store.data.boxes.map((b) =>
      b.id === p.box_id
        ? {
            ...b,
            title: p.title,
            opacity: p.opacity,
            away_opacity: p.away_opacity,
            title_visibility: p.title_visibility,
            color_rgb: p.color_rgb,
            auto_rollup: p.auto_rollup,
            placement: b.placement ? { ...b.placement, frozen: p.frozen } : b.placement,
          }
        : b,
    );
    const curSel = store.data.selected_box;
    const nextSel =
      curSel && curSel.id === p.box_id
        ? {
            ...curSel,
            title: p.title,
            opacity: p.opacity,
            away_opacity: p.away_opacity,
            title_visibility: p.title_visibility,
            color_rgb: p.color_rgb,
            title_font_size_dip: p.title_font_size_dip,
            auto_rollup: p.auto_rollup,
            placement: curSel.placement
              ? { ...curSel.placement, frozen: p.frozen }
              : curSel.placement,
          }
        : curSel;
    store.data = { ...store.data, boxes: nextBoxes, selected_box: nextSel };
    syncedBoxKey = [
      p.box_id,
      p.title,
      p.opacity,
      p.away_opacity,
      p.title_visibility,
      nextSel?.placement?.frozen,
      p.color_rgb,
      p.title_font_size_dip,
      p.auto_rollup,
    ].join(':');
  }

  async function drainBoxSaves() {
    if (saveInFlight || pendingPayload === null) return;
    saveInFlight = true;
    syncingLive = true;
    try {
      while (pendingPayload !== null) {
        if (saveTimer !== null) {
          clearTimeout(saveTimer);
          saveTimer = null;
        }
        const latest = pendingPayload;
        pendingPayload = null;
        const resp = await sendIpc<{ Error?: { message?: string } }>({
          UpdateBoxSettings: latest,
        });
        if (resp && typeof resp === 'object' && 'Error' in resp && resp.Error) {
          store.notify(resp.Error.message ?? 'Failed to update box');
        }
      }
    } catch (err) {
      store.notify(err instanceof Error ? err.message : String(err));
    } finally {
      saveInFlight = false;
      syncingLive = false;
      if (pendingPayload !== null && saveTimer === null) {
        void drainBoxSaves();
      } else {
        store.scheduleRefresh(220);
      }
    }
  }

  async function createBox() {
    const title = newBoxTitle.trim() || store.l('New Box', 'صندوق جديد');
    const offset = (boxes.length % 5) * 28;
    const resp = await store.runIpc<{ BoxCreated?: { box_id: number } }>(
      {
        CreateBox: {
          title,
          placement: {
            monitor_id: '',
            rect_dip: { x: 48 + offset, y: 48 + offset, width: 340, height: 260 },
            z_order: boxes.length,
            frozen: false,
            rolled_up: false,
            visible: true,
            maximized: false,
            restore_rect_dip: null,
          },
        },
      },
      store.l('Desktop box created', 'تم إنشاء صندوق سطح المكتب'),
    );
    if (resp) {
      newBoxTitle = '';
      creating = false;
      const newId = resp.BoxCreated?.box_id;
      if (newId !== undefined && studioOpen) {
        await store.loadBoxDetails(newId);
      }
    }
  }

  function nextDefaultTabName(box: BoxDetailsInfo): string {
    const prefix = store.l('Tab', 'تبويب');
    let n = box.tabs.length + 1;
    while (box.tabs.some((t) => t.name.toLowerCase() === `${prefix} ${n}`.toLowerCase())) {
      n += 1;
    }
    return `${prefix} ${n}`;
  }

  async function addTab(explicitName?: string) {
    if (!selectedBox) return;
    const name = (explicitName ?? newTabName).trim() || nextDefaultTabName(selectedBox);
    const resp = await store.runIpc<{ TabCreated?: { tab_id: number } }>(
      { AddTab: { box_id: selectedBox.id, name, source: 'Manual' } },
      store.l('Tab added', 'تمت إضافة التبويب'),
    );
    if (resp) {
      if (explicitName === undefined) newTabName = '';
      const newTabId = resp.TabCreated?.tab_id;
      if (newTabId !== undefined) {
        await store.runIpc(
          { SetActiveTab: { box_id: selectedBox.id, tab_id: newTabId } },
          undefined,
          { deferRefresh: true },
        );
      }
    }
  }

  function startRenameTab(tab: TabDetailsInfo) {
    renamingTabId = tab.id;
    renameTabValue = tab.name;
  }

  async function commitRenameTab() {
    if (!selectedBox || renamingTabId === null) return;
    const tabId = renamingTabId;
    const trimmed = renameTabValue.trim();
    renamingTabId = null;
    if (!trimmed) return;
    const current = selectedBox.tabs.find((t) => t.id === tabId);
    if (current && current.name === trimmed) return;
    await store.runIpc({
      RenameTab: { box_id: selectedBox.id, tab_id: tabId, name: trimmed },
    });
  }

  async function selectBoxTab(tabId: number) {
    if (!selectedBox || selectedBox.active_tab === tabId) return;
    await store.runIpc(
      { SetActiveTab: { box_id: selectedBox.id, tab_id: tabId } },
      undefined,
      { deferRefresh: false },
    );
  }

  async function updateActiveTab(patch: {
    sortMode?: SortMode;
    descending?: boolean;
    viewKind?: BoxViewKind;
    iconSize?: 'Small' | 'Medium' | 'Large';
    showNames?: boolean;
  }) {
    if (!activeTabObj) return;
    await store.runIpc({
      UpdateTabSettings: {
        tab_id: activeTabObj.id,
        sort: {
          mode: patch.sortMode ?? activeTabObj.sort.mode,
          descending: patch.descending ?? activeTabObj.sort.descending,
        },
        view: {
          kind: patch.viewKind ?? activeTabObj.view.kind,
          icon_size: patch.iconSize ?? activeTabObj.view.icon_size,
          show_names: patch.showNames ?? activeTabObj.view.show_names,
        },
        source: activeTabObj.source,
      },
    });
  }

  async function confirmDeleteBox() {
    if (confirmDeleteBoxId === null) return;
    const id = confirmDeleteBoxId;
    confirmDeleteBoxId = null;
    studioOpen = false;
    await store.runIpc(
      { DeleteBox: { box_id: id } },
      store.l('Box removed (safety snapshot recorded)', 'تم حذف الصندوق مع حفظ لقطة تلقائية'),
    );
  }

  function iconSizeKey(val: TabDetailsInfo['view']['icon_size']): 'Small' | 'Medium' | 'Large' {
    if (val === 'Small' || val === 'Large') return val;
    return 'Medium';
  }

  function sliderPct(val: number, min: number, max: number): string {
    return `${Math.min(100, Math.max(0, ((val - min) / (max - min)) * 100)).toFixed(1)}%`;
  }
</script>

<div class="page">
  {#if studioOpen && selectedBox}
    <div class="studio-head">
      <div class="studio-head-start">
        <button type="button" class="btn btn-back" onclick={closeBoxStudio}>
          {#if store.direction === 'rtl'}
            <ArrowRight size={15} strokeWidth={1.8} />
          {:else}
            <ArrowLeft size={15} strokeWidth={1.8} />
          {/if}
          <span>{store.l('All Boxes', 'كل الصناديق')}</span>
        </button>

        {#if boxes.length > 1}
          <div class="box-switcher">
            {#each boxes as b (b.id)}
              <button
                type="button"
                class="switcher-pill"
                class:active={b.id === selectedBox.id}
                onclick={() => openBoxStudio(b.id)}
              >
                {b.title}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <div class="studio-head-end">
        <span class="sync-pill" class:syncing={syncingLive}>
          {syncingLive
            ? store.l('Applying…', 'جارٍ التطبيق…')
            : store.l('Live Synced', 'متزامن مباشرة')}
        </span>
      </div>
    </div>

    <div class="studio-grid">
      <div class="studio-preview-col">
        <BoxLivePreview
          title={editTitle}
          titleVisibility={editTitleVis}
          titleFontSize={editFontSize}
          opacity={editOpacity}
          awayOpacity={editAwayOpacity}
          colorRgb={editColorRgb}
          autoRollup={editAutoRollup}
          frozen={editFrozen}
          tabs={selectedBox.tabs}
          activeTabId={selectedBox.active_tab}
          viewKind={activeTabObj?.view.kind ?? 'Grid'}
          iconSize={activeTabObj ? iconSizeKey(activeTabObj.view.icon_size) : 'Medium'}
          showNames={activeTabObj?.view.show_names ?? true}
          accentRgb={effectiveAccentRgb}
          {frostedGlass}
          {wallpaper}
          {wallpaperFailed}
          {previewMode}
          {showSampleItems}
          onPreviewModeChange={(m) => (previewMode = m)}
          onToggleSampleItems={(v) => (showSampleItems = v)}
          onSelectTab={(id) => void selectBoxTab(id)}
          onAddTab={() => void addTab('')}
          onWallpaperError={() => (wallpaperFailed = true)}
        />
      </div>

      <div class="studio-controls-col">
        <section class="ctrl-section">
          <p class="group-label">{store.l('Appearance', 'المظهر')}</p>
          <div class="ctrl-card">
            <div class="ctrl-row">
              <label class="ctrl-lbl" for="box-title-in">{store.l('Title', 'العنوان')}</label>
              <input
                id="box-title-in"
                class="field-input"
                type="text"
                bind:value={editTitle}
                oninput={() => queueLiveBoxSave(160)}
                onblur={() => queueLiveBoxSave(0)}
                onkeydown={(e) => {
                  if (e.key === 'Enter') queueLiveBoxSave(0);
                }}
              />
            </div>

            <div class="ctrl-row">
              <span class="ctrl-lbl">{store.l('Title Bar', 'شريط العنوان')}</span>
              <SegmentedControl
                ariaLabel={store.l('Title visibility', 'ظهور العنوان')}
                value={editTitleVis}
                options={[
                  { value: 'Always', label: store.l('Always', 'دائماً') },
                  { value: 'Mouseover', label: store.l('Hover', 'تمرير') },
                  { value: 'InTabMode', label: store.l('Tabs', 'تبويب') },
                  { value: 'Never', label: store.l('Off', 'مخفي') },
                ]}
                onchange={(v) => {
                  editTitleVis = v as TitleVisibility;
                  queueLiveBoxSave(0);
                }}
              />
            </div>

            <div class="ctrl-row">
              <div class="range-head">
                <span class="ctrl-lbl">{store.l('Active Opacity', 'الشفافية النشطة')}</span>
                <span class="mono val-readout"><bdi>{Math.round(editOpacity * 100)}%</bdi></span>
              </div>
              <input
                class="precision-slider"
                type="range"
                min="0.1"
                max="1"
                step="0.02"
                style:--fill={sliderPct(editOpacity, 0.1, 1)}
                bind:value={editOpacity}
                oninput={() => {
                  previewMode = 'active';
                  queueLiveBoxSave(110);
                }}
                onchange={() => queueLiveBoxSave(0)}
              />
            </div>

            <div class="ctrl-row">
              <div class="range-head">
                <span class="ctrl-lbl">{store.l('Away Opacity', 'شفافية الابتعاد')}</span>
                <span class="mono val-readout"><bdi>{Math.round(editAwayOpacity * 100)}%</bdi></span>
              </div>
              <input
                class="precision-slider"
                type="range"
                min="0.05"
                max="1"
                step="0.02"
                style:--fill={sliderPct(editAwayOpacity, 0.05, 1)}
                bind:value={editAwayOpacity}
                oninput={() => {
                  previewMode = 'away';
                  queueLiveBoxSave(110);
                }}
                onchange={() => queueLiveBoxSave(0)}
              />
            </div>

            <div class="ctrl-row">
              <div class="range-head">
                <span class="ctrl-lbl">{store.l('Surface Tint', 'لون السطح')}</span>
                <span class="mono val-readout">
                  {editColorRgb === null ? store.l('Auto', 'تلقائي') : rgbToHex(editColorRgb).toUpperCase()}
                </span>
              </div>
              <div class="swatch-bar">
                {#each COLOR_SWATCHES as sw (sw.labelEn)}
                  <button
                    type="button"
                    class="swatch-dot"
                    class:active={editColorRgb === sw.rgb}
                    class:is-default={sw.rgb === null}
                    title={store.l(sw.labelEn, sw.labelAr)}
                    aria-label={store.l(sw.labelEn, sw.labelAr)}
                    style:background={sw.rgb === null ? 'linear-gradient(135deg, #27272e, #121218)' : rgbToHex(sw.rgb)}
                    onclick={() => {
                      editColorRgb = sw.rgb;
                      queueLiveBoxSave(0);
                    }}
                  ></button>
                {/each}
                <button
                  type="button"
                  class="custom-tint-btn"
                  class:active={editColorRgb !== null && !isPresetColor(editColorRgb)}
                  title={store.l('Custom color', 'لون مخصص')}
                  onclick={() => colorInputEl?.click()}
                >
                  <Pipette size={12} strokeWidth={1.8} />
                  <span>{store.l('Custom', 'مخصص')}</span>
                </button>
                <input
                  bind:this={colorInputEl}
                  class="hidden-color-input"
                  type="color"
                  value={rgbToHex(editColorRgb)}
                  oninput={(e) => {
                    editColorRgb = hexToRgb((e.target as HTMLInputElement).value);
                    queueLiveBoxSave(110);
                  }}
                  onchange={() => queueLiveBoxSave(0)}
                />
              </div>
            </div>

            <div class="ctrl-row">
              <div class="range-head">
                <span class="ctrl-lbl">{store.l('Title Font Size', 'حجم خط العنوان')}</span>
                <span class="mono val-readout"><bdi>{editFontSize.toFixed(0)} px</bdi></span>
              </div>
              <input
                class="precision-slider"
                type="range"
                min="9"
                max="24"
                step="1"
                style:--fill={sliderPct(editFontSize, 9, 24)}
                bind:value={editFontSize}
                oninput={() => queueLiveBoxSave(110)}
                onchange={() => queueLiveBoxSave(0)}
              />
            </div>
          </div>
        </section>

        <section class="ctrl-section">
          <p class="group-label">{store.l('Behavior', 'السلوك')}</p>
          <div class="ctrl-card">
            <Toggle
              checked={editAutoRollup}
              label={store.l('Auto-Rollup on Hover', 'طي تلقائي عند الابتعاد')}
              description={store.l(
                'Collapse smoothly to the title bar when cursor leaves; expand on hover.',
                'طي الصندوق تلقائياً إلى شريط العنوان عند ابتعاد المؤشر وتوسيعه عند التمرير.',
              )}
              onchange={(v) => {
                editAutoRollup = v;
                queueLiveBoxSave(0);
              }}
            />
            <Toggle
              checked={editFrozen}
              label={store.l('Freeze Position & Size', 'تثبيت الموضع والحجم')}
              onchange={(v) => {
                editFrozen = v;
                queueLiveBoxSave(0);
              }}
            />
          </div>
        </section>

        <section class="ctrl-section">
          <p class="group-label">{store.l('Tabs & Layout', 'التبويبات والتخطيط')}</p>
          <div class="ctrl-card tab-card">
            <div class="tab-pills">
              {#each selectedBox.tabs as tab (tab.id)}
                <div class="tab-pill" class:active={tab.id === selectedBox.active_tab}>
                  {#if renamingTabId === tab.id}
                    <input
                      class="tab-rename-input"
                      type="text"
                      bind:value={renameTabValue}
                      onblur={() => void commitRenameTab()}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') void commitRenameTab();
                        if (e.key === 'Escape') renamingTabId = null;
                      }}
                    />
                  {:else}
                    <button
                      type="button"
                      class="tab-pill-main"
                      onclick={() => void selectBoxTab(tab.id)}
                      ondblclick={() => startRenameTab(tab)}
                    >
                      <span>{tab.name}</span>
                      {#if tab.item_count > 0}
                        <span class="muted tabular"><bdi>{tab.item_count}</bdi></span>
                      {/if}
                    </button>
                    <button
                      type="button"
                      class="tab-pill-ico"
                      title={store.l('Rename tab', 'إعادة تسمية التبويب')}
                      aria-label={store.l('Rename tab', 'إعادة تسمية التبويب')}
                      onclick={() => startRenameTab(tab)}
                    >
                      <Pencil size={11} strokeWidth={1.7} />
                    </button>
                    {#if selectedBox.tabs.length > 1}
                      <button
                        type="button"
                        class="tab-pill-del"
                        aria-label={store.l('Remove tab', 'حذف التبويب')}
                        onclick={() =>
                          store.runIpc({ RemoveTab: { box_id: selectedBox.id, tab_id: tab.id } })}
                      >
                        <Trash2 size={11.5} strokeWidth={1.6} />
                      </button>
                    {/if}
                  {/if}
                </div>
              {/each}
            </div>

            <form
              class="add-tab-row"
              onsubmit={(e) => {
                e.preventDefault();
                void addTab();
              }}
            >
              <input
                class="field-input"
                type="text"
                placeholder={store.l('New tab name...', 'اسم التبويب الجديد...')}
                bind:value={newTabName}
              />
              <button type="submit" class="btn btn-sm" disabled={store.busy}>
                <FolderPlus size={13} strokeWidth={1.7} />
                <span>{store.l('Add', 'إضافة')}</span>
              </button>
            </form>
          </div>

          {#if activeTabObj}
            <div class="ctrl-card">
              <div class="ctrl-row">
                <label class="ctrl-lbl" for="tab-sort-sel">{store.l('Sort Order', 'الترتيب')}</label>
                <select
                  id="tab-sort-sel"
                  class="field-select"
                  value={activeTabObj.sort.mode}
                  onchange={(e) =>
                    updateActiveTab({ sortMode: (e.target as HTMLSelectElement).value as SortMode })}
                >
                  <option value="None">{store.l('Manual', 'يدوي')}</option>
                  <option value="Name">{store.l('Name', 'الاسم')}</option>
                  <option value="Size">{store.l('Size', 'الحجم')}</option>
                  <option value="ItemType">{store.l('Type', 'النوع')}</option>
                  <option value="DateModified">{store.l('Date Modified', 'تاريخ التعديل')}</option>
                  <option value="DateAdded">{store.l('Date Added', 'تاريخ الإضافة')}</option>
                  <option value="UsageFrequency">{store.l('Most Used', 'الأكثر استخداماً')}</option>
                </select>
              </div>

              <div class="setting-row">
                <span class="setting-title">{store.l('Layout', 'التخطيط')}</span>
                <SegmentedControl
                  ariaLabel={store.l('Layout', 'التخطيط')}
                  value={activeTabObj.view.kind}
                  options={[
                    { value: 'Grid', label: store.l('Grid', 'شبكة') },
                    { value: 'List', label: store.l('List', 'قائمة') },
                  ]}
                  onchange={(v) => updateActiveTab({ viewKind: v as BoxViewKind })}
                />
              </div>

              <div class="setting-row">
                <span class="setting-title">{store.l('Icons', 'الأيقونات')}</span>
                <SegmentedControl
                  ariaLabel={store.l('Icons', 'الأيقونات')}
                  value={iconSizeKey(activeTabObj.view.icon_size)}
                  options={[
                    { value: 'Small', label: store.l('S', 'ص') },
                    { value: 'Medium', label: store.l('M', 'م') },
                    { value: 'Large', label: store.l('L', 'ك') },
                  ]}
                  onchange={(v) => updateActiveTab({ iconSize: v as 'Small' | 'Medium' | 'Large' })}
                />
              </div>

              <Toggle
                checked={activeTabObj.view.show_names}
                label={store.l('Show Item Labels', 'إظهار أسماء العناصر')}
                onchange={(v) => updateActiveTab({ showNames: v })}
              />
            </div>
          {/if}
        </section>

        <section class="danger-zone">
          <button
            type="button"
            class="btn btn-danger"
            style:width="100%"
            onclick={() => (confirmDeleteBoxId = selectedBox.id)}
          >
            <Trash2 size={14} strokeWidth={1.6} />
            <span>{store.l('Delete Box', 'حذف الصندوق')}</span>
          </button>
        </section>
      </div>
    </div>
  {:else}
    <div class="page-head">
      <div>
        <h1>{store.l('Desktop Boxes', 'صناديق سطح المكتب')}</h1>
        <p class="page-sub">
          {store.l(
            'Organize desktop items into clean, GPU-rendered spaces without moving files on disk.',
            'نظّم عناصر سطح المكتب في مساحات أنيقة دون نقل أو حذف أي ملف من القرص.',
          )}
        </p>
      </div>

      {#if store.connected}
        <div class="head-actions">
          <button
            type="button"
            class="btn btn-icon"
            title={store.l('Show all boxes', 'إظهار كل الصناديق')}
            aria-label={store.l('Show all boxes', 'إظهار كل الصناديق')}
            disabled={store.busy}
            onclick={() => store.runIpc({ SetBoxesVisible: { visible: true } })}
          >
            <Eye size={16} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            class="btn btn-icon"
            title={store.l('Hide all boxes', 'إخفاء كل الصناديق')}
            aria-label={store.l('Hide all boxes', 'إخفاء كل الصناديق')}
            disabled={store.busy}
            onclick={() => store.runIpc({ SetBoxesVisible: { visible: false } })}
          >
            <EyeOff size={16} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            class="btn btn-icon"
            title={store.l('Clean missing items', 'تنظيف العناصر المفقودة')}
            aria-label={store.l('Clean missing items', 'تنظيف العناصر المفقودة')}
            disabled={store.busy}
            onclick={() =>
              store.runIpc(
                { CleanupMissingItems: { scope: 'AllMissing' } },
                store.l('Missing references cleaned', 'تم تنظيف العناصر المفقودة'),
              )}
          >
            <Sparkles size={16} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            class="btn btn-cta"
            disabled={store.busy}
            onclick={() => (creating = !creating)}
          >
            <Plus size={15} strokeWidth={2} />
            <span>{store.l('New Box', 'صندوق جديد')}</span>
          </button>
        </div>
      {/if}
    </div>

    {#if creating && store.connected}
      <form
        class="create-bar sheet-pad view-enter"
        onsubmit={(e) => {
          e.preventDefault();
          void createBox();
        }}
      >
        <input
          class="field-input"
          type="text"
          placeholder={store.l('Name your new desktop box...', 'اسم الصندوق الجديد...')}
          bind:value={newBoxTitle}
        />
        <button type="submit" class="btn btn-cta" disabled={store.busy}>
          <Check size={14} strokeWidth={2} />
          <span>{store.l('Create', 'إنشاء')}</span>
        </button>
        <button type="button" class="btn btn-ghost" onclick={() => (creating = false)}>
          {store.l('Cancel', 'إلغاء')}
        </button>
      </form>
    {/if}

    {#if boxes.length === 0}
      <EmptyState
        title={store.connected
          ? store.l('No desktop boxes yet', 'لا توجد صناديق سطح مكتب بعد')
          : store.startingEngine
            ? store.l('Starting Deskr Engine...', 'جارٍ تشغيل محرك Deskr...')
            : store.l('Start Deskr Engine to manage boxes', 'شغّل محرك Deskr لإدارة الصناديق')}
        subtitle={store.connected
          ? store.l(
              'Create your first box to group shortcuts, projects, and files right on your desktop.',
              'أنشئ صندوقك الأول لتجميع اختصاراتك وملفاتك بوضوح على سطح المكتب.',
            )
          : store.startingEngine
            ? store.l(
                'Loading your live desktop boxes and saved layout automatically.',
                'جارٍ تحميل صناديق سطح المكتب والتخطيط المحفوظ تلقائياً.',
              )
            : store.l(
                'Live desktop boxes run natively inside the pure-Rust background engine. Use Start Engine above to activate.',
                'تعمل صناديق سطح المكتب أصلياً داخل محرك Rust في الخلفية. استخدم زر تشغيل المحرك بالأعلى للتفعيل.',
              )}
      >
        {#snippet icon()}
          <Layers size={24} strokeWidth={1.5} />
        {/snippet}
        {#snippet action()}
          {#if store.connected}
            <button type="button" class="btn btn-cta" onclick={() => (creating = true)}>
              <Plus size={15} strokeWidth={2} />
              <span>{store.l('Create First Box', 'إنشاء أول صندوق')}</span>
            </button>
          {/if}
        {/snippet}
      </EmptyState>
    {:else}
      <div class="box-grid">
        {#each boxes as b (b.id)}
          <button type="button" class="box-card" onclick={() => openBoxStudio(b.id)}>
            <BoxCardThumb
              box={b}
              accentRgb={effectiveAccentRgb}
              {frostedGlass}
              {wallpaper}
              {wallpaperFailed}
              onWallpaperError={() => (wallpaperFailed = true)}
            />

            <div class="box-card-foot">
              <div class="box-card-meta">
                <h3>{b.title}</h3>
                <p class="tabular">
                  <bdi>{b.item_count}</bdi>
                  {store.l('items', 'عناصر')} · <bdi>{b.tab_count}</bdi>
                  {b.tab_count === 1 ? store.l('tab', 'تبويب') : store.l('tabs', 'تبويبات')}
                  · <bdi>{Math.round((b.opacity ?? 0.82) * 100)}%</bdi>
                </p>
              </div>
              <span class="customize-chip">
                <SlidersHorizontal size={13} strokeWidth={1.7} />
                <span>{store.l('Customize', 'تخصيص')}</span>
              </span>
            </div>
          </button>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<ConfirmModal
  open={confirmDeleteBoxId !== null}
  danger={true}
  title={store.l('Delete Desktop Box', 'حذف صندوق سطح المكتب')}
  body={store.l(
    'An automatic recovery snapshot will be recorded first. Your underlying files on disk are never deleted.',
    'سيتم حفظ لقطة استعادة تلقائية أولاً. لن يتم حذف أي ملفات فعلية من القرص.',
  )}
  confirmLabel={store.l('Delete Box', 'حذف الصندوق')}
  cancelLabel={store.l('Cancel', 'إلغاء')}
  onconfirm={confirmDeleteBox}
  oncancel={() => (confirmDeleteBoxId = null)}
/>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 20px;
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
    line-height: var(--leading-tight);
  }

  .page-sub {
    margin: 4px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .create-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
  }

  .box-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));
    gap: 18px;
  }

  .box-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px;
    border-radius: 14px;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    text-align: start;
    transition:
      background 150ms ease,
      border-color 150ms ease,
      transform 200ms cubic-bezier(0.22, 1, 0.36, 1),
      box-shadow 180ms ease;
  }

  .box-card:hover {
    background: var(--surface-interactive);
    border-color: var(--border-strong);
    transform: translateY(-2px);
    box-shadow: var(--shadow-card-hover);
  }

  .box-card:active {
    transform: scale(0.99);
  }

  .box-card-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 2px 4px 4px;
  }

  .box-card-meta {
    min-width: 0;
  }

  .box-card-meta h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .box-card-meta p {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .customize-chip {
    height: 30px;
    padding-inline: 10px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .box-card:hover .customize-chip {
    background: rgba(255, 255, 255, 0.09);
    border-color: rgba(255, 255, 255, 0.14);
    color: var(--text-primary);
  }

  /* Studio Workspace */
  .studio-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .studio-head-start {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .btn-back {
    height: 34px;
    padding-inline: 12px;
    border-radius: 9px;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 550;
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .btn-back:hover {
    background: var(--surface-interactive);
    border-color: var(--border-strong);
  }

  .box-switcher {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px;
    border-radius: 10px;
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
  }

  .switcher-pill {
    height: 28px;
    padding-inline: 11px;
    border-radius: 7px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .switcher-pill.active {
    background: var(--surface-hover);
    color: var(--text-primary);
  }

  .sync-pill {
    height: 26px;
    padding-inline: 10px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.11);
    border: 1px solid rgba(34, 197, 94, 0.24);
    color: #86efac;
    font-size: 11.5px;
    font-weight: 550;
    display: inline-flex;
    align-items: center;
  }

  .sync-pill.syncing {
    background: rgba(59, 130, 246, 0.14);
    border-color: rgba(59, 130, 246, 0.28);
    color: #93c5fd;
  }

  .studio-grid {
    display: grid;
    grid-template-columns: minmax(400px, 1.15fr) minmax(350px, 440px);
    gap: 22px;
    align-items: start;
  }

  @media (max-width: 980px) {
    .studio-grid {
      grid-template-columns: 1fr;
    }
  }

  .studio-preview-col {
    position: sticky;
    top: 12px;
  }

  @media (max-width: 980px) {
    .studio-preview-col {
      position: static;
    }
  }

  .studio-controls-col {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .ctrl-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .ctrl-card {
    background: var(--surface-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 13px;
    overflow: hidden;
  }

  .ctrl-row {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 13px 16px;
    position: relative;
  }

  .ctrl-row + .ctrl-row::before {
    content: '';
    position: absolute;
    top: 0;
    inset-inline: 16px;
    height: 1px;
    background: var(--hairline);
  }

  .ctrl-lbl {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .range-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .val-readout {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .precision-slider {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 4px;
    border-radius: 999px;
    background: linear-gradient(
      to right,
      rgba(255, 255, 255, 0.72) 0%,
      rgba(255, 255, 255, 0.72) var(--fill, 50%),
      rgba(255, 255, 255, 0.12) var(--fill, 50%),
      rgba(255, 255, 255, 0.12) 100%
    );
    outline: none;
    cursor: pointer;
  }

  :global([dir='rtl']) .precision-slider {
    background: linear-gradient(
      to left,
      rgba(255, 255, 255, 0.72) 0%,
      rgba(255, 255, 255, 0.72) var(--fill, 50%),
      rgba(255, 255, 255, 0.12) var(--fill, 50%),
      rgba(255, 255, 255, 0.12) 100%
    );
  }

  .precision-slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #f8fafc;
    border: 2px solid #18181f;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
    transition: transform 120ms ease;
  }

  .precision-slider::-webkit-slider-thumb:hover {
    transform: scale(1.12);
  }

  .swatch-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .swatch-dot {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.22);
    transition: transform 120ms ease, box-shadow 140ms ease;
  }

  .swatch-dot:hover {
    transform: scale(1.1);
  }

  .swatch-dot.active {
    box-shadow:
      0 0 0 2px #111115,
      0 0 0 3.5px #f8fafc;
  }

  .custom-tint-btn {
    height: 26px;
    padding-inline: 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-inline-start: auto;
  }

  .custom-tint-btn:hover,
  .custom-tint-btn.active {
    background: rgba(255, 255, 255, 0.12);
    border-color: rgba(255, 255, 255, 0.22);
    color: var(--text-primary);
  }

  .hidden-color-input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }

  .tab-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
  }

  .tab-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tab-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 30px;
    padding-inline: 10px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .tab-pill.active {
    background: var(--accent-soft);
    border-color: rgba(59, 130, 246, 0.34);
    color: var(--accent-bright);
  }

  .tab-pill-main {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 550;
  }

  .tab-pill-ico,
  .tab-pill-del {
    color: var(--text-muted);
    display: inline-flex;
    padding: 2px;
  }

  .tab-pill-ico:hover {
    color: var(--text-primary);
  }

  .tab-pill-del:hover {
    color: var(--status-danger);
  }

  .tab-rename-input {
    width: 104px;
    height: 22px;
    padding-inline: 5px;
    border-radius: 5px;
    background: #0a0a0e;
    border: 1px solid var(--accent-bright);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .add-tab-row {
    display: flex;
    gap: 8px;
  }

  .danger-zone {
    padding-top: 2px;
  }
</style>
