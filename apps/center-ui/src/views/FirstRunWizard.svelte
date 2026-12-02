<script lang="ts">
  import SegmentedControl from '../components/ui/SegmentedControl.svelte';
  import { store } from '../lib/store.svelte';
  import type { ThemeMode } from '../lib/types';

  let step = $state(1);
  let locale = $state<'en' | 'ar'>('en');
  let themeMode = $state<ThemeMode>('dark');
  let autoOrganize = $state(true);

  $effect(() => {
    if (store.data) {
      locale = store.data.config.general.locale === 'ar' ? 'ar' : 'en';
      themeMode = store.data.config.appearance.theme_mode;
    }
  });

  async function finishWizard() {
    if (store.connected) {
      await store.runIpc(
        {
          ApplyFirstRunPreset: {
            auto_organize: autoOrganize,
            theme_mode: themeMode,
            locale,
          },
        },
        store.l('Workspace ready', 'مساحة العمل جاهزة'),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.general.first_run_completed = true;
          c.general.locale = locale;
          c.appearance.theme_mode = themeMode;
        },
        store.l('Preferences saved', 'تم حفظ التفضيلات'),
      );
    }
    store.wizardDismissed = true;
  }
</script>

{#if store.showWizard}
  <div class="wiz-layer" role="dialog" aria-modal="true" aria-label="Deskr Setup">
    <div class="wiz-sheet">
      <div class="wiz-head">
        <div>
          <span class="tag mono"><bdi>{step} / 3</bdi></span>
          <h2>{store.l('Welcome to Deskr', 'مرحباً بك في Deskr')}</h2>
        </div>
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => (store.wizardDismissed = true)}>
          {store.l('Skip', 'تخطي')}
        </button>
      </div>

      {#if step === 1}
        <p class="wiz-copy">
          {store.l(
            'Choose your interface language and appearance.',
            'اختر لغة الواجهة ونمط الألوان المفضل.',
          )}
        </p>
        <div class="sheet">
          <div class="setting-row">
            <span class="setting-title">{store.l('Language', 'اللغة')}</span>
            <SegmentedControl
              ariaLabel="Language"
              value={locale}
              options={[
                { value: 'en', label: 'English' },
                { value: 'ar', label: 'العربية' },
              ]}
              onchange={(v) => (locale = v as 'en' | 'ar')}
            />
          </div>
          <div class="setting-row">
            <span class="setting-title">{store.l('Appearance', 'المظهر')}</span>
            <SegmentedControl
              ariaLabel="Theme"
              value={themeMode}
              options={[
                { value: 'dark', label: store.l('Dark', 'داكن') },
                { value: 'light', label: store.l('Light', 'فاتح') },
                { value: 'system', label: store.l('System', 'النظام') },
              ]}
              onchange={(v) => (themeMode = v as ThemeMode)}
            />
          </div>
        </div>
      {:else if step === 2}
        <p class="wiz-copy">
          {store.l(
            'Pick how Deskr should initialize your desktop boxes. Your files on disk are never moved or deleted.',
            'اختر طريقة تهيئة صناديق سطح المكتب. لا تُنقل ملفاتك أو تُحذف أبداً.',
          )}
        </p>
        <div class="preset-grid">
          <button
            type="button"
            class="preset"
            class:active={autoOrganize}
            onclick={() => (autoOrganize = true)}
          >
            <strong>{store.l('Auto-Organize', 'تنظيم تلقائي')}</strong>
            <span>{store.l('Creates Media & Inbox boxes with icon deduplication.', 'ينشئ صناديق الوسائط والوارد مع منع تكرار الأيقونات.')}</span>
          </button>
          <button
            type="button"
            class="preset"
            class:active={!autoOrganize}
            onclick={() => (autoOrganize = false)}
          >
            <strong>{store.l('Minimal Starter', 'بداية مبسطة')}</strong>
            <span>{store.l('Starts with one clean box for manual organization.', 'يبدأ بصندوق واحد لتنظيم سطح مكتبك يدوياً.')}</span>
          </button>
        </div>
      {:else}
        <p class="wiz-copy">
          {store.l(
            'Deskr Engine runs in pure Rust with crash-proof OS state recovery. Closing Control Center releases its memory immediately.',
            'يعمل المحرك بلغة Rust الخالصة مع استعادة آمنة، وإغلاق مركز التحكم يحرر ذاكرته فوراً.',
          )}
        </p>
      {/if}

      <div class="wiz-foot">
        {#if step > 1}
          <button type="button" class="btn btn-ghost" onclick={() => (step -= 1)}>
            {store.l('Back', 'السابق')}
          </button>
        {:else}
          <span></span>
        {/if}

        {#if step < 3}
          <button type="button" class="btn btn-cta" onclick={() => (step += 1)}>
            {store.l('Continue', 'متابعة')}
          </button>
        {:else}
          <button type="button" class="btn btn-cta" onclick={finishWizard}>
            {store.l('Get Started', 'ابدأ الآن')}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .wiz-layer {
    position: fixed;
    inset: 0;
    z-index: 70;
    background: var(--surface-scrim);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
  }

  .wiz-sheet {
    width: min(460px, 100%);
    background: var(--bg-canvas);
    border-radius: var(--radius-lg);
    padding: 24px;
    box-shadow: var(--shadow-popover);
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .wiz-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
  }

  .wiz-head h2 {
    margin: 8px 0 0;
    font-size: var(--text-lg);
    font-weight: 650;
  }

  .wiz-copy {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .preset-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .preset {
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-align: start;
    padding: 14px;
    border-radius: var(--radius-md);
    background: var(--surface-elevated);
    transition:
      background var(--dur-fast) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .preset:hover {
    background: var(--surface-interactive);
  }

  .preset:active {
    transform: scale(0.975);
  }

  .preset.active {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1.5px var(--accent-bright);
  }

  .preset strong {
    font-size: var(--text-sm);
  }

  .preset span {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .wiz-foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding-top: 4px;
  }
</style>
