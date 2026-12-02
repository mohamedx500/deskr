<script lang="ts">
  import Keyboard from '@lucide/svelte/icons/keyboard';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import ShieldAlert from '@lucide/svelte/icons/shield-alert';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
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
        store.l('Windows defaults restored from OS journal', 'تمت استعادة إعدادات ويندوز الافتراضية'),
      );
    } else {
      store.notify(store.l('Start Deskr Engine to replay the OS state journal', 'شغّل المحرك لاستعادة سجل نظام التشغيل'));
    }
  }
</script>

{#if cfg}
  <div class="view-stack">
    <section class="panel">
      <div class="panel-head">
        <h2>
          <SlidersHorizontal size={15} strokeWidth={1.5} />
          <span>{store.l('Language, Appearance & Startup', 'اللغة والمظهر وبدء التشغيل')}</span>
        </h2>
      </div>

      <div class="setting-controls">
        <div class="field-row">
          <div class="row-copy">
            <span>{store.l('Interface Language', 'لغة الواجهة')}</span>
            <span class="muted">
              {store.l('Live Arabic RTL / English LTR mirroring without restart.', 'تبديل فوري بين العربية RTL والإنجليزية دون إعادة تشغيل.')}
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

        <div class="field-row">
          <div class="row-copy">
            <span>{store.l('Theme Mode', 'نمط المظهر')}</span>
            <span class="muted">
              {store.l('Applies to Control Center and Desktop Box surfaces.', 'يُطبق على مركز التحكم وصناديق سطح المكتب.')}
            </span>
          </div>
          <SegmentedControl
            ariaLabel={store.l('Theme mode', 'نمط المظهر')}
            value={cfg.appearance.theme_mode}
            options={[
              { value: 'system', label: store.l('System', 'النظام') },
              { value: 'dark', label: store.l('Dark', 'داكن') },
              { value: 'light', label: store.l('Light', 'فاتح') },
              { value: 'high_contrast', label: store.l('High Contrast', 'تباين عالٍ') },
            ]}
            onchange={(v) =>
              store.updateConfig((c) => {
                c.appearance.theme_mode = v as ThemeMode;
              })}
          />
        </div>

        <div class="divider"></div>

        <Toggle
          checked={cfg.general.autostart}
          label={store.l('Launch Deskr Engine on Windows Sign-In', 'تشغيل محرك Deskr عند تسجيل الدخول')}
          description={store.l(
            'Runs only the pure-Rust background engine; Control Center remains ephemeral.',
            'يشغّل محرك Rust الخالص فقط؛ ويبقى مركز التحكم عند الطلب.',
          )}
          onchange={toggleAutostart}
        />

        <Toggle
          checked={cfg.appearance.frosted_glass_enabled}
          label={store.l('Frosted Glass Box Surfaces', 'أسطح زجاجية للصناديق')}
          onchange={(v) =>
            store.updateConfig((c) => {
              c.appearance.frosted_glass_enabled = v;
            })}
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
      </div>
    </section>

    <section class="panel">
      <div class="panel-head">
        <h2>{store.l('Desktop Icon Deduplication & Safety', 'إخفاء الأيقونات المكررة وسلامة سطح المكتب')}</h2>
        <span class="badge badge-positive">{store.l('Zero-Injection Journal v2', 'سجل آمن v2')}</span>
      </div>

      <Toggle
        checked={cfg.general.hide_desktop_icons}
        label={store.l('Hide Native Windows Desktop Icons (Deduplicate Boxed Items)', 'إخفاء أيقونات ويندوز الأصلية لمنع التكرار')}
        description={store.l(
          'Uses reversible ShowWindowAsync with automatic crash recovery by --guard. Never deletes or moves user files.',
          'يستخدم إخفاءً قابلاً للاستعادة الفورية مع حماية --guard دون حذف أو نقل ملفاتك.',
        )}
        onchange={toggleHideDesktopIcons}
      />

      <Toggle
        checked={cfg.general.unboxed_icons_stay_visible}
        label={store.l('Render Interactive Unboxed Desktop Overlay', 'عرض الأيقونات غير المصنفة في طبقة تفاعلية')}
        description={store.l(
          'Keeps unboxed desktop items clickable and visible while boxed items stay exclusively inside Boxes.',
          'يحافظ على ظهور وتفاعل الأيقونات خارج الصناديق بينما تبقى العناصر المصنفة داخل الصناديق فقط.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.general.unboxed_icons_stay_visible = v;
          })}
      />

      <Toggle
        checked={cfg.general.check_for_updates}
        label={store.l('Allow Opt-In Signed Update Checks', 'السماح بالتحقق الاختياري من التحديثات الموقّعة')}
        description={store.l(
          'Disabled by default for strict zero-background-network privacy.',
          'معطّل افتراضياً لضمان عدم إجراء أي اتصال شبكي في الخلفية.',
        )}
        onchange={(v) =>
          store.updateConfig((c) => {
            c.general.check_for_updates = v;
          })}
      />
    </section>

    <section class="panel">
      <div class="panel-head">
        <h2>
          <Keyboard size={15} strokeWidth={1.5} />
          <span>{store.l('Global Hotkeys', 'الاختصارات العامة')}</span>
        </h2>
      </div>

      <div class="hotkey-grid">
        <label class="field-label">
          <span>{store.l('Toggle Boxes', 'إظهار/إخفاء الصناديق')}</span>
          <input
            class="field-input mono"
            type="text"
            value={cfg.hotkeys.toggle_boxes}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.toggle_boxes = v));
            }}
          />
        </label>
        <label class="field-label">
          <span>{store.l('Open Control Center', 'فتح مركز التحكم')}</span>
          <input
            class="field-input mono"
            type="text"
            value={cfg.hotkeys.open_control_center}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.open_control_center = v));
            }}
          />
        </label>
        <label class="field-label">
          <span>{store.l('Quick Filter Focus', 'تركيز البحث السريع')}</span>
          <input
            class="field-input mono"
            type="text"
            value={cfg.hotkeys.quick_filter_focus}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.quick_filter_focus = v));
            }}
          />
        </label>
        <label class="field-label">
          <span>{store.l('Quick Create Box', 'إنشاء صندوق سريع')}</span>
          <input
            class="field-input mono"
            type="text"
            value={cfg.hotkeys.quick_create_box}
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (v) void store.updateConfig((c) => (c.hotkeys.quick_create_box = v));
            }}
          />
        </label>
      </div>
    </section>

    <section class="panel danger-panel">
      <div class="panel-head">
        <h2>
          <ShieldAlert size={15} strokeWidth={1.5} />
          <span>{store.l('Restore Windows Defaults', 'استعادة إعدادات ويندوز الافتراضية')}</span>
        </h2>
        <button
          type="button"
          class="btn btn-danger"
          disabled={!store.connected}
          onclick={() => (confirmRestoreOpen = true)}
        >
          <RotateCcw size={14} strokeWidth={1.5} />
          <span>{store.l('Restore All Defaults', 'استعادة كافة الافتراضيات')}</span>
        </button>
      </div>
      <p class="muted danger-copy">
        {store.l(
          'Replays the OS state journal to restore native desktop icon visibility, Windows cursor scheme, wallpaper, and personalization settings.',
          'يعيد تنفيذ سجل النظام لاستعادة إظهار أيقونات سطح المكتب، ومؤشرات ويندوز، والخلفية، وإعدادات التخصيص.',
        )}
      </p>
    </section>
  </div>
{/if}

<ConfirmModal
  open={confirmRestoreOpen}
  danger={true}
  title={store.l('Restore Windows Defaults', 'استعادة إعدادات ويندوز الافتراضية')}
  body={store.l(
    'This immediately restores native Windows desktop icons, default cursors, and journaled OS settings. Your files and Deskr snapshots remain intact.',
    'سيتم فوراً استعادة أيقونات سطح المكتب الأصلية والمؤشرات الافتراضية وإعدادات النظام المسجلة. ستبقى ملفاتك ولقطاتك محفوظة.',
  )}
  confirmLabel={store.l('Restore Defaults', 'استعادة الافتراضيات')}
  cancelLabel={store.l('Cancel', 'إلغاء')}
  onconfirm={confirmRestoreDefaults}
  oncancel={() => (confirmRestoreOpen = false)}
/>

<style>
  .view-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .setting-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .row-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--text-base);
    font-weight: 500;
  }

  .row-copy .muted {
    font-size: var(--text-xs);
    font-weight: 400;
  }

  .hotkey-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-3);
  }

  .danger-panel {
    border-color: var(--status-danger-bg);
  }

  .danger-copy {
    margin: 0;
    font-size: var(--text-xs);
  }
</style>
