/** Locally bundled offline HiDPI preview screenshots & Windows 11 app icons (zero external URLs). */

import type { StartMenuStylePreset, TaskbarStylePreset } from './types';

// --- Taskbar captured screenshots (1920x100 HiDPI WebP) ---
import tbAcrylicAccented from '../assets/previews/taskbar/acrylic_accented.webp';
import tbAcrylicBlack from '../assets/previews/taskbar/acrylic_black.webp';
import tbAcrylicClear from '../assets/previews/taskbar/acrylic_clear.webp';
import tbAcrylicWhite from '../assets/previews/taskbar/acrylic_white.webp';
import tbBubbles from '../assets/previews/taskbar/bubbles.webp';
import tbDockLike from '../assets/previews/taskbar/dock_like.webp';
import tbInitial from '../assets/previews/taskbar/initial_setting.webp';
import tbInitialLeft from '../assets/previews/taskbar/initial_setting_left.webp';
import tbMatter from '../assets/previews/taskbar/matter.webp';
import tbSquircle from '../assets/previews/taskbar/squircle.webp';
import tbTransparentAccented from '../assets/previews/taskbar/transparent_accented.webp';
import tbTransparentBlack from '../assets/previews/taskbar/transparent_black.webp';
import tbTransparentClear from '../assets/previews/taskbar/transparent_clear.webp';
import tbTransparentWhite from '../assets/previews/taskbar/transparent_white.webp';
import tbWindowGlass from '../assets/previews/taskbar/window_glass.webp';

// --- Start Menu captured screenshots (760x604 cropped HiDPI WebP) ---
import smCleanPinnedFocus from '../assets/previews/start-menu/clean_pinned_focus.webp';
import smDownAero from '../assets/previews/start-menu/down_aero.webp';
import smEverblush from '../assets/previews/start-menu/everblush.webp';
import smFluent2Inspired from '../assets/previews/start-menu/fluent2_inspired.webp';
import smInitial from '../assets/previews/start-menu/initial_setting.webp';
import smLiquidGlass from '../assets/previews/start-menu/liquid_glass.webp';
import smMinimalCompact from '../assets/previews/start-menu/minimal_compact.webp';
import smNoRecommended from '../assets/previews/start-menu/no_recommended.webp';
import smSideBySide from '../assets/previews/start-menu/side_by_side.webp';
import smSideBySideMinimal from '../assets/previews/start-menu/side_by_side_minimal.webp';
import smSideBySideReversal from '../assets/previews/start-menu/side_by_side_reversal.webp';
import smTranslucent from '../assets/previews/start-menu/translucent.webp';
import smUniversityMenu from '../assets/previews/start-menu/university_menu.webp';

// --- Authentic Windows 11 application icons (128x128 lossless RGBA WebP) ---
import icCalculator from '../assets/icons/desktop-preview/calculator.webp';
import icEdge from '../assets/icons/desktop-preview/edge.webp';
import icNotepad from '../assets/icons/desktop-preview/notepad.webp';
import icPhotos from '../assets/icons/desktop-preview/photos.webp';
import icSettings from '../assets/icons/desktop-preview/settings.webp';
import icStore from '../assets/icons/desktop-preview/store.webp';
import icTerminal from '../assets/icons/desktop-preview/terminal.webp';
import icVscode from '../assets/icons/desktop-preview/vscode.webp';

export const TASKBAR_PREVIEWS: Partial<Record<TaskbarStylePreset, string>> = {
  initial_setting: tbInitial,
  transparent_clear: tbTransparentClear,
  transparent_accented: tbTransparentAccented,
  transparent_black: tbTransparentBlack,
  transparent_white: tbTransparentWhite,
  acrylic_clear: tbAcrylicClear,
  acrylic_accented: tbAcrylicAccented,
  acrylic_black: tbAcrylicBlack,
  acrylic_white: tbAcrylicWhite,
  window_glass: tbWindowGlass,
  bubbles: tbBubbles,
  dock_like: tbDockLike,
  matter: tbMatter,
  squircle: tbSquircle,
};

export const TASKBAR_INITIAL_LEFT_PREVIEW = tbInitialLeft;

export const START_MENU_PREVIEWS: Partial<Record<StartMenuStylePreset, string>> = {
  initial_setting: smInitial,
  translucent: smTranslucent,
  liquid_glass: smLiquidGlass,
  side_by_side: smSideBySide,
  side_by_side_reversal: smSideBySideReversal,
  side_by_side_minimal: smSideBySideMinimal,
  no_recommended: smNoRecommended,
  university_menu: smUniversityMenu,
  down_aero: smDownAero,
  everblush: smEverblush,
  fluent2_inspired: smFluent2Inspired,
  minimal_compact: smMinimalCompact,
  clean_pinned_focus: smCleanPinnedFocus,
};

export interface DesktopPreviewAppIcon {
  id: string;
  labelEn: string;
  labelAr: string;
  src: string;
}

export const DESKTOP_PREVIEW_ICONS: readonly DesktopPreviewAppIcon[] = [
  { id: 'edge', labelEn: 'Edge', labelAr: 'Edge', src: icEdge },
  { id: 'store', labelEn: 'Store', labelAr: 'المتجر', src: icStore },
  { id: 'terminal', labelEn: 'Terminal', labelAr: 'الطرفية', src: icTerminal },
  { id: 'settings', labelEn: 'Settings', labelAr: 'الإعدادات', src: icSettings },
  { id: 'notepad', labelEn: 'Notepad', labelAr: 'المفكرة', src: icNotepad },
  { id: 'photos', labelEn: 'Photos', labelAr: 'الصور', src: icPhotos },
  { id: 'calculator', labelEn: 'Calculator', labelAr: 'الحاسبة', src: icCalculator },
  { id: 'vscode', labelEn: 'VS Code', labelAr: 'VS Code', src: icVscode },
];
