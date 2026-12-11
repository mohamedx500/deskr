<script lang="ts">
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import { store } from '../lib/store.svelte';
  import type { PersonalizationSubTab } from '../lib/types';
  import CursorsView from './CursorsView.svelte';
  import PersonalizationIconsTab from './personalization/PersonalizationIconsTab.svelte';
  import PersonalizationStartTab from './personalization/PersonalizationStartTab.svelte';
  import PersonalizationTaskbarTab from './personalization/PersonalizationTaskbarTab.svelte';
  import PersonalizationThemesTab from './personalization/PersonalizationThemesTab.svelte';

  let subTabOptions = $derived([
    { value: 'themes', label: store.l('Themes', 'السمات') },
    { value: 'taskbar', label: store.l('Taskbar', 'شريط المهام') },
    { value: 'start_menu', label: store.l('Start Menu', 'قائمة ابدأ') },
    { value: 'desktop_icons', label: store.l('Desktop Icons', 'أيقونات سطح المكتب') },
    { value: 'mouse', label: store.l('Mouse', 'المؤشرات') },
  ]);

  async function resetInitial() {
    if (store.connected) {
      store.applyOptimisticConfig((c) => {
        c.themes.active_theme_id = null;
        c.appearance.use_system_accent = true;
        c.themes.personalization.enabled = false;
        c.themes.personalization.os_theme_mode = null;
        c.themes.personalization.os_accent_rgb = null;
        c.themes.personalization.auto_match_wallpaper_accent = false;
        c.themes.personalization.taskbar_style = 'initial_setting';
        c.themes.personalization.start_menu_style = 'initial_setting';
        c.themes.personalization.desktop_icon_style.preset = 'initial_setting';
      }, null);
      await store.runIpc(
        'ResetPersonalizationInitial',
        store.l('Restored Initial Setting across Windows personalization', 'تمت استعادة الإعدادات الافتراضية للتخصيص'),
        { deferRefresh: true },
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.themes.active_theme_id = null;
          c.appearance.use_system_accent = true;
          c.themes.personalization.enabled = false;
          c.themes.personalization.os_theme_mode = null;
          c.themes.personalization.os_accent_rgb = null;
          c.themes.personalization.auto_match_wallpaper_accent = false;
          c.themes.personalization.taskbar_style = 'initial_setting';
          c.themes.personalization.start_menu_style = 'initial_setting';
          c.themes.personalization.desktop_icon_style.preset = 'initial_setting';
        },
        store.l('Restored Initial Setting', 'تمت استعادة الإعداد الافتراضي'),
      );
    }
  }
</script>

<div class="hub-page">
  <header class="hub-head">
    <div class="hub-copy">
      <h1>{store.l('Personalization', 'التخصيص')}</h1>
      <p class="hub-sub">
        {store.l(
          'Reversible Windows themes, real Windows 11 XAML Taskbar & Start Menu styles, super-ellipse desktop icons, and cursor packs.',
          'سمات ويندوز القابلة للاستعادة، تنسيق شريط المهام وقائمة ابدأ الأصلية في ويندوز 11، أيقونات سطح المكتب، وحزم المؤشرات.',
        )}
      </p>
    </div>
    <button type="button" class="btn btn-sm reset-btn" onclick={resetInitial}>
      <RotateCcw size={13} strokeWidth={1.65} />
      <span>{store.l('Initial Setting', 'الإعداد الافتراضي')}</span>
    </button>
  </header>

  <div class="hub-tabs">
    <SegmentedControl
      options={subTabOptions}
      value={store.personalizationSubTab}
      ariaLabel={store.l('Personalization sections', 'أقسام التخصيص')}
      onchange={(v) => (store.personalizationSubTab = v as PersonalizationSubTab)}
    />
  </div>

  {#key store.personalizationSubTab}
    <div class="sub-pane view-enter">
      {#if store.personalizationSubTab === 'themes'}
        <PersonalizationThemesTab />
      {:else if store.personalizationSubTab === 'taskbar'}
        <PersonalizationTaskbarTab />
      {:else if store.personalizationSubTab === 'start_menu'}
        <PersonalizationStartTab />
      {:else if store.personalizationSubTab === 'desktop_icons'}
        <PersonalizationIconsTab />
      {:else}
        <CursorsView embedded={true} />
      {/if}
    </div>
  {/key}
</div>

<style>
  .hub-page {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hub-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }

  .hub-copy {
    flex: 1;
    min-width: 0;
  }

  .hub-head h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 650;
    letter-spacing: -0.024em;
    line-height: var(--leading-tight);
  }

  .hub-sub {
    margin: 3px 0 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  @media (max-width: 720px) {
    .hub-head {
      flex-wrap: wrap;
    }

    .hub-sub {
      white-space: normal;
    }
  }

  .reset-btn {
    background: var(--surface-elevated);
    color: var(--text-secondary);
  }

  .reset-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .hub-tabs {
    display: flex;
    align-items: center;
    width: 100%;
  }

  .sub-pane {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
</style>
