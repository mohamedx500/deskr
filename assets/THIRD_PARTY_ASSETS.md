# Third-Party Open-Source Assets Attribution

All bundled starter visual assets live in the external read-only `assets/` directory beside `deskr.exe` (never embedded in the binary). Writable user imports and on-demand catalog downloads are stored separately in `%LOCALAPPDATA%\deskr\assets\` (or `<exe_dir>\data\assets\` in portable mode).

Full SPDX license texts are preserved in `assets/licenses/` (`CC0-1.0.txt`, `MIT.txt`, `GPL-3.0.txt`).

## 1. Cursor Packs (`assets/cursors/`, 12 packs)

- **MIT packs** (`aero_modern_dark`, `aero_modern_light`, `modern_inverted`, `mini_compact`) are permissively licensed.
- **GPL-3.0 packs** (Bibata, Apple Cursor, BreezeX, GoogleDot by `ful1e5`) are distributed strictly as standalone external data packs (mere aggregation alongside `deskr.exe`, never linked into or embedded inside `deskr.exe`), preserving the verbatim upstream `LICENSE`.

| Pack ID | Display Name | Author | License | Roles | Upstream Source |
|---|---|---|---|---|---|
| `bibata_modern_classic` | Bibata Modern Classic | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Modern-Classic-Windows.zip |
| `bibata_modern_ice` | Bibata Modern Ice | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Modern-Ice-Windows.zip |
| `bibata_modern_amber` | Bibata Modern Amber | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Modern-Amber-Windows.zip |
| `bibata_original_classic` | Bibata Original Sharp | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Bibata_Cursor/releases/download/v2.0.7/Bibata-Original-Classic-Windows.zip |
| `macos_dark` | macOS Modern Dark | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/apple_cursor/releases/download/v2.0.1/macOS-Windows.zip |
| `macos_light` | macOS Modern Light | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/apple_cursor/releases/download/v2.0.1/macOS-White-Windows.zip |
| `breezex_dark` | BreezeX Obsidian | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/BreezeX_Cursor/releases/download/v2.0.1/BreezeX-Dark-Windows.zip |
| `googledot_blue` | GoogleDot Accent Blue | Abdulkaiz Khatri (ful1e5) | `GPL-3.0` | 17 | https://github.com/ful1e5/Google_Cursor/releases/download/v2.0.0/GoogleDot-Blue-Windows.zip |
| `aero_modern_dark` | Aero Modern Dark | Nurudin Imsirovic | `MIT` | 17 | https://github.com/NurudinImsirovic/windows-cursors-modern |
| `aero_modern_light` | Aero Modern Light | Nurudin Imsirovic | `MIT` | 17 | https://github.com/NurudinImsirovic/windows-cursors-modern |
| `modern_inverted` | Modern Inverted | Max Tsyba (emvaized) | `MIT` | 17 | https://github.com/emvaized/modern_inverted_mouse_cursors |
| `mini_compact` | Mini Compact | Raghav Govindarajan | `MIT` | 17 | https://github.com/rghv234/mini.cur |

## 2. High-Resolution Wallpapers (`assets/wallpapers/`, 24 assets)

| ID | Title | Category | Tier | Resolution | License | Source |
|---|---|---|---|---|---|---|
| `forest_sunbeams` | Morning Pine Sunbeams | `nature` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Camper's_morning_(Unsplash).jpg |
| `forest_mist` | Misty Pine Forest | `nature` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Nature-forest-trees-fog.jpg |
| `emerald_waterfall` | Emerald Forest Waterfall | `nature` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Peaceful_waterfall_(Unsplash).jpg |
| `alpine_mist_peak` | Alpine Mist Summit | `landscapes` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Majestic_mountain_by_the_lake_(Unsplash).jpg |
| `glacial_lake_reflection` | Glacial Peak Reflection | `landscapes` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Half-frozen_mountain_lake_(Unsplash).jpg |
| `dolomites_clouds` | Dolomites Cloud Spires | `landscapes` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Croda_dei_Toni_2024.07_1.jpg |
| `whale_underwater` | Humpback Whale Deep Blue | `ocean` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:A_massive_humpback_whale_glides_directly_beneath_the_camera.jpg |
| `turquoise_shore_aerial` | Turquoise Shore Aerial | `ocean` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Ocean_waves_drone_view_(Unsplash).jpg |
| `ocean_twilight_waves` | Pastel Twilight Swell | `ocean` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Ocean_waves_at_Karwia_beach_(Unsplash).jpg |
| `pastel_dusk_horizon` | Soft Pastel Horizon | `minimal` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Minimal_hike_on_the_dunes_(Unsplash).jpg |
| `desert_dunes_day` | Golden Desert Dunes Day | `minimal` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Desert_Dunes_in_New_Mexico_(Unsplash).jpg |
| `desert_dunes_dusk` | Velvet Desert Dunes Dusk | `minimal` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Desert_Dunes_(Unsplash).jpg |
| `winter_fog` | Deep Winter Fog | `minimal` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Deep_winter_fog_(51854946690).jpg |
| `neon_streets_aerial` | Neon Metropolis Aerial | `city_night` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Neon_streets_(Unsplash).jpg |
| `budapest_bridge_night` | Budapest Chain Bridge Night | `city_night` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Széchenyi_Chain_Bridge_in_Budapest_at_night.jpg |
| `quebec_dusk` | Quebec Frontenac Dusk | `city_night` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Chateau_Frontenac_at_dusk_in_Quebec_City.jpg |
| `quebec_night` | Quebec Frontenac Night | `city_night` | `1440p` | `2560x1440` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Chateau_Frontenac_illuminated_at_night_in_Quebec_City.jpg |
| `midnight_highway_trails` | Midnight Highway Trails | `automotive` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Car_trails_on_dual_highway_(Unsplash).jpg |
| `mountain_dusk_drive` | Mountain Twilight Drive | `automotive` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Car_trails_on_the_Highway,_Delyan,_Bulgaria_(Unsplash).jpg |
| `andromeda_galaxy_m31` | Andromeda Galaxy M31 | `space_aurora` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Andromeda_Galaxy_2025.png |
| `kiruna_arctic_aurora` | Kiruna Arctic Aurora | `space_aurora` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Aurora_Borealis_Kiruna.jpg |
| `abyfjorden_milky_way` | Abyfjorden Milky Way | `space_aurora` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Stars_and_Milky_Way_over_Åbyfjorden_1.jpg |
| `obsidian_ribbon_architecture` | Obsidian Architectural Ribbon | `dark_oled` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Abstract_spiral_pattern_(Unsplash).jpg |
| `neon_tunnel_oled` | Cyan Neon Bridge Tunnel | `dark_oled` | `4K` | `3840x2160` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:High_Trestle_Trail_Bridge,_Madrid,_Iowa,_United_States_(Unsplash_F9o7u-CnDJk).jpg |

## 3. Seamless Live Wallpapers (`assets/live_wallpapers/`, 6 loops)

| ID | Title | Category | Resolution | Duration | License | Source |
|---|---|---|---|---|---|---|
| `lujiazui_neon_night` | Shanghai Neon Skyline | `city_night` | `1920x1080@30fps` | `5.9s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Timelapse_de_nuit_de_la_vue_du_quartier_de_Lujiazui.webm |
| `sunset_ocean_swell` | Golden Sunset Ocean Swell | `ocean` | `1920x1080@30fps` | `4.7s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Ocean_surface_waves_06.ogv |
| `mojave_starlight_clouds` | Mojave Starlight Clouds | `space_aurora` | `1920x1080@30fps` | `7.0s` | `Public-Domain` | https://commons.wikimedia.org/wiki/File:Stars_and_Clouds_Over_Headstone_Rock_(30230087163).webm |
| `solar_corona_oled` | Solar Corona OLED | `dark_oled` | `1920x1080@30fps` | `8.8s` | `Public-Domain` | https://images.nasa.gov/details/GSFC_20160426_SDO_m12224_SolarFlare_4K |
| `sunset_beach_twilight` | Pastel Twilight Beach | `ocean` | `1920x1080@30fps` | `7.8s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Sunset_timelapse_on_the_beach_in_Libreville,_Gabon.webm |
| `alpine_clouds_drift` | Bellevue Canyon Cloud Drift | `landscapes` | `1920x1080@30fps` | `8.8s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Timelapse_of_Clouds_over_Bellevue_Canyon.webm |

## 4. Curated Starter Theme Bundles (`assets/themes/`, 6 themes)

| Theme ID | Display Name | Mode | Wallpaper | Cursor Pack | License |
|---|---|---|---|---|---|
| `abyfjorden_night` | Abyfjorden Night | `dark` | `abyfjorden_milky_way` | `bibata_modern_classic` | `CC0-1.0 AND MIT` |
| `kiruna_aurora` | Kiruna Aurora | `dark` | `kiruna_arctic_aurora` | `breezex_dark` | `CC0-1.0 AND MIT` |
| `ocean_calm` | Whale Underwater | `dark` | `whale_underwater` | `googledot_blue` | `CC0-1.0 AND MIT` |
| `pastel_horizon` | Soft Pastel Horizon | `light` | `pastel_dusk_horizon` | `macos_light` | `CC0-1.0 AND MIT` |
| `midnight_drive` | Midnight Drive | `dark` | `midnight_highway_trails` | `macos_dark` | `CC0-1.0 AND MIT` |
| `obsidian_monolith` | Obsidian Monolith | `dark` | `obsidian_ribbon_architecture` | `bibata_original_classic` | `CC0-1.0 AND MIT` |

## 5. On-Demand Online Catalog (`assets/catalog/online_catalog.json`, 48 verified items)

Every online catalog entry is pre-verified HTTP-200 with computed SHA-256 and streamed on-demand via WinHTTP TLS 1.2/1.3 into `%LOCALAPPDATA%\deskr\assets\`.

| ID | Kind | Title | Category | Tier | License | SHA-256 (prefix) |
|---|---|---|---|---|---|---|
| `canopy_aerial_dark` | `wallpaper` | Evergreen Canopy Aerial | `nature` | `4K` | `CC0-1.0` | `595c9c70ccd1` |
| `woodland_golden_shafts` | `wallpaper` | Golden Woodland Shadows | `nature` | `4K` | `CC0-1.0` | `8ac8cbe432dd` |
| `arctic_frosted_spruce` | `wallpaper` | Arctic Frosted Forest | `nature` | `4K` | `CC0-1.0` | `4a6a34cdc41a` |
| `golden_alpine_meadow` | `wallpaper` | Golden Alpine Meadow | `nature` | `4K` | `CC0-1.0` | `50992f1374e8` |
| `swiss_snowy_summit` | `wallpaper` | Alpine Snowy Summit | `landscapes` | `4K` | `CC0-1.0` | `e587f319dac3` |
| `eibsee_emerald_lake` | `wallpaper` | Eibsee Alpine Lake | `landscapes` | `4K` | `CC0-1.0` | `2451c54610af` |
| `cloud_shrouded_peak` | `wallpaper` | Cloud-Shrouded Peak | `landscapes` | `4K` | `CC0-1.0` | `6b0867e69e10` |
| `wolfgangsee_cerulean_peak` | `wallpaper` | Cerulean Mountain Summit | `landscapes` | `4K` | `CC0-1.0` | `af28e630bddd` |
| `emerald_ocean_wave` | `wallpaper` | Emerald Ocean Barrel | `landscapes` | `1440p` | `CC0-1.0` | `c313cb641063` |
| `golden_lowtide_sunset` | `wallpaper` | Golden Horizon Low Tide | `landscapes` | `4K` | `CC0-1.0` | `6a619b8db072` |
| `harbor_skyline_night` | `wallpaper` | Harbor Skyline Reflection | `city_night` | `4K` | `CC0-1.0` | `6942650e3e65` |
| `brooklyn_bridge_dusk` | `wallpaper` | Brooklyn Bridge Dusk | `city_night` | `1440p` | `CC0-1.0` | `609cd7c40d66` |
| `metropolis_light_trails` | `wallpaper` | Metropolis Harbor Trails | `city_night` | `4K` | `CC0-1.0` | `be327e5b6c1b` |
| `cobalt_docks_skyline` | `wallpaper` | Cobalt Blue Hour Skyline | `city_night` | `4K` | `CC0-1.0` | `e7336348c52d` |
| `guangzhou_crimson_skyline` | `wallpaper` | Guangzhou Crimson Skyline | `city_night` | `4K` | `CC0-1.0` | `4bc1d58865fb` |
| `paris_bir_hakeim_dusk` | `wallpaper` | Paris Bir-Hakeim Golden Dusk | `city_night` | `4K` | `CC0-1.0` | `93a007b9dad2` |
| `victoria_harbour_icc` | `wallpaper` | Victoria Harbour Night | `city_night` | `1440p` | `CC0-1.0` | `25f6da26ae16` |
| `cobalt_supercar_deck` | `wallpaper` | Cobalt Exotic Rear Deck | `automotive` | `4K` | `CC0-1.0` | `ba24346e8ba9` |
| `silver_coupe_mist` | `wallpaper` | Silver Coupe in Fog | `automotive` | `1440p` | `CC0-1.0` | `add0252ea6b5` |
| `midnight_lightstreaks` | `wallpaper` | Expressway Night Lightstreaks | `automotive` | `4K` | `CC0-1.0` | `985e0d3c9255` |
| `starlit_mountain_pass` | `wallpaper` | Starlit Mountain Highway | `automotive` | `4K` | `CC0-1.0` | `eb8f20c72fdf` |
| `coastal_mist_cliffs` | `wallpaper` | Misty Coastal Cliffs | `minimal` | `4K` | `CC0-1.0` | `a947b8f7d38f` |
| `clayton_valley_dunes` | `wallpaper` | Clayton Valley Sand Dune | `minimal` | `4K` | `Public-Domain` | `8620b2642388` |
| `golden_ridge_slate` | `wallpaper` | Slate Sky Golden Hills | `minimal` | `4K` | `CC0-1.0` | `2b143f2fff3e` |
| `monochrome_dunes_art` | `wallpaper` | Monochrome Sculpted Dunes | `minimal` | `4K` | `CC0-1.0` | `e7f4fef63494` |
| `iss_orbital_aurora` | `wallpaper` | ISS Orbital Aurora | `space_aurora` | `4K` | `Public-Domain` | `f2c035cb3e6d` |
| `iss_emerald_horizon` | `wallpaper` | ISS Emerald Horizon | `space_aurora` | `4K` | `Public-Domain` | `6a7e66fdf00c` |
| `hubble_ring_nebula` | `wallpaper` | Hubble Ring Nebula OLED | `space_aurora` | `1080p` | `Public-Domain` | `c1993c367417` |
| `hubble_crab_nebula` | `wallpaper` | Crab Nebula Supernova | `space_aurora` | `4K` | `Public-Domain` | `c9ff0251e925` |
| `milky_way_diagonal` | `wallpaper` | Sapphire Milky Way Band | `space_aurora` | `4K` | `CC0-1.0` | `35198e98cd74` |
| `milky_way_indigo_6k` | `wallpaper` | Deep Indigo Starfield | `space_aurora` | `4K` | `CC0-1.0` | `507ddf86a0ed` |
| `monochrome_nyc_skyline` | `wallpaper` | Monochrome Manhattan Night | `architecture` | `4K` | `CC0-1.0` | `e31069932779` |
| `violet_suspension_bridge` | `wallpaper` | George Washington Bridge Night | `architecture` | `4K` | `CC0-1.0` | `1909c7bbd76f` |
| `minimal_concrete_corridor` | `wallpaper` | Minimalist Concrete Hall | `architecture` | `4K` | `CC0-1.0` | `6e67650ac6e1` |
| `azure_concrete_diagonal` | `wallpaper` | Azure Concrete Geometry | `architecture` | `4K` | `CC0-1.0` | `98da1f56ec12` |
| `brutalist_monolith_sky` | `wallpaper` | Warm Brutalist Monolith | `architecture` | `4K` | `CC0-1.0` | `96dcedda3dbc` |
| `obsidian_dawn_horizon` | `wallpaper` | Obsidian Twilight Horizon | `dark_oled` | `4K` | `CC0-1.0` | `dcc5e7343464` |
| `half_moon_obsidian` | `wallpaper` | Obsidian Half Moon | `dark_oled` | `4K` | `CC0-1.0` | `f2e7aa1a6688` |
| `brofjorden_moon_calm` | `wallpaper` | Brofjorden Waxing Moon | `dark_oled` | `4K` | `CC0-1.0` | `5f68fb7d4ddb` |
| `nasa_solar_eruption_live` | `live_wallpaper` | Solar Prominence Eruption | `live_wallpapers` | `Live` | `Public-Domain` | `b9764d955552` |
| `nasa_earth_orbit_live` | `live_wallpaper` | Earth from Orbit Timelapse | `live_wallpapers` | `Live` | `Public-Domain` | `1381519092f2` |
| `nasa_sdo_year7_live` | `live_wallpaper` | Solar Corona Year 7 | `live_wallpapers` | `Live` | `Public-Domain` | `1d589daaf139` |
| `bibata_original_ice` | `cursor_pack` | Bibata Original Ice | `cursors` | `HD` | `GPL-3.0` | `868f2afc0fd9` |
| `bibata_original_amber` | `cursor_pack` | Bibata Original Amber | `cursors` | `HD` | `GPL-3.0` | `cdae96d74c55` |
| `breezex_light` | `cursor_pack` | BreezeX Light | `cursors` | `HD` | `GPL-3.0` | `743ef8050af9` |
| `breezex_black` | `cursor_pack` | BreezeX Pitch Black | `cursors` | `HD` | `GPL-3.0` | `6f9428a29ca7` |
| `googledot_black` | `cursor_pack` | GoogleDot Obsidian Black | `cursors` | `HD` | `GPL-3.0` | `10876e7c232e` |
| `googledot_white` | `cursor_pack` | GoogleDot Pure White | `cursors` | `HD` | `GPL-3.0` | `e020a52418d0` |
