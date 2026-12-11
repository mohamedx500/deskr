<script lang="ts">
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ConfirmModal from '../components/ui/ConfirmModal.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { ThemeMode } from '../lib/types';

  let confirmRestoreOpen = $state(false);
  let cfg = $derived(store.data?.config ?? null);

  async function toggleAutostart(enabled: boolean) {
    if (store.connected) {
      await store.runIpc({ SetAutostart: { enabled } });
    } else {
      await store.updateConfig((c) => {
        c.general.autostart = enabled;
      });
    }
  }

  async function toggleHideDesktopIcons(hidden: boolean) {
    await store.updateConfig((c) => {
      c.general.hide_desktop_icons = hidden;
      if (hidden) c.general.unboxed_icons_stay_visible = true;
    });
    if (store.connected) {
      await store.runIpc({ SetDesktopIconsVisible: { visible: !hidden } });
    }
  }

  async function confirmRestoreDefaults() {
    confirmRestoreOpen = false;
    if (store.connected) {
      await store.runIpc(
        'RestoreDefaults',
        store.l('Windows defaults restored', 'تمت استعادة إعدادات ويندوز الافتراضية'),
      );
    } else {
      store.notify(store.l('Start Engine to replay the OS state journal', 'شغّل المحرك لاستعادة سجل النظام'));
    }
  }
</script>

{#if cfg}
  <div class="page">
    <div class="page-head">
      <div>
        <h1>{store.l('Settings', 'الإعدادات')}</h1>
        <p class="page-sub">
          {store.l(
            'Preferences sync live with the background engine and persist atomically.',
            'تتزامن التفضيلات فورياً مع محرك الخلفية وتُحفظ بأمان.',
          )}
        </p>
      </div>
    </div>

    <div class="settings-grid">
      <section>
        <p class="group-label">{store.l('Appearance & Language', 'المظهر واللغة')}</p>
      <div class="sheet">
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-title">{store.l('Language', 'اللغة')}</span>
            <span class="setting-desc">
              {store.l('Instant Arabic RTL and English switching.', 'تبديل فوري بين العربية RTL والإنجليزية.')}
            </span>
          </div>
          <SegmentedControl
            ariaLabel={store.l('Language', 'اللغة')}
            value={cfg.general.locale === 'ar' ? 'ar' : 'en'}
            options={[
              { value: 'en', label: 'English' },
              { value: 'ar', label: 'العربية' },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.general.locale = v;
              })}
          />
        </div>

        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-title">{store.l('Color Mode', 'نمط الألوان')}</span>
            <span class="setting-desc">
              {store.l('Applies to Control Center and Desktop Box surfaces.', 'يُطبق على مركز التحكم وصناديق سطح المكتب.')}
            </span>
          </div>
          <SegmentedControl
            ariaLabel={store.l('Color mode', 'نمط الألوان')}
            value={cfg.appearance.theme_mode}
            options={[
              { value: 'system', label: store.l('System', 'النظام') },
              { value: 'dark', label: store.l('Dark', 'داكن') },
              { value: 'light', label: store.l('Light', 'فاتح') },
              { value: 'high_contrast', label: store.l('HC', 'تباين') },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.appearance.theme_mode = v as ThemeMode;
              })}
          />
        </div>

        <Toggle
          checked={cfg.appearance.frosted_glass_enabled}
          label={store.l('Frosted Glass Box Surfaces', 'أسطح زجاجية للصناديق')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.appearance.frosted_glass_enabled = v;
            })}
        />

        <Toggle
          checked={cfg.themes.personalization.start_menu_folder_morph ?? true}
          label={store.l('Start Menu Folder Morph', 'حركة مجلدات قائمة ابدأ')}
          description={store.l(
            'Smoothly animates Start Menu app folders opening and closing when a custom Start Menu preset is active.',
            'تفعيل حركة الفتح والإغلاق السلسة لمجلدات قائمة ابدأ عند استخدام نمط مخصص.',
          )}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.themes.personalization.start_menu_folder_morph = v;
            })}
        />
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Desktop Icon Deduplication', 'إزالة تكرار أيقونات سطح المكتب')}</p>
      <div class="sheet">
        <Toggle
          checked={cfg.general.hide_desktop_icons}
          label={store.l('Hide Boxed Icons from Native Desktop', 'إخفاء الأيقونات المصنفة من سطح المكتب الأصلي')}
          description={store.l(
            'Items moved into a Box appear only inside that Box. Reversible on exit or crash.',
            'العناصر المنقولة إلى صندوق تظهر داخله فقط، مع استعادة تلقائية عند الإغلاق أو التعطل.',
          )}
          onchange={toggleHideDesktopIcons}
        />

        <Toggle
          checked={cfg.general.unboxed_icons_stay_visible}
          label={store.l('Keep Unboxed Desktop Icons Interactive', 'إبقاء الأيقونات غير المصنفة ظاهرة وتفاعلية')}
          description={store.l(
            'Renders remaining unboxed items cleanly on your desktop with click, drag, and context menus.',
            'يعرض الأيقونات المتبقية خارج الصناديق بشكل تفاعلي كامل.',
          )}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.general.unboxed_icons_stay_visible = v;
            })}
        />
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Startup & Interaction', 'بدء التشغيل والتفاعل')}</p>
      <div class="sheet">
        <Toggle
          checked={cfg.general.autostart}
          label={store.l('Start Deskr Engine at Sign-In', 'تشغيل محرك Deskr عند تسجيل الدخول')}
          description={store.l(
            'Starts only the lightweight pure-Rust engine; Control Center opens on demand.',
            'يشغّل محرك Rust الخفيف فقط ويبقى مركز التحكم عند الطلب.',
          )}
          onchange={toggleAutostart}
        />

        <Toggle
          checked={cfg.boxes.double_click_desktop_toggles}
          label={store.l('Double-Click Blank Desktop to Toggle Boxes', 'النقر المزدوج على سطح المكتب لإخفاء/إظهار الصناديق')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.boxes.double_click_desktop_toggles = v;
            })}
        />

        <Toggle
          checked={cfg.boxes.cursor_away_fade_enabled}
          label={store.l('Fade Boxes When Cursor Moves Away', 'تخفيت الصناديق عند ابتعاد المؤشر')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.boxes.cursor_away_fade_enabled = v;
            })}
        />

        <Toggle
          checked={cfg.general.check_for_updates}
          label={store.l('Opt-In Signed Update Checks', 'التحقق الاختياري من التحديثات الموقّعة')}
          description={store.l(
            'Off by default for strict zero-background-network privacy.',
            'معطّل افتراضياً لضمان عدم وجود أي اتصال شبكي بالخلفية.',
          )}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.general.check_for_updates = v;
            })}
        />
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Global Shortcuts', 'الاختصارات العامة')}</p>
      <div class="sheet">
        <div class="setting-row">
          <span class="setting-title">{store.l('Toggle Boxes', 'إظهار/إخفاء الصناديق')}</span>
          <input
            class="field-input mono shortcut-in"
            type="text"
            value={cfg.hotkeys.toggle_boxes}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.toggle_boxes = v));
            }}
          />
        </div>
        <div class="setting-row">
          <span class="setting-title">{store.l('Open Control Center', 'فتح مركز التحكم')}</span>
          <input
            class="field-input mono shortcut-in"
            type="text"
            value={cfg.hotkeys.open_control_center}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.open_control_center = v));
            }}
          />
        </div>
        <div class="setting-row">
          <span class="setting-title">{store.l('Quick Filter Focus', 'تركيز البحث السريع')}</span>
          <input
            class="field-input mono shortcut-in"
            type="text"
            value={cfg.hotkeys.quick_filter_focus}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.quick_filter_focus = v));
            }}
          />
        </div>
        <div class="setting-row">
          <span class="setting-title">{store.l('Quick Create Box', 'إنشاء صندوق سريع')}</span>
          <input
            class="field-input mono shortcut-in"
            type="text"
            value={cfg.hotkeys.quick_create_box}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.quick_create_box = v));
            }}
          />
        </div>
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Recovery', 'الاستعادة')}</p>
      <div class="sheet">
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-title">{store.l('Restore Windows Defaults', 'استعادة إعدادات ويندوز الافتراضية')}</span>
            <span class="setting-desc">
              {store.l(
                'Replays the OS state journal to restore desktop icons, cursors, wallpaper, and personalization.',
                'يعيد تنفيذ سجل النظام لاستعادة أيقونات سطح المكتب والمؤشرات والخلفية والتخصيص.',
              )}
            </span>
          </div>
          <button
            type="button"
            class="btn btn-danger btn-sm"
            disabled={!store.connected}
            onclick={() => (confirmRestoreOpen = true)}
          >
            <RotateCcw size={13} strokeWidth={1.6} />
            <span>{store.l('Restore Defaults', 'استعادة الافتراضي')}</span>
          </button>
        </div>
      </div>
    </section>
    </div>
  </div>
{/if}

<ConfirmModal
  open={confirmRestoreOpen}
  danger={true}
  title={store.l('Restore Windows Defaults', 'استعادة إعدادات ويندوز الافتراضية')}
  body={store.l(
    'This immediately restores native Windows desktop icons, default cursors, and journaled OS settings. Your files and snapshots remain untouched.',
    'سيتم فوراً استعادة أيقونات سطح المكتب الأصلية والمؤشرات الافتراضية وإعدادات النظام. ستبقى ملفاتك ولقطاتك محفوظة.',
  )}
  confirmLabel={store.l('Restore Defaults', 'استعادة الافتراضي')}
  cancelLabel={store.l('Cancel', 'إلغاء')}
  onconfirm={confirmRestoreDefaults}
  oncancel={() => (confirmRestoreOpen = false)}
/>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .settings-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 18px;
    align-items: start;
  }

  @media (max-width: 1180px) {
    .settings-grid {
      grid-template-columns: 1fr;
    }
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

  .shortcut-in {
    width: 190px;
    text-align: center;
    height: 38px;
  }
</style>
