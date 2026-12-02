<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Languages from '@lucide/svelte/icons/languages';
  import Play from '@lucide/svelte/icons/play';
  import Search from '@lucide/svelte/icons/search';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import { tick } from 'svelte';
  import { store } from '../../lib/store.svelte';
  import type { NavTabId } from '../../lib/types';

  interface CommandItem {
    id: string;
    title: string;
    subtitle: string;
    kind: 'action' | 'nav' | 'asset';
    run: () => void;
  }

  let inputEl = $state<HTMLInputElement | null>(null);
  let activeIdx = $state(0);

  let items = $derived.by((): CommandItem[] => {
    const q = store.searchQuery.trim().toLowerCase();
    const out: CommandItem[] = [];

    if (!q) {
      if (!store.connected) {
        out.push({
          id: 'act:start',
          title: store.l('Start Deskr Engine', 'تشغيل محرك Deskr'),
          subtitle: store.l('Launch pure-Rust desktop host', 'تشغيل محرك سطح المكتب'),
          kind: 'action',
          run: () => {
            store.closeCommandPalette();
            void store.startEngine();
          },
        });
      }
      const navs: Array<{ id: NavTabId; en: string; ar: string }> = [
        { id: 'boxes', en: 'Desktop Boxes', ar: 'صناديق سطح المكتب' },
        { id: 'wallpapers', en: 'Wallpapers', ar: 'الخلفيات' },
        { id: 'cursors', en: 'Cursors', ar: 'المؤشرات' },
        { id: 'themes', en: 'Themes', ar: 'السمات' },
        { id: 'widgets', en: 'Widgets', ar: 'الأدوات المصغرة' },
        { id: 'snapshots', en: 'Snapshots', ar: 'اللقطات' },
        { id: 'settings', en: 'Settings', ar: 'الإعدادات' },
        { id: 'diagnostics', en: 'Diagnostics', ar: 'التشخيص' },
      ];
      for (const n of navs) {
        out.push({
          id: `nav:${n.id}`,
          title: store.l(n.en, n.ar),
          subtitle: store.l('Jump to section', 'الانتقال إلى القسم'),
          kind: 'nav',
          run: () => store.selectTab(n.id),
        });
      }
      out.push({
        id: 'act:theme',
        title: store.l('Switch Color Theme', 'تبديل مظهر الألوان'),
        subtitle: store.resolvedTheme,
        kind: 'action',
        run: () => {
          store.closeCommandPalette();
          void store.cycleThemeMode();
        },
      });
      out.push({
        id: 'act:lang',
        title: store.l('Switch to Arabic (RTL)', 'التبديل إلى الإنجليزية'),
        subtitle: store.locale === 'ar' ? 'English' : 'العربية',
        kind: 'action',
        run: () => {
          store.closeCommandPalette();
          void store.toggleLocale();
        },
      });
      return out;
    }

    for (const h of store.searchHits) {
      out.push({
        id: h.id,
        title: h.title,
        subtitle: h.subtitle,
        kind: h.kind === 'section' ? 'nav' : 'asset',
        run: () => store.selectTab(h.tab, h.boxId),
      });
    }
    return out;
  });

  $effect(() => {
    if (store.commandPaletteOpen) {
      activeIdx = 0;
      void tick().then(() => {
        inputEl?.focus();
        inputEl?.select();
      });
    }
  });

  $effect(() => {
    void items.length;
    if (activeIdx >= items.length) {
      activeIdx = Math.max(0, items.length - 1);
    }
  });

  function onInputKeyDown(ev: KeyboardEvent) {
    if (ev.key === 'Escape') {
      ev.preventDefault();
      store.closeCommandPalette();
    } else if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      if (items.length > 0) activeIdx = (activeIdx + 1) % items.length;
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      if (items.length > 0) activeIdx = (activeIdx - 1 + items.length) % items.length;
    } else if (ev.key === 'Enter' && items[activeIdx]) {
      ev.preventDefault();
      items[activeIdx].run();
    }
  }
</script>

{#if store.commandPaletteOpen}
  <div class="cmd-layer" role="dialog" aria-modal="true" aria-label="Command palette">
    <button
      type="button"
      class="cmd-backdrop"
      aria-label="Close command palette"
      onclick={() => store.closeCommandPalette()}
    ></button>

    <div class="cmd-sheet">
      <div class="cmd-input-row">
        <Search size={16} strokeWidth={1.6} class="cmd-icon" />
        <input
          bind:this={inputEl}
          type="text"
          value={store.searchQuery}
          oninput={(e) => (store.searchQuery = (e.currentTarget as HTMLInputElement).value)}
          onkeydown={onInputKeyDown}
          placeholder={store.l(
            'Jump to sections, wallpapers, cursors, themes, or actions...',
            'ابحث عن الأقسام أو الخلفيات أو المؤشرات أو الإجراءات...',
          )}
        />
        <kbd class="kbd">Esc</kbd>
      </div>

      <div class="cmd-results scroll-y">
        {#if items.length === 0}
          <div class="cmd-empty">
            {store.t('center', 'search_no_matches', store.l('No matching results', 'لا توجد نتائج مطابقة'))}
          </div>
        {:else}
          {#each items as item, idx (item.id)}
            <button
              type="button"
              class="cmd-item"
              class:active={idx === activeIdx}
              onmouseenter={() => (activeIdx = idx)}
              onclick={item.run}
            >
              <div class="cmd-item-copy">
                <span class="cmd-item-title">{item.title}</span>
                <span class="cmd-item-sub"><bdi>{item.subtitle}</bdi></span>
              </div>
              <span class="cmd-item-end">
                {#if item.id === 'act:start'}
                  <Play size={13} strokeWidth={1.6} />
                {:else if item.id === 'act:theme'}
                  <SunMoon size={13} strokeWidth={1.6} />
                {:else if item.id === 'act:lang'}
                  <Languages size={13} strokeWidth={1.6} />
                {:else}
                  <ArrowRight size={13} strokeWidth={1.6} class="icon-dir" />
                {/if}
              </span>
            </button>
          {/each}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  @keyframes cmdBackdrop {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes cmdPop {
    from {
      opacity: 0;
      transform: translateY(-10px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .cmd-layer {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: min(14vh, 110px);
    padding-inline: var(--space-4);
  }

  .cmd-backdrop {
    position: absolute;
    inset: 0;
    background: var(--surface-scrim);
    animation: cmdBackdrop var(--dur-fast) ease both;
    cursor: default;
  }

  .cmd-sheet {
    position: relative;
    z-index: 1;
    width: min(560px, 100%);
    max-height: 440px;
    background: var(--surface-elevated);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-popover);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    animation: cmdPop var(--dur-fast) var(--ease-spring) both;
  }

  .cmd-input-row {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 50px;
    padding-inline: 16px;
    border-bottom: 1px solid var(--hairline);
    color: var(--text-muted);
  }

  .cmd-input-row input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: var(--text-md);
  }

  .cmd-input-row input::placeholder {
    color: var(--text-muted);
  }

  .cmd-results {
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 360px;
  }

  .cmd-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 9px 12px;
    border-radius: var(--radius-sm);
    text-align: start;
    transition:
      background var(--dur-instant) var(--ease-press),
      transform var(--dur-instant) var(--ease-press);
  }

  .cmd-item.active {
    background: var(--surface-hover);
  }

  .cmd-item:active {
    transform: scale(0.985);
  }

  .cmd-item-copy {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .cmd-item-title {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
  }

  .cmd-item-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cmd-item-end {
    color: var(--text-muted);
    display: inline-flex;
  }

  .cmd-item.active .cmd-item-end {
    color: var(--text-primary);
  }

  .cmd-empty {
    padding: 28px 16px;
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
</style>
