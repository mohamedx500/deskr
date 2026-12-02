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
        store.l('Initial setup applied', 'تم تطبيق الإعداد الأولي بنجاح'),
      );
    } else {
      await store.updateConfig(
        (c) => {
          c.general.first_run_completed = true;
          c.general.locale = locale;
          c.appearance.theme_mode = themeMode;
        },
        store.l('Preferences saved to config.toml', 'تم حفظ التفضيلات في config.toml'),
      );
    }
    store.wizardDismissed = true;
  }
</script>

{#if store.showWizard}
  <div class="wizard-overlay" role="dialog" aria-modal="true" aria-label="Deskr Setup">
    <div class="wizard-card">
      <div class="wizard-head">
        <div>
          <span class="badge mono"><bdi>{step} / 3</bdi></span>
          <h2>{store.l('Welcome to Deskr', 'مرحباً بك في Deskr')}</h2>
        </div>
        <button type="button" class="btn btn-sm" onclick={() => (store.wizardDismissed = true)}>
          {store.l('Skip', 'تخطي')}
        </button>
      </div>

      {#if step === 1}
        <p class="wiz-copy">
          {store.l(
            'Choose your preferred language and color mode. Everything can be changed later.',
            'اختر اللغة والمظهر المفضلين. يمكنك تعديل جميع الخيارات لاحقاً.',
          )}
        </p>
        <div class="wiz-fields">
          <div class="field-label">
            <span>{store.l('Language', 'اللغة')}</span>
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
          <div class="field-label">
            <span>{store.l('Appearance', 'المظهر')}</span>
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
            'Select how Deskr should initialize your desktop boxes. Your files are never deleted or relocated on disk.',
            'اختر كيفية تنظيم صناديق سطح المكتب. لا تُحذف ملفاتك أو تُنقل أبداً على القرص.',
          )}
        </p>
        <div class="preset-grid">
          <button
            type="button"
            class="preset-card"
            class:active={autoOrganize}
            onclick={() => (autoOrganize = true)}
          >
            <strong>{store.l('Auto-Organize Preset', 'تنظيم تلقائي ذكي')}</strong>
            <span>
              {store.l(
                'Creates clean Media and Inbox boxes with deduplicated desktop icons.',
                'ينشئ صناديق وسائط وصندوق وارد مع إخفاء التكرار عن سطح المكتب.',
              )}
            </span>
          </button>
          <button
            type="button"
            class="preset-card"
            class:active={!autoOrganize}
            onclick={() => (autoOrganize = false)}
          >
            <strong>{store.l('Minimal Starter Box', 'صندوق بداية مبسط')}</strong>
            <span>
              {store.l(
                'Starts with a single empty box so you can organize manually.',
                'يبدأ بصندوق فارغ واحد لتنظيم سطح مكتبك يدوياً.',
              )}
            </span>
          </button>
        </div>
      {:else}
        <p class="wiz-copy">
          {store.l(
            'Deskr Engine runs in pure Rust with crash-proof OS state recovery. Closing this Control Center releases its memory immediately.',
            'يعمل محرك Deskr بلغة Rust الخالصة مع استعادة آمنة لحالة النظام، وإغلاق هذه النافذة يحرر ذاكرتها فوراً.',
          )}
        </p>
      {/if}

      <div class="wizard-foot">
        {#if step > 1}
          <button type="button" class="btn" onclick={() => (step -= 1)}>
            {store.l('Back', 'السابق')}
          </button>
        {:else}
          <span></span>
        {/if}

        {#if step < 3}
          <button type="button" class="btn btn-primary" onclick={() => (step += 1)}>
            {store.l('Continue', 'متابعة')}
          </button>
        {:else}
          <button type="button" class="btn btn-primary" onclick={finishWizard}>
            {store.l('Finish Setup', 'إنهاء الإعداد')}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .wizard-overlay {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: rgba(11, 13, 17, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
  }

  .wizard-card {
    width: 100%;
    max-width: 480px;
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .wizard-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .wizard-head h2 {
    margin: 6px 0 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }

  .wiz-copy {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .wiz-fields {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .preset-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-3);
  }

  .preset-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-align: start;
    padding: var(--space-3);
    border-radius: var(--radius-card);
    background: var(--surface-1);
    border: 1px solid var(--border-hairline);
  }

  .preset-card.active {
    background: var(--accent-subtle);
    border-color: var(--accent-interactive);
  }

  .preset-card strong {
    font-size: var(--text-sm);
  }

  .preset-card span {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .wizard-foot {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
  }
</style>
