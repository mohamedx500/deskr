<script module lang="ts">
  export type FluentIconId =
    | 'win11'
    | 'explorer'
    | 'browser'
    | 'store'
    | 'terminal'
    | 'settings'
    | 'mail'
    | 'photos'
    | 'calendar'
    | 'notes'
    | 'music'
    | 'code'
    | 'clock'
    | 'paint'
    | 'weather'
    | 'folder'
    | 'shield'
    | 'camera'
    | 'chat'
    | 'calc';

  export const TASKBAR_APP_ICONS: ReadonlyArray<{
    id: FluentIconId;
    state?: 'active' | 'running';
  }> = [
    { id: 'explorer', state: 'active' },
    { id: 'browser' },
    { id: 'store' },
    { id: 'terminal', state: 'running' },
    { id: 'settings' },
  ];

  export const START_PINNED_ICONS: readonly FluentIconId[] = [
    'browser',
    'explorer',
    'store',
    'mail',
    'photos',
    'settings',
    'terminal',
    'code',
    'music',
    'calendar',
    'notes',
    'weather',
    'folder',
    'paint',
    'clock',
    'chat',
    'shield',
    'calc',
  ];

  export const START_LIST_ICONS: readonly FluentIconId[] = [
    'calc',
    'calendar',
    'camera',
    'clock',
    'code',
    'explorer',
  ];

  export const START_REC_ICONS: readonly FluentIconId[] = [
    'notes',
    'photos',
    'code',
    'mail',
  ];
</script>

<script lang="ts">
  interface Props {
    name: FluentIconId;
    size?: number;
    ns?: string;
  }

  let { name, size = 14, ns = 'tb' }: Props = $props();
</script>

<svg
  class="fluent-mini-icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  aria-hidden="true"
  focusable="false"
>
  {#if name === 'win11'}
    <path d="M3.6 2H11.1V11.1H2V3.6C2 2.72 2.72 2 3.6 2Z" fill="url(#{ns}-win)" />
    <path d="M12.9 2H20.4C21.28 2 22 2.72 22 3.6V11.1H12.9V2Z" fill="url(#{ns}-win)" />
    <path d="M2 12.9H11.1V22H3.6C2.72 22 2 21.28 2 20.4V12.9Z" fill="url(#{ns}-win)" />
    <path d="M12.9 12.9H22V20.4C22 21.28 21.28 22 20.4 22H12.9V12.9Z" fill="url(#{ns}-win)" />
  {:else if name === 'explorer'}
    <path
      d="M2.5 5.8C2.5 4.53 3.53 3.5 4.8 3.5H9.4C10.1 3.5 10.76 3.83 11.18 4.38L12.3 5.8H19.2C20.47 5.8 21.5 6.83 21.5 8.1V17.6C21.5 18.87 20.47 19.9 19.2 19.9H4.8C3.53 19.9 2.5 18.87 2.5 17.6V5.8Z"
      fill="url(#{ns}-folder-back)"
    />
    <path
      d="M2.5 9.2C2.5 8.2 3.3 7.4 4.3 7.4H19.7C20.7 7.4 21.5 8.2 21.5 9.2V17.6C21.5 18.87 20.47 19.9 19.2 19.9H4.8C3.53 19.9 2.5 18.87 2.5 17.6V9.2Z"
      fill="url(#{ns}-folder-front)"
    />
    <rect x="4" y="8.4" width="16" height="1.15" rx="0.58" fill="#fff7d1" opacity="0.72" />
    <rect x="7.4" y="17.3" width="9.2" height="3.6" rx="1.25" fill="#0078d4" />
    <rect x="9.1" y="18.4" width="5.8" height="1.3" rx="0.65" fill="#7dd3fc" />
  {:else if name === 'browser'}
    <circle cx="12" cy="12" r="9.8" fill="url(#{ns}-edge-bot)" />
    <path
      d="M3.6 10.4C4.6 5.4 9.1 2 14.3 2.3C18.9 2.6 22.1 6.4 21.7 11C21.4 14 19.1 15.8 16.3 15.6C13.7 15.4 12.2 13.7 12.8 11.4C13.1 10 14.5 9.4 15.4 10C14.8 7.9 12.7 6.8 10.5 7.4C7.9 8.1 6.5 10.8 7.5 13.3C5.1 13.1 3.3 11.9 3.6 10.4Z"
      fill="url(#{ns}-edge-top)"
    />
    <path
      d="M6.4 15.8C8 19 11.7 20.7 15.4 20C17.4 19.6 19.1 18.6 20.1 17.2C17.8 18.2 14.9 18.2 12.4 17C10.4 16 9.4 14.2 9.7 12.2C7.8 12.5 6.2 14 6.4 15.8Z"
      fill="#38bdf8"
    />
  {:else if name === 'store'}
    <path
      d="M8.5 7.2V5.5C8.5 3.84 9.84 2.5 11.5 2.5H12.5C14.16 2.5 15.5 3.84 15.5 5.5V7.2"
      fill="none"
      stroke="#94a3b8"
      stroke-width="2"
      stroke-linecap="round"
    />
    <rect
      x="3"
      y="6.8"
      width="18"
      height="14.7"
      rx="3"
      fill="#f8fafc"
      stroke="#64748b"
      stroke-width="1.05"
    />
    <rect x="7.4" y="10.1" width="4.1" height="4.1" rx="0.7" fill="#f25022" />
    <rect x="12.5" y="10.1" width="4.1" height="4.1" rx="0.7" fill="#7fba00" />
    <rect x="7.4" y="15.2" width="4.1" height="4.1" rx="0.7" fill="#00a4ef" />
    <rect x="12.5" y="15.2" width="4.1" height="4.1" rx="0.7" fill="#ffb900" />
  {:else if name === 'terminal'}
    <rect
      x="2.2"
      y="3.5"
      width="19.6"
      height="17"
      rx="3.2"
      fill="url(#{ns}-term)"
      stroke="#64748b"
      stroke-width="1"
    />
    <path
      d="M2.7 6.7C2.7 5.2 3.9 4 5.4 4H18.6C20.1 4 21.3 5.2 21.3 6.7V8.2H2.7V6.7Z"
      fill="#475569"
    />
    <rect x="4.8" y="5.4" width="5.2" height="1.7" rx="0.85" fill="#94a3b8" />
    <path
      d="M6.2 11.3L10.4 14.3L6.2 17.3"
      fill="none"
      stroke="#38bdf8"
      stroke-width="2.2"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
    <line
      x1="12.5"
      y1="17.3"
      x2="17.8"
      y2="17.3"
      stroke="#f1f5f9"
      stroke-width="2.2"
      stroke-linecap="round"
    />
  {:else if name === 'settings'}
    <g fill="url(#{ns}-gear)">
      <rect x="9.9" y="2.2" width="4.2" height="19.6" rx="1.4" />
      <rect x="2.2" y="9.9" width="19.6" height="4.2" rx="1.4" />
      <rect x="9.9" y="2.2" width="4.2" height="19.6" rx="1.4" transform="rotate(45 12 12)" />
      <rect x="9.9" y="2.2" width="4.2" height="19.6" rx="1.4" transform="rotate(135 12 12)" />
      <circle cx="12" cy="12" r="7.4" />
    </g>
    <circle cx="12" cy="12" r="4.6" fill="#1e293b" />
    <circle cx="12" cy="12" r="3.1" fill="#38bdf8" />
    <circle cx="12" cy="12" r="1.35" fill="#0f172a" />
  {:else if name === 'mail'}
    <rect x="2.4" y="4.8" width="19.2" height="14.4" rx="2.8" fill="url(#{ns}-mail)" />
    <path d="M3.2 6.2L12 12.6L20.8 6.2" fill="none" stroke="#bae6fd" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
    <path d="M3.4 18.2L9.2 12.6M20.6 18.2L14.8 12.6" stroke="#7dd3fc" stroke-width="1.3" stroke-linecap="round" opacity="0.65" />
  {:else if name === 'photos'}
    <rect x="2.5" y="3.5" width="19" height="17" rx="3.2" fill="url(#{ns}-photos)" />
    <circle cx="16.4" cy="8.4" r="2.2" fill="#fde047" />
    <path d="M2.5 16.4L8.6 10.6L14.2 15.8L16.9 13.3L21.5 17.4V17.5C21.5 19.16 20.16 20.5 18.5 20.5H5.5C3.84 20.5 2.5 19.16 2.5 17.5V16.4Z" fill="#0f766e" />
    <path d="M2.5 17.2L8.6 11.6L13.6 16.5L16.9 14.1L21.5 18.2V17.5C21.5 19.16 20.16 20.5 18.5 20.5H5.5C3.84 20.5 2.5 19.16 2.5 17.5V17.2Z" fill="#34d399" opacity="0.78" />
  {:else if name === 'calendar'}
    <rect x="3" y="3.5" width="18" height="17.5" rx="3" fill="#f8fafc" stroke="#64748b" stroke-width="1" />
    <path d="M3.4 6.5C3.4 5.06 4.56 3.9 6 3.9H18C19.44 3.9 20.6 5.06 20.6 6.5V9.2H3.4V6.5Z" fill="#0284c7" />
    <rect x="6.5" y="11.6" width="2.8" height="2.4" rx="0.6" fill="#38bdf8" />
    <rect x="10.6" y="11.6" width="2.8" height="2.4" rx="0.6" fill="#94a3b8" />
    <rect x="14.7" y="11.6" width="2.8" height="2.4" rx="0.6" fill="#94a3b8" />
    <rect x="6.5" y="15.4" width="2.8" height="2.4" rx="0.6" fill="#94a3b8" />
    <rect x="10.6" y="15.4" width="2.8" height="2.4" rx="0.6" fill="#0284c7" />
    <rect x="14.7" y="15.4" width="2.8" height="2.4" rx="0.6" fill="#94a3b8" />
  {:else if name === 'notes'}
    <path d="M4 3.5H20C20.83 3.5 21.5 4.17 21.5 5V15.4L15.4 21.5H4C3.17 21.5 2.5 20.83 2.5 20V5C2.5 4.17 3.17 3.5 4 3.5Z" fill="url(#{ns}-notes)" />
    <path d="M15.4 21.5V16.8C15.4 16.03 16.03 15.4 16.8 15.4H21.5L15.4 21.5Z" fill="#fef08a" />
    <rect x="6" y="8" width="11" height="1.8" rx="0.9" fill="#92400e" opacity="0.55" />
    <rect x="6" y="11.8" width="8" height="1.8" rx="0.9" fill="#92400e" opacity="0.45" />
  {:else if name === 'music'}
    <rect x="2.5" y="2.5" width="19" height="19" rx="5.5" fill="url(#{ns}-music)" />
    <path d="M10.2 15.6V8.4L16.6 7.1V14.2" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
    <circle cx="8.6" cy="15.8" r="2.1" fill="#ffffff" />
    <circle cx="15" cy="14.4" r="2.1" fill="#ffffff" />
  {:else if name === 'code'}
    <rect x="2.5" y="2.5" width="19" height="19" rx="4.5" fill="url(#{ns}-code)" />
    <path d="M9.4 8.2L5.6 12L9.4 15.8" fill="none" stroke="#e0f2fe" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" />
    <path d="M14.6 8.2L18.4 12L14.6 15.8" fill="none" stroke="#7dd3fc" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" />
    <line x1="13" y1="7.4" x2="11" y2="16.6" stroke="#bae6fd" stroke-width="1.8" stroke-linecap="round" />
  {:else if name === 'clock'}
    <circle cx="12" cy="12" r="9.5" fill="#4f46e5" stroke="#a5b4fc" stroke-width="1.2" />
    <circle cx="12" cy="12" r="6.8" fill="#1e1b4b" />
    <path d="M12 7.8V12L15.2 13.9" fill="none" stroke="#f8fafc" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
    <circle cx="12" cy="12" r="1.2" fill="#38bdf8" />
  {:else if name === 'paint'}
    <path d="M12 2.5C6.75 2.5 2.5 6.6 2.5 11.7C2.5 16.8 6.6 21.1 11.8 21.1C13.4 21.1 14.5 19.9 14.5 18.6C14.5 17.8 14.1 17.2 14.1 16.6C14.1 15.7 14.8 15 15.7 15H17.6C19.8 15 21.5 13.3 21.5 11.1C21.5 6.3 17.2 2.5 12 2.5Z" fill="#f1f5f9" stroke="#64748b" stroke-width="1" />
    <circle cx="7.4" cy="10.4" r="1.75" fill="#f43f5e" />
    <circle cx="11.2" cy="7.2" r="1.75" fill="#facc15" />
    <circle cx="15.8" cy="8.2" r="1.75" fill="#38bdf8" />
    <circle cx="17.3" cy="11.9" r="1.55" fill="#a855f7" />
    <circle cx="8.2" cy="14.9" r="1.6" fill="#22c55e" />
  {:else if name === 'weather'}
    <circle cx="15.4" cy="8.8" r="4.4" fill="#fbbf24" />
    <path d="M7.2 19H17.1C19.25 19 21 17.3 21 15.2C21 13.25 19.52 11.65 17.6 11.43C16.95 8.88 14.64 7 11.9 7C8.7 7 6.1 9.55 6.02 12.73C4.3 13.14 3 14.68 3 16.5C3 17.88 4.88 19 7.2 19Z" fill="#f8fafc" stroke="#94a3b8" stroke-width="0.9" />
  {:else if name === 'folder'}
    <rect x="2.2" y="2.2" width="19.6" height="19.6" rx="4.6" fill="rgba(255,255,255,0.16)" stroke="rgba(255,255,255,0.34)" stroke-width="1.2" />
    <rect x="5.4" y="5.4" width="5.4" height="5.4" rx="1.4" fill="#38bdf8" />
    <rect x="13.2" y="5.4" width="5.4" height="5.4" rx="1.4" fill="#fbbf24" />
    <rect x="5.4" y="13.2" width="5.4" height="5.4" rx="1.4" fill="#34d399" />
    <rect x="13.2" y="13.2" width="5.4" height="5.4" rx="1.4" fill="#f472b6" />
  {:else if name === 'shield'}
    <path d="M12 2.4L4.2 5.6V11.6C4.2 16.4 7.5 20.3 12 21.8C16.5 20.3 19.8 16.4 19.8 11.6V5.6L12 2.4Z" fill="url(#{ns}-shield)" />
    <path d="M8.6 12.1L10.9 14.4L15.6 9.6" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" />
  {:else if name === 'camera'}
    <path d="M7.6 5.4H16.4L17.9 7.4H19.4C20.56 7.4 21.5 8.34 21.5 9.5V17.5C21.5 18.66 20.56 19.6 19.4 19.6H4.6C3.44 19.6 2.5 18.66 2.5 17.5V9.5C2.5 8.34 3.44 7.4 4.6 7.4H6.1L7.6 5.4Z" fill="#334155" stroke="#94a3b8" stroke-width="0.9" />
    <circle cx="12" cy="13.4" r="4.3" fill="#0284c7" />
    <circle cx="12" cy="13.4" r="2.6" fill="#38bdf8" />
    <circle cx="10.9" cy="12.2" r="0.9" fill="#f8fafc" />
  {:else if name === 'chat'}
    <path d="M4.8 4H19.2C20.47 4 21.5 5.03 21.5 6.3V14.7C21.5 15.97 20.47 17 19.2 17H9.6L5.2 20.6V17H4.8C3.53 17 2.5 15.97 2.5 14.7V6.3C2.5 5.03 3.53 4 4.8 4Z" fill="url(#{ns}-chat)" />
    <rect x="6.5" y="8.2" width="11" height="1.9" rx="0.95" fill="#f5f3ff" />
    <rect x="6.5" y="11.6" width="7.4" height="1.9" rx="0.95" fill="#ddd6fe" />
  {:else if name === 'calc'}
    <rect x="3.5" y="2.5" width="17" height="19" rx="3.2" fill="#0f766e" stroke="#5eead4" stroke-width="0.9" />
    <rect x="6" y="5.2" width="12" height="3.8" rx="1.2" fill="#ccfbf1" />
    <rect x="6.2" y="11.2" width="3.4" height="3" rx="0.8" fill="#f0fdfa" />
    <rect x="10.6" y="11.2" width="3.4" height="3" rx="0.8" fill="#f0fdfa" />
    <rect x="15" y="11.2" width="3" height="7.2" rx="0.8" fill="#2dd4bf" />
    <rect x="6.2" y="15.4" width="3.4" height="3" rx="0.8" fill="#f0fdfa" />
    <rect x="10.6" y="15.4" width="3.4" height="3" rx="0.8" fill="#f0fdfa" />
  {/if}
</svg>

<style>
  .fluent-mini-icon {
    display: block;
    flex-shrink: 0;
  }
</style>
