<script lang="ts">
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import Layers from '@lucide/svelte/icons/layers';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import ConfirmModal from '../components/ui/ConfirmModal.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { BoxDetailsInfo, BoxViewKind, SortMode, TabDetailsInfo, TitleVisibility } from '../lib/types';

  const colorSwatches: Array<{ label: string; rgb: number | null }> = [
    { label: 'Default', rgb: null },
    { label: 'Slate', rgb: 0x1e242e },
    { label: 'Steel', rgb: 0x1c2c3d },
    { label: 'Pine', rgb: 0x1c2f2a },
    { label: 'Amber', rgb: 0x332a1d },
    { label: 'Clay', rgb: 0x342126 },
  ];

  let newBoxTitle = $state('');
  let newTabName = $state('');
  let confirmDeleteBoxId = $state<number | null>(null);

  // Local editable form state synced whenever selected_box changes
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
    if (rgb === null) return 'transparent';
    return `#${(rgb & 0xffffff).toString(16).padStart(6, '0')}`;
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
    if (ok) newBoxTitle = '';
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
      store.l('Box settings saved', 'تم حفظ إعدادات الصندوق'),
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
    await store.runIpc(
      { DeleteBox: { box_id: id } },
      store.l('Box deleted (pre-change snapshot saved)', 'تم حذف الصندوق مع حفظ لقطة تلقائية'),
    );
  }

  function iconSizeKey(val: TabDetailsInfo['view']['icon_size']): string {
    return typeof val === 'string' ? val : 'Medium';
  }
</script>

<div class="view-stack">
  <section class="panel toolbar-bar">
    <form
      class="create-form"
      onsubmit={(e) => {
        e.preventDefault();
        void createBox();
      }}
    >
      <input
        class="field-input"
        type="text"
        placeholder={store.l('New box title...', 'اسم الصندوق الجديد...')}
        bind:value={newBoxTitle}
        disabled={!store.connected || store.busy}
      />
      <button type="submit" class="btn btn-primary" disabled={!store.connected || store.busy}>
        <Plus size={14} strokeWidth={1.6} />
        <span>{store.t('center', 'btn_new_box', store.l('New Box', 'صندوق جديد'))}</span>
      </button>
    </form>

    <div class="toolbar-actions">
      <button
        type="button"
        class="btn"
        disabled={!store.connected || store.busy}
        onclick={() => store.runIpc({ SetBoxesVisible: { visible: true } })}
      >
        <Eye size={14} strokeWidth={1.5} />
        <span>{store.l('Show All', 'إظهار الكل')}</span>
      </button>
      <button
        type="button"
        class="btn"
        disabled={!store.connected || store.busy}
        onclick={() => store.runIpc({ SetBoxesVisible: { visible: false } })}
      >
        <EyeOff size={14} strokeWidth={1.5} />
        <span>{store.l('Hide All', 'إخفاء الكل')}</span>
      </button>
      <button
        type="button"
        class="btn"
        disabled={!store.connected || store.busy}
        onclick={() =>
          store.runIpc(
            { CleanupMissingItems: { scope: 'AllMissing' } },
            store.l('Missing items cleaned', 'تم تنظيف العناصر المفقودة'),
          )}
      >
        <span>{store.t('center', 'btn_clean_missing', store.l('Clean Missing', 'تنظيف المفقود'))}</span>
      </button>
    </div>
  </section>

  <div class="split-layout">
    <section class="panel list-pane">
      <div class="panel-head">
        <h2>
          <Layers size={15} strokeWidth={1.5} />
          <span>{store.l('Workspace Boxes', 'صناديق مساحة العمل')}</span>
        </h2>
        <span class="badge tabular"><bdi>{boxes.length}</bdi></span>
      </div>

      {#if boxes.length === 0}
        <p class="empty-msg">
          {store.connected
            ? store.l('No desktop boxes created yet.', 'لم يتم إنشاء أي صناديق سطح مكتب بعد.')
            : store.l('Start Deskr Engine to inspect and manage live boxes.', 'شغّل محرك Deskr لإدارة الصناديق الحية.')}
        </p>
      {:else}
        <div class="box-list">
          {#each boxes as b (b.id)}
            <button
              type="button"
              class="box-row"
              class:selected={store.activeBoxId === b.id}
              onclick={() => store.loadBoxDetails(b.id)}
            >
              <div class="box-row-main">
                <span class="box-row-title">{b.title}</span>
                <span class="box-row-meta">
                  <bdi>{b.tab_count}</bdi>
                  {store.l('tabs', 'تبويبات')} · <bdi>{b.item_count}</bdi>
                  {store.l('items', 'عناصر')}
                </span>
              </div>
              {#if b.placement?.frozen}
                <span class="badge">{store.l('Frozen', 'مثبّت')}</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </section>

    <section class="panel inspector-pane">
      {#if selectedBox}
        <div class="panel-head">
          <h2>{selectedBox.title}</h2>
          <button
            type="button"
            class="btn btn-danger btn-sm"
            disabled={!store.connected || store.busy}
            onclick={() => (confirmDeleteBoxId = selectedBox.id)}
          >
            <Trash2 size={13} strokeWidth={1.5} />
            <span>{store.l('Delete Box', 'حذف الصندوق')}</span>
          </button>
        </div>

        <div class="inspector-grid">
          <label class="field-label">
            <span>{store.l('Box Title', 'عنوان الصندوق')}</span>
            <input class="field-input" type="text" bind:value={editTitle} />
          </label>

          <label class="field-label">
            <span>{store.l('Title Bar Visibility', 'ظهور شريط العنوان')}</span>
            <SegmentedControl
              ariaLabel={store.l('Title visibility', 'ظهور العنوان')}
              value={editTitleVis}
              options={[
                { value: 'Always', label: store.l('Always', 'دائماً') },
                { value: 'Mouseover', label: store.l('Hover', 'عند التمرير') },
                { value: 'InTabMode', label: store.l('Tabs', 'التبويبات') },
                { value: 'Never', label: store.l('Hidden', 'مخفي') },
              ]}
              onchange={(v) => (editTitleVis = v as TitleVisibility)}
            />
          </label>
        </div>

        <div class="inspector-grid">
          <label class="field-label">
            <span>
              {store.l('Active Opacity', 'الشفافية النشطة')} ·
              <bdi class="mono">{Math.round(editOpacity * 100)}%</bdi>
            </span>
            <input
              class="field-range"
              type="range"
              min="0.1"
              max="1"
              step="0.02"
              bind:value={editOpacity}
            />
          </label>

          <label class="field-label">
            <span>
              {store.l('Cursor-Away Opacity', 'شفافية ابتعاد المؤشر')} ·
              <bdi class="mono">{Math.round(editAwayOpacity * 100)}%</bdi>
            </span>
            <input
              class="field-range"
              type="range"
              min="0.05"
              max="1"
              step="0.02"
              bind:value={editAwayOpacity}
            />
          </label>
        </div>

        <div class="inspector-grid">
          <div class="field-label">
            <span>{store.l('Surface Tint', 'لون السطح')}</span>
            <div class="swatch-row">
              {#each colorSwatches as sw (sw.label)}
                <button
                  type="button"
                  class="swatch"
                  class:active={editColorRgb === sw.rgb}
                  title={sw.label}
                  aria-label={sw.label}
                  style:background={sw.rgb === null ? 'var(--surface-3)' : hexFromRgb(sw.rgb)}
                  onclick={() => (editColorRgb = sw.rgb)}
                ></button>
              {/each}
            </div>
          </div>

          <label class="field-label">
            <span>
              {store.l('Title Font Size', 'حجم خط العنوان')} ·
              <bdi class="mono">{editFontSize.toFixed(0)} DIP</bdi>
            </span>
            <input
              class="field-range"
              type="range"
              min="9"
              max="24"
              step="1"
              bind:value={editFontSize}
            />
          </label>
        </div>

        <Toggle
          checked={editFrozen}
          label={store.l('Freeze Position and Size', 'تثبيت الموضع والحجم')}
          description={store.l(
            'Prevent accidental dragging or resizing on the desktop.',
            'منع تحريك الصندوق أو تغيير حجمه بالخطأ على سطح المكتب.',
          )}
          onchange={(v) => (editFrozen = v)}
        />

        <div class="save-bar">
          {#if selectedBox.placement}
            <span class="mono muted coords">
              <bdi>
                {Math.round(selectedBox.placement.rect_dip.x)},
                {Math.round(selectedBox.placement.rect_dip.y)} ·
                {Math.round(selectedBox.placement.rect_dip.width)}x{Math.round(
                  selectedBox.placement.rect_dip.height,
                )} DIP
              </bdi>
            </span>
          {/if}
          <button
            type="button"
            class="btn btn-primary"
            disabled={!store.connected || store.busy}
            onclick={saveBoxSettings}
          >
            {store.l('Save Box Settings', 'حفظ إعدادات الصندوق')}
          </button>
        </div>

        <div class="divider"></div>

        <div class="tabs-section">
          <div class="panel-head">
            <h2>{store.l('Tabs', 'التبويبات')}</h2>
            <form
              class="inline-tab-form"
              onsubmit={(e) => {
                e.preventDefault();
                void addTab();
              }}
            >
              <input
                class="field-input"
                type="text"
                placeholder={store.l('Tab name...', 'اسم التبويب...')}
                bind:value={newTabName}
                disabled={!store.connected || store.busy}
              />
              <button type="submit" class="btn btn-sm" disabled={!store.connected || store.busy}>
                <FolderPlus size={13} strokeWidth={1.5} />
                <span>{store.l('Add Tab', 'إضافة تبويب')}</span>
              </button>
            </form>
          </div>

          <div class="tab-chips">
            {#each selectedBox.tabs as tab (tab.id)}
              <div class="tab-chip" class:active={tab.id === selectedBox.active_tab}>
                <button
                  type="button"
                  class="tab-chip-btn"
                  onclick={() =>
                    store.runIpc({ SetActiveTab: { box_id: selectedBox.id, tab_id: tab.id } })}
                >
                  <span>{tab.name}</span>
                  <span class="mono muted"><bdi>({tab.item_count})</bdi></span>
                </button>
                {#if selectedBox.tabs.length > 1}
                  <button
                    type="button"
                    class="tab-del"
                    aria-label={store.l('Remove tab', 'حذف التبويب')}
                    onclick={() =>
                      store.runIpc({ RemoveTab: { box_id: selectedBox.id, tab_id: tab.id } })}
                  >
                    <Trash2 size={12} strokeWidth={1.5} />
                  </button>
                {/if}
              </div>
            {/each}
          </div>

          {#if activeTabObj}
            <div class="inspector-grid">
              <label class="field-label">
                <span>{store.l('Sort Order', 'ترتيب العناصر')}</span>
                <select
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
              </label>

              <div class="field-label">
                <span>{store.l('View Layout', 'نمط العرض')}</span>
                <SegmentedControl
                  ariaLabel={store.l('View layout', 'نمط العرض')}
                  value={activeTabObj.view.kind}
                  options={[
                    { value: 'Grid', label: store.l('Grid', 'شبكة') },
                    { value: 'List', label: store.l('List', 'قائمة') },
                  ]}
                  onchange={(v) => updateActiveTab({ viewKind: v as BoxViewKind })}
                />
              </div>
            </div>

            <div class="inspector-grid">
              <div class="field-label">
                <span>{store.l('Icon Size', 'حجم الأيقونات')}</span>
                <SegmentedControl
                  ariaLabel={store.l('Icon size', 'حجم الأيقونات')}
                  value={iconSizeKey(activeTabObj.view.icon_size)}
                  options={[
                    { value: 'Small', label: store.l('Small', 'صغير') },
                    { value: 'Medium', label: store.l('Medium', 'متوسط') },
                    { value: 'Large', label: store.l('Large', 'كبير') },
                  ]}
                  onchange={(v) =>
                    updateActiveTab({ iconSize: v as 'Small' | 'Medium' | 'Large' })}
                />
              </div>

              <Toggle
                checked={activeTabObj.view.show_names}
                label={store.l('Show Item Labels', 'إظهار أسماء العناصر')}
                onchange={(v) => updateActiveTab({ showNames: v })}
              />
            </div>
          {/if}
        </div>
      {:else}
        <p class="empty-msg">
          {store.l(
            'Select a desktop box on the left to inspect its appearance, placement, and tabs.',
            'اختر صندوقاً من القائمة لمعاينة وتعديل مظهره وتبويباته.',
          )}
        </p>
      {/if}
    </section>
  </div>
</div>

<ConfirmModal
  open={confirmDeleteBoxId !== null}
  danger={true}
  title={store.l('Delete Desktop Box', 'حذف صندوق سطح المكتب')}
  body={store.l(
    'An automatic pre-change snapshot will be recorded first. Your underlying files on disk will never be deleted.',
    'سيتم حفظ لقطة استعادة تلقائية قبل الحذف. لن يتم حذف أي ملفات فعلية من القرص.',
  )}
  confirmLabel={store.l('Delete Box', 'حذف الصندوق')}
  cancelLabel={store.l('Cancel', 'إلغاء')}
  onconfirm={confirmDeleteBox}
  oncancel={() => (confirmDeleteBoxId = null)}
/>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .toolbar-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
  }

  .create-form {
    display: flex;
    gap: var(--space-2);
    flex: 1;
    min-width: 220px;
    max-width: 380px;
  }

  .toolbar-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .split-layout {
    display: grid;
    grid-template-columns: 260px 1fr;
    gap: var(--space-4);
    align-items: stretch;
  }

  @media (max-width: 820px) {
    .split-layout {
      grid-template-columns: 1fr;
    }
  }

  .box-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .box-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid transparent;
    text-align: start;
    transition: background var(--dur-fast) var(--ease-fast);
  }

  .box-row:hover {
    background: var(--surface-3);
  }

  .box-row.selected {
    background: var(--accent-subtle);
    border-color: var(--accent-primary);
  }

  .box-row-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .box-row-title {
    font-size: var(--text-base);
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .box-row-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .inspector-pane {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .inspector-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: var(--space-3);
    align-items: end;
  }

  .swatch-row {
    display: flex;
    gap: 8px;
    padding-block: 4px;
  }

  .swatch {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
  }

  .swatch.active {
    border-color: var(--accent-interactive);
    box-shadow: 0 0 0 2px var(--accent-ring);
  }

  .save-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding-top: var(--space-1);
  }

  .coords {
    font-size: var(--text-xs);
  }

  .tabs-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .inline-tab-form {
    display: flex;
    gap: var(--space-2);
    max-width: 260px;
  }

  .tab-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .tab-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding-inline: 10px;
    min-height: 28px;
    border-radius: var(--radius-control);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .tab-chip.active {
    background: var(--accent-subtle);
    border-color: var(--accent-primary);
  }

  .tab-chip-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-sm);
    color: var(--text-primary);
  }

  .tab-del {
    color: var(--text-muted);
    padding: 2px;
  }

  .tab-del:hover {
    color: var(--status-danger);
  }

  .empty-msg {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
</style>
