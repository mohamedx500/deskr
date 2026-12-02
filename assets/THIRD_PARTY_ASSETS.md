# Third-Party Open-Source Assets Attribution

All bundled starter visual assets live in the external read-only `assets/` directory beside `deskr.exe` (never embedded in the binary). Writable user imports and future downloads are stored separately in `%LOCALAPPDATA%\deskr\assets\` (or `<exe_dir>\data\assets\` in portable mode).

Full SPDX license texts are preserved in `assets/licenses/` (`CC0-1.0.txt`, `MIT.txt`, `GPL-3.0.txt`).

## 1. Cursor Packs (`assets/cursors/`)

- **MIT packs** (`aero_modern_dark`, `aero_modern_light`, `modern_inverted`, `mini_compact`) are permissively licensed.
- **Bibata Modern Classic & Ice (`v2.0.7`)** are licensed under **`GPL-3.0`** and distributed strictly as standalone external data packs (mere aggregation alongside `deskr.exe`, never linked into or embedded inside `deskr.exe`), preserving the verbatim upstream `LICENSE` and source release attribution (https://github.com/ful1e5/Bibata_Cursor/releases/tag/v2.0.7).

| Pack ID | Display Name | Author | License | Roles | Upstream Source |
|---|---|---|---|---|---|
| `bibata_modern_classic` | Bibata Modern Classic | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Modern-Classic-Windows.zip |
| `bibata_modern_ice` | Bibata Modern Ice | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Modern-Ice-Windows.zip |
| `aero_modern_dark` | Aero Modern Dark | Nurudin Imsirovic | `MIT` | 17 | https://github.com/NurudinImsirovic/windows-cursors-modern |
| `aero_modern_light` | Aero Modern Light | Nurudin Imsirovic | `MIT` | 17 | https://github.com/NurudinImsirovic/windows-cursors-modern |
| `modern_inverted` | Modern Inverted | Max Tsyba (emvaized) | `MIT` | 17 | https://github.com/emvaized/modern_inverted_mouse_cursors |
| `mini_compact` | Mini Compact | Raghav Govindarajan | `MIT` | 17 | https://github.com/rghv234/mini.cur |

## 2. Photographic Wallpapers (`assets/wallpapers/`)

All starter wallpapers are direct-upload Wikimedia Commons photographs dedicated under **Creative Commons CC0 1.0 Universal (`CC0-1.0`)**, transcoded to 16:9 WebP (`2560x1440`) with pre-generated `480x270` WebP thumbnails.

| ID | Title | Author | License | Resolution | Upstream Source |
|---|---|---|---|---|---|
| `abyfjorden_milky_way` | Abyfjorden Milky Way | W.carter | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Stars_and_Milky_Way_over_Åbyfjorden_1.jpg |
| `brofjorden_moon` | Brofjorden Waxing Moon | W.carter | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Waxing_half_moon_over_Brofjorden_1.jpg |
| `katterjakk_aurora` | Katterjakk Arctic Aurora | Leonhard Lenz | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Aurora_near_E10_at_Katterjåkk_2022-09-03_03.jpg |
| `katterjakk_aurora_river` | Katterjakk Aurora Reflection | Leonhard Lenz | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Katterjåkk_river_with_aurora_2022-09-03_08.jpg |
| `quebec_dusk` | Quebec Frontenac Dusk | Wilfredor | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Chateau_Frontenac_at_dusk_in_Quebec_City.jpg |
| `quebec_night` | Quebec Frontenac Night | Wilfredor | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Chateau_Frontenac_illuminated_at_night_in_Quebec_City.jpg |
| `jacques_cartier_dusk` | Jacques-Cartier Valley Dusk | Wilfredor | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Jacques-Cartier_River_at_dusk_between_forested_slopes.jpg |
| `budapest_bridge_night` | Budapest Chain Bridge Night | Wilfredor | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Széchenyi_Chain_Bridge_in_Budapest_at_night.jpg |
| `winter_fog` | Deep Winter Fog | Ted Moravec | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Deep_winter_fog_(51854946690).jpg |
| `forest_mist` | Misty Pine Forest | Jaymantri | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Nature-forest-trees-fog.jpg |
| `gullmarsskogen_beech` | Gullmarsskogen Beech Canopy | W.carter | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Beech_and_ferns_in_Gullmarsskogen.jpg |
| `little_cottonwood` | Little Cottonwood Canyon | Jstuby | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Little_Cottonwood_Canyon_from_Grizzly_Gulch.jpg |
| `phaistos_mountains` | Phaistos Mountain Ridge | Jebulon | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:Landscape_mountains_Phaistos.jpg |
| `taroko_gorge` | Taroko Marble Gorge | Balon Greyjoy | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:20190417_Taroko_Gorge-25.jpg |
| `house_in_fog` | Cabin in Winter Fog | Ted Moravec | `CC0-1.0` | `2560x1440` | https://commons.wikimedia.org/wiki/File:House_in_fog_(51903876743).jpg |

## 3. Curated Starter Theme Bundles (`assets/themes/`)

| Theme ID | Display Name | Mode | Wallpaper | Cursor Pack | License |
|---|---|---|---|---|---|
| `abyfjorden_night` | Abyfjorden Night | `dark` | `abyfjorden_milky_way` | `bibata_modern_classic` | `CC0-1.0 AND MIT` |
| `katterjakk_aurora` | Katterjakk Aurora | `dark` | `katterjakk_aurora` | `aero_modern_dark` | `CC0-1.0 AND MIT` |
| `quebec_dusk` | Quebec Dusk | `dark` | `quebec_dusk` | `bibata_modern_classic` | `CC0-1.0 AND MIT` |
| `winter_mist` | Winter Mist | `light` | `winter_fog` | `bibata_modern_ice` | `CC0-1.0 AND MIT` |
| `cottonwood_daylight` | Cottonwood Daylight | `light` | `little_cottonwood` | `aero_modern_light` | `CC0-1.0 AND MIT` |
| `monolith_studio` | Monolith Studio | `dark` | `taroko_gorge` | `modern_inverted` | `CC0-1.0 AND MIT` |
