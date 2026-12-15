<script lang="ts">
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import UpdateStatusPanel from '../components/UpdateStatusPanel.svelte';
  import ConfirmModal from '../components/ui/ConfirmModal.svelte';
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import Toggle from '../components/ui/Toggle.svelte';
  import { store } from '../lib/store.svelte';
  import type { ThemeMode } from '../lib/types';

  let confirmRestoreOpen = $state(false);
  let cfg = $derived(store.data?.config ?? null);
  let autostartStatus = $derived(store.data?.autostart_status ?? null);
  let isStorePackaged = $derived(store.data?.os_compat?.is_store_packaged ?? false);

  async function toggleAutostart(enabled: boolean) {
    await store.setAutostart(enabled);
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
          checked={autostartStatus?.enabled ?? cfg.general.autostart}
          disabled={Boolean(autostartStatus?.disabled_by_policy)}
          label={store.l('Start Deskr Engine at Sign-In', 'تشغيل محرك Deskr عند تسجيل الدخول')}
          description={
            autostartStatus?.disabled_by_policy
              ? store.l(
                  'Managed by Windows Group Policy. Synced automatically with Task Manager -> Startup apps.',
                  'تتحكم فيه سياسة النظام. متزامن تلقائياً مع مدير المهام -> تطبيقات بدء التشغيل.',
                )
              : autostartStatus?.disabled_by_user
                ? store.l(
                    'Currently disabled in Windows Task Manager -> Startup apps. Toggle ON (or open Windows Startup Settings) to re-enable.',
                    'معطّل حالياً من مدير مهام ويندوز -> تطبيقات بدء التشغيل. قم بالتفعيل لإعادة تشغيله.',
                  )
                : store.l(
                    'Starts only the lightweight pure-Rust engine; stays in sync with Windows Task Manager -> Startup apps.',
                    'يشغّل محرك Rust الخفيف فقط ويبقى متزامناً مع مدير مهام ويندوز -> تطبيقات بدء التشغيل.',
                  )
          }
          onchange={toggleAutostart}
        />

        {#if autostartStatus?.disabled_by_user}
          <div class="setting-row startup-sync-row">
            <span class="setting-desc">
              {store.l(
                'Need to manage startup in Windows?',
                'تريد إدارة بدء التشغيل من إعدادات ويندوز؟',
              )}
            </span>
            <button type="button" class="btn btn-sm" onclick={() => store.openStartupSettings()}>
              {store.l('Open Windows Startup Apps', 'فتح تطبيقات بدء التشغيل')}
            </button>
          </div>
        {/if}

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
      </div>
    </section>

    <section>
      <p class="group-label">{store.l('Updates', 'التحديثات')}</p>
      <div class="sheet">
        {#if isStorePackaged}
          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-title">{store.l('Application Updates', 'تحديثات التطبيق')}</span>
              <span class="setting-desc">
                {store.t(
                  'center',
                  'updates_managed_by_store',
                  store.l(
                    'Managed by Microsoft Store',
                    'تتم إدارة التحديثات عبر متجر مايكروسوفت',
                  ),
                )}
              </span>
            </div>
            <button
              type="button"
              class="btn btn-sm check-updates-btn"
              onclick={() => store.openMicrosoftStore()}
            >
              <span>
                {store.t(
                  'center',
                  'updates_open_store',
                  store.l('Open in Microsoft Store', 'فتح في متجر مايكروسوفت'),
                )}
              </span>
            </button>
          </div>
        {:else}
          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-title">
                {store.l('Deskr', 'Deskr')} <span class="mono ver-tag">v1.0.3</span>
              </span>
              <span class="setting-desc">
                {store.l(
                  'Check GitHub Releases for new versions and SHA-256 verified in-app updates.',
                  'التحقق من إصدارات GitHub بحثاً عن تحديثات جديدة متحقق منها بـ SHA-256.',
                )}
              </span>
            </div>
            <button
              type="button"
              class="btn btn-sm check-updates-btn"
              disabled={store.checkingUpdates || store.updating}
              onclick={() => store.runUpdateCheck()}
            >
              <span class="refresh-icon" class:spinning={store.checkingUpdates} aria-hidden="true">
                <RefreshCw size={13.5} strokeWidth={1.7} />
              </span>
              <span>
                {store.checkingUpdates
                  ? store.t('center', 'updates_checking', store.l('Checking for updates...', 'جاري التحقق من التحديثات...'))
                  : store.l('Check for Updates', 'التحقق من التحديثات')}
              </span>
            </button>
          </div>

          <UpdateStatusPanel compact={true} />

          <Toggle
            checked={cfg.general.check_for_updates}
            label={store.l('Automatic Signed Update Checks', 'التحقق التلقائي من التحديثات الموقّعة')}
            description={store.l(
              'Checks cryptographically signed GitHub Releases for standalone installs (disabled automatically in Microsoft Store builds).',
              'يتحقق من إصدارات GitHub الموقّعة رقمياً للتثبيت المستقل (يُعطّل تلقائياً في نسخة متجر مايكروسوفت).',
            )}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.general.check_for_updates = v;
              })}
          />
        {/if}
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

  .ver-tag {
    font-size: var(--text-xs);
    color: var(--text-muted);
    margin-inline-start: 4px;
  }

  .check-updates-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .refresh-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    flex-shrink: 0;
    line-height: 0;
    transform-origin: center;
  }

  .refresh-icon.spinning {
    animation: settings-spin 900ms linear infinite;
  }

  @keyframes settings-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
