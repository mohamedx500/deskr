<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import Layers from '@lucide/svelte/icons/layers';
  import Lock from '@lucide/svelte/icons/lock';
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import ConfirmModal from '../components/ui/ConfirmModal.svelte';
  import EmptyState from '../components/ui/EmptyState.svelte';
  import InspectorDrawer from '../components/ui/InspectorDrawer.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { BoxDetailsInfo, BoxViewKind, SortMode, TabDetailsInfo, TitleVisibility } from '../lib/types';

  const colorSwatches: Array<{ label: string; rgb: number | null }> = [
    { label: 'Default', rgb: null },
    { label: 'Obsidian', rgb: 0x13161c },
    { label: 'Cobalt', rgb: 0x162438 },
    { label: 'Forest', rgb: 0x152924 },
    { label: 'Amber', rgb: 0x2d2417 },
    { label: 'Burgundy', rgb: 0x2e1b22 },
  ];

  let creating = $state(false);
  let newBoxTitle = $state('');
  let newTabName = $state('');
  let inspectorOpen = $state(false);
  let confirmDeleteBoxId = $state<number | null>(null);

  let editTitle = $state('');
  let editFrozen = $state(false);
  let editTitleVis = $state<TitleVisibility>('Always');
  let editOpacity = $state(0.88);
  let editAwayOpacity = $state(0.32);
  let editColorRgb = $state<number | null>(null);
  let editFontSize = $state(13);
  let syncedBoxKey = $state('');

  let boxes = $derived(store.data?.boxes ?? []);
  let selectedBox = $derived<BoxDetailsInfo | null>(store.data?.selected_box ?? null);
  let activeTabObj = $derived<TabDetailsInfo | null>(
    selectedBox?.tabs.find((t) => t.id === selectedBox.active_tab) ?? selectedBox?.tabs[0] ?? null,
  );

  $effect(() => {
    if (!selectedBox) return;
    const key = `${selectedBox.id}:${selectedBox.title}:${selectedBox.opacity}:${selectedBox.away_opacity}:${selectedBox.title_visibility}:${selectedBox.placement?.frozen}:${selectedBox.color_rgb}:${selectedBox.title_font_size_dip}`;
    if (key !== syncedBoxKey) {
      syncedBoxKey = key;
      editTitle = selectedBox.title;
      editFrozen = selectedBox.placement?.frozen ?? false;
      editTitleVis = selectedBox.title_visibility;
      editOpacity = selectedBox.opacity;
      editAwayOpacity = selectedBox.away_opacity;
      editColorRgb = selectedBox.color_rgb;
      editFontSize = selectedBox.title_font_size_dip ?? 13;
    }
  });

  function hexFromRgb(rgb: number | null): string {
    if (rgb === null) return 'var(--surface-active)';
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  async function openBoxInspector(boxId: number) {
    await store.loadBoxDetails(boxId);
    inspectorOpen = true;
  }

  async function createBox() {
    const title = newBoxTitle.trim() || store.l('New Box', 'صندوق جديد');
    const offset = (boxes.length % 5) * 28;
    const ok = await store.runIpc(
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
    if (ok) {
      newBoxTitle = '';
      creating = false;
    }
  }

  async function saveBoxSettings() {
    if (!selectedBox) return;
    await store.runIpc(
      {
        UpdateBoxSettings: {
          box_id: selectedBox.id,
          title: editTitle.trim() || selectedBox.title,
          frozen: editFrozen,
          title_visibility: editTitleVis,
          opacity: editOpacity,
          away_opacity: editAwayOpacity,
          color_rgb: editColorRgb,
          title_font_family: selectedBox.title_font_family,
          title_font_size_dip: editFontSize,
        },
      },
      store.l('Box updated', 'تم تحديث الصندوق'),
    );
  }

  async function addTab() {
    if (!selectedBox) return;
    const name = newTabName.trim() || store.l('Tab', 'تبويب');
    const ok = await store.runIpc(
      { AddTab: { box_id: selectedBox.id, name, source: 'Manual' } },
      store.l('Tab added', 'تمت إضافة التبويب'),
    );
    if (ok) newTabName = '';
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
    inspectorOpen = false;
    await store.runIpc(
      { DeleteBox: { box_id: id } },
      store.l('Box removed (safety snapshot recorded)', 'تم حذف الصندوق مع حفظ لقطة تلقائية'),
    );
  }

  function iconSizeKey(val: TabDetailsInfo['view']['icon_size']): string {
    return typeof val === 'string' ? val : 'Medium';
  }
</script>

<div class="page">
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
        : store.l('Start Deskr Engine to manage boxes', 'شغّل محرك Deskr لإدارة الصناديق')}
      subtitle={store.connected
        ? store.l(
            'Create your first box to group shortcuts, projects, and files right on your desktop.',
            'أنشئ صندوقك الأول لتجميع اختصاراتك وملفاتك بوضوح على سطح المكتب.',
          )
        : store.l(
            'Live desktop boxes run natively inside the pure-Rust background engine.',
            'تعمل صناديق سطح المكتب أصلياً داخل محرك Rust في الخلفية.',
          )}
    >
      {#snippet icon()}
        <Layers size={24} strokeWidth={1.5} />
      {/snippet}
      {#snippet action()}
        {#if store.connected}
          <button
            type="button"
            class="btn btn-cta"
            onclick={() => (creating = true)}
          >
            <Plus size={15} strokeWidth={2} />
            <span>{store.l('Create First Box', 'إنشاء أول صندوق')}</span>
          </button>
        {:else}
          <button
            type="button"
            class="btn btn-cta"
            disabled={store.startingEngine}
            onclick={() => store.startEngine()}
          >
            <Play size={13} strokeWidth={2} />
            <span>
              {store.startingEngine
                ? store.l('Starting Engine...', 'جار التشغيل...')
                : store.l('Start Engine', 'تشغيل المحرك')}
            </span>
          </button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <div class="box-grid">
      {#each boxes as b (b.id)}
        {@const isSelected = store.activeBoxId === b.id && inspectorOpen}
        <button
          type="button"
          class="box-card"
          class:selected={isSelected}
          onclick={() => openBoxInspector(b.id)}
        >
          <div class="box-card-top">
            <div class="box-card-ico">
              <Layers size={16} strokeWidth={1.6} />
            </div>
            <div class="box-card-badges">
              {#if b.placement?.frozen}
                <span class="tag"><Lock size={11} strokeWidth={1.6} /></span>
              {/if}
              <span class="inspect-hint">
                <SlidersHorizontal size={14} strokeWidth={1.6} />
              </span>
            </div>
          </div>

          <div class="box-card-body">
            <h3>{b.title}</h3>
            <p class="tabular">
              <bdi>{b.item_count}</bdi>
              {store.l('items', 'عناصر')} · <bdi>{b.tab_count}</bdi>
              {store.l('tabs', 'تبويبات')}
            </p>
          </div>
        </button>
      {/each}
    </div>
  {/if}
</div>

<InspectorDrawer
  open={inspectorOpen && selectedBox !== null}
  title={selectedBox?.title ?? ''}
  subtitle={store.l('Box appearance, placement & tabs', 'مظهر الصندوق والتبويبات')}
  onclose={() => (inspectorOpen = false)}
>
  {#if selectedBox}
    <section>
      <p class="group-label">{store.l('Appearance', 'المظهر')}</p>
      <div class="sheet">
        <div class="drawer-field-row">
          <label class="drawer-lbl" for="box-title-in">{store.l('Title', 'العنوان')}</label>
          <input id="box-title-in" class="field-input" type="text" bind:value={editTitle} />
        </div>

        <div class="drawer-field-row">
          <span class="drawer-lbl">{store.l('Title Bar', 'شريط العنوان')}</span>
          <SegmentedControl
            ariaLabel={store.l('Title visibility', 'ظهور العنوان')}
            value={editTitleVis}
            options={[
              { value: 'Always', label: store.l('Always', 'دائماً') },
              { value: 'Mouseover', label: store.l('Hover', 'تمرير') },
              { value: 'InTabMode', label: store.l('Tabs', 'تبويب') },
              { value: 'Never', label: store.l('Off', 'مخفي') },
            ]}
            onchange={(v) => (editTitleVis = v as TitleVisibility)}
          />
        </div>

        <div class="drawer-field-row">
          <div class="range-head">
            <span class="drawer-lbl">{store.l('Active Opacity', 'الشفافية النشطة')}</span>
            <span class="mono muted"><bdi>{Math.round(editOpacity * 100)}%</bdi></span>
          </div>
          <input class="field-range" type="range" min="0.1" max="1" step="0.02" bind:value={editOpacity} />
        </div>

        <div class="drawer-field-row">
          <div class="range-head">
            <span class="drawer-lbl">{store.l('Away Opacity', 'شفافية الابتعاد')}</span>
            <span class="mono muted"><bdi>{Math.round(editAwayOpacity * 100)}%</bdi></span>
          </div>
          <input class="field-range" type="range" min="0.05" max="1" step="0.02" bind:value={editAwayOpacity} />
        </div>

        <div class="drawer-field-row">
          <div class="range-head">
            <span class="drawer-lbl">{store.l('Surface Tint', 'لون السطح')}</span>
          </div>
          <div class="swatch-row">
            {#each colorSwatches as sw (sw.label)}
              <button
                type="button"
                class="swatch"
                class:active={editColorRgb === sw.rgb}
                title={sw.label}
                aria-label={sw.label}
                style:background={hexFromRgb(sw.rgb)}
                onclick={() => (editColorRgb = sw.rgb)}
              ></button>
            {/each}
          </div>
        </div>

        <div class="drawer-field-row">
          <div class="range-head">
            <span class="drawer-lbl">{store.l('Title Font Size', 'حجم خط العنوان')}</span>
            <span class="mono muted"><bdi>{editFontSize.toFixed(0)} px</bdi></span>
          </div>
          <input class="field-range" type="range" min="9" max="24" step="1" bind:value={editFontSize} />
        </div>

        <Toggle
          checked={editFrozen}
          label={store.l('Freeze Position & Size', 'تثبيت الموضع والحجم')}
          onchange={(v) => (editFrozen = v)}
        />
      </div>

      <div class="drawer-cta-bar">
        <button type="button" class="btn btn-cta" disabled={store.busy} onclick={saveBoxSettings}>
          <Check size={14} strokeWidth={2} />
          <span>{store.l('Save Changes', 'حفظ التغييرات')}</span>
        </button>
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Tabs', 'التبويبات')}</p>
      <div class="sheet-pad tab-sheet">
        <div class="tab-pills">
          {#each selectedBox.tabs as tab (tab.id)}
            <div class="tab-pill" class:active={tab.id === selectedBox.active_tab}>
              <button
                type="button"
                class="tab-pill-main"
                onclick={() =>
                  store.runIpc({ SetActiveTab: { box_id: selectedBox.id, tab_id: tab.id } })}
              >
                <span>{tab.name}</span>
                {#if tab.item_count > 0}
                  <span class="muted tabular"><bdi>{tab.item_count}</bdi></span>
                {/if}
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
            placeholder={store.l('Add new tab...', 'إضافة تبويب جديد...')}
            bind:value={newTabName}
          />
          <button type="submit" class="btn btn-sm" disabled={store.busy}>
            <FolderPlus size={13} strokeWidth={1.6} />
            <span>{store.l('Add', 'إضافة')}</span>
          </button>
        </form>
      </div>

      {#if activeTabObj}
        <div class="sheet" style:margin-top="12px">
          <div class="drawer-field-row">
            <label class="drawer-lbl" for="tab-sort-sel">{store.l('Sort Order', 'الترتيب')}</label>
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
  {/if}
</InspectorDrawer>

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
    gap: 22px;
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
    line-height: var(--leading-tight);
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

  .create-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
  }

  .box-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 14px;
  }

  .box-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 22px;
    padding: 18px;
    border-radius: var(--radius-lg);
    background: var(--surface-elevated);
    text-align: start;
    transition:
      background var(--dur-fast) var(--ease-press),
      transform var(--dur-fast) var(--ease-spring),
      box-shadow var(--dur-fast) var(--ease-press);
  }

  .box-card:hover {
    background: var(--surface-interactive);
    transform: translateY(-2px);
    box-shadow: var(--shadow-card-hover);
  }

  .box-card:active {
    transform: scale(0.98);
  }

  .box-card.selected {
    box-shadow: inset 0 0 0 1.5px var(--accent-bright);
  }

  .box-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .box-card-ico {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--surface-interactive);
    color: var(--accent-bright);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .box-card-badges {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .inspect-hint {
    color: var(--text-muted);
    opacity: 0;
    transition: opacity var(--dur-fast) ease;
  }

  .box-card:hover .inspect-hint {
    opacity: 1;
  }

  .box-card-body h3 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .box-card-body p {
    margin: 4px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .drawer-field-row {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 13px var(--space-5);
    position: relative;
  }

  .drawer-field-row + .drawer-field-row::before {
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

  .swatch-row {
    display: flex;
    gap: 10px;
  }

  .swatch {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.14);
    transition: transform var(--dur-instant) var(--ease-press);
  }

  .swatch:hover {
    transform: scale(1.1);
  }

  .swatch.active {
    box-shadow:
      0 0 0 2px var(--bg-canvas),
      0 0 0 4px var(--accent-bright);
  }

  .drawer-cta-bar {
    margin-top: 12px;
    display: flex;
    justify-content: flex-end;
  }

  .tab-sheet {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px;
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
    border-radius: var(--radius-pill);
    background: var(--surface-interactive);
  }

  .tab-pill.active {
    background: var(--accent-soft);
    color: var(--accent-bright);
  }

  .tab-pill-main {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-xs);
    font-weight: 500;
  }

  .tab-pill-del {
    color: var(--text-muted);
    display: inline-flex;
    padding: 2px;
  }

  .tab-pill-del:hover {
    color: var(--status-danger);
  }

  .add-tab-row {
    display: flex;
    gap: 8px;
  }

  .danger-zone {
    padding-top: 4px;
  }
</style>
