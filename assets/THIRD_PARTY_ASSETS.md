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

## 3. Seamless Live Wallpapers (`assets/live_wallpapers/`, 8 loops)

| ID | Title | Category | Resolution | Duration | License | Source |
|---|---|---|---|---|---|---|
| `lujiazui_neon_night` | Shanghai Neon Skyline | `city_night` | `1920x1080@30fps` | `5.9s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Timelapse_de_nuit_de_la_vue_du_quartier_de_Lujiazui.webm |
| `sunset_ocean_swell` | Golden Sunset Ocean Swell | `ocean` | `1920x1080@30fps` | `4.7s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Ocean_surface_waves_06.ogv |
| `mojave_starlight_clouds` | Mojave Starlight Clouds | `space_aurora` | `1920x1080@30fps` | `7.0s` | `Public-Domain` | https://commons.wikimedia.org/wiki/File:Stars_and_Clouds_Over_Headstone_Rock_(30230087163).webm |
| `solar_corona_oled` | Solar Corona OLED | `dark_oled` | `1920x1080@30fps` | `8.8s` | `Public-Domain` | https://images.nasa.gov/details/GSFC_20160426_SDO_m12224_SolarFlare_4K |
| `sunset_beach_twilight` | Pastel Twilight Beach | `ocean` | `1920x1080@30fps` | `7.8s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Sunset_timelapse_on_the_beach_in_Libreville,_Gabon.webm |
| `alpine_clouds_drift` | Bellevue Canyon Cloud Drift | `landscapes` | `1920x1080@30fps` | `8.8s` | `CC0-1.0` | https://commons.wikimedia.org/wiki/File:Timelapse_of_Clouds_over_Bellevue_Canyon.webm |
| `joshua_tree_sunset_clouds` | Joshua Tree Golden Clouds | `warm_aesthetic` | `1920x1080@30fps` | `8.8s` | `Public-Domain` | https://commons.wikimedia.org/wiki/File:Timelapse_Joshua_Tree_Clouds_and_Sunset_Near_West_Entrance.webm |
| `hidden_valley_sunset` | Hidden Valley Twilight Horizon | `landscapes` | `1920x1080@30fps` | `7.8s` | `Public-Domain` | https://commons.wikimedia.org/wiki/File:Sunset_Near_Hidden_Valley_timelapse_(40734114682).webm |

## 4. Curated Starter Theme Bundles (`assets/themes/`, 8 themes)

| Theme ID | Display Name | Mode | Wallpaper | Cursor Pack | License |
|---|---|---|---|---|---|
| `abyfjorden_night` | Abyfjorden Night | `dark` | `abyfjorden_milky_way` | `bibata_modern_classic` | `CC0-1.0 AND MIT` |
| `kiruna_aurora` | Kiruna Aurora | `dark` | `kiruna_arctic_aurora` | `breezex_dark` | `CC0-1.0 AND MIT` |
| `ocean_calm` | Whale Underwater | `dark` | `whale_underwater` | `googledot_blue` | `CC0-1.0 AND MIT` |
| `pastel_horizon` | Soft Pastel Horizon | `light` | `pastel_dusk_horizon` | `macos_light` | `CC0-1.0 AND MIT` |
| `midnight_drive` | Midnight Drive | `dark` | `midnight_highway_trails` | `macos_dark` | `CC0-1.0 AND MIT` |
| `obsidian_monolith` | Obsidian Monolith | `dark` | `obsidian_ribbon_architecture` | `bibata_original_classic` | `CC0-1.0 AND MIT` |
| `nordic_minimal` | Nordic Minimal | `light` | `winter_fog` | `aero_modern_light` | `CC0-1.0 AND MIT` |
| `desert_amber` | Golden Desert Amber | `light` | `desert_dunes_day` | `bibata_modern_amber` | `CC0-1.0 AND MIT` |

## 5. On-Demand Online Catalog (`assets/catalog/online_catalog.json`, 121 verified items)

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
| `beech_ferns_woodland` | `wallpaper` | Emerald Beech & Ferns | `nature` | `4K` | `CC0-1.0` | `1170cd28db56` |
| `holma_spruce_grove` | `wallpaper` | Holma Mossy Spruce Grove | `nature` | `4K` | `CC0-1.0` | `378db84c70a3` |
| `rownica_forest_clearing` | `wallpaper` | Rownica Sunlit Woodland | `nature` | `4K` | `CC0-1.0` | `295e8c64c367` |
| `rouken_autumn_cascade` | `wallpaper` | Autumn Gorge Waterfall | `nature` | `4K` | `CC0-1.0` | `ef468b40c50a` |
| `golden_autumn_canopy` | `wallpaper` | Golden Autumn Canopy Lane | `nature` | `4K` | `CC0-1.0` | `27a0d1e605a7` |
| `shuvolong_emerald_falls` | `wallpaper` | Shuvolong Cliff Waterfall | `nature` | `4K` | `CC0-1.0` | `db5738471d4c` |
| `alpine_cloud_mirror_lake` | `wallpaper` | Mirrored Alpine Cloud Lake | `landscapes` | `4K` | `CC0-1.0` | `a4bdd8b3154d` |
| `yosemite_glacier_point_dusk` | `wallpaper` | Yosemite Glacier Point Dusk | `landscapes` | `4K` | `CC0-1.0` | `cbee3c0004ce` |
| `yosemite_half_dome_alpenglow` | `wallpaper` | Half Dome Alpenglow Vista | `landscapes` | `4K` | `CC0-1.0` | `bcf07859b998` |
| `yosemite_valley_mist` | `wallpaper` | Yosemite Valley Morning Mist | `landscapes` | `4K` | `CC0-1.0` | `4a93d56c991f` |
| `yosemite_granite_ridge` | `wallpaper` | Yosemite Granite Ridge | `landscapes` | `4K` | `CC0-1.0` | `560a1656991f` |
| `mountain_lake_ripples` | `wallpaper` | Alpine Tarn Gentle Ripples | `landscapes` | `4K` | `CC0-1.0` | `21cdeff23b03` |
| `deep_pacific_swell` | `wallpaper` | Deep Pacific Ocean Swell | `ocean` | `4K` | `CC0-1.0` | `d67cae54ccdb` |
| `cobalt_wave_crest` | `wallpaper` | Cobalt Wave Crest Spray | `ocean` | `4K` | `CC0-1.0` | `08ecb55c568a` |
| `minimal_ocean_foam` | `wallpaper` | Minimalist Ocean Seafoam | `ocean` | `4K` | `CC0-1.0` | `a6b146ff4493` |
| `mahia_turquoise_surf` | `wallpaper` | Mahia Turquoise Coastal Surf | `ocean` | `4K` | `CC0-1.0` | `0eb070ea701e` |
| `azure_ocean_ripples` | `wallpaper` | Azure Sunlit Ocean Ripples | `ocean` | `4K` | `CC0-1.0` | `5648729889f9` |
| `atlantic_mist_spray` | `wallpaper` | Atlantic Sea Mist Spray | `ocean` | `4K` | `CC0-1.0` | `8f3e93e06a41` |
| `metropolis_amber_bokeh` | `wallpaper` | Metropolis Amber Night Grid | `city_night` | `4K` | `CC0-1.0` | `2026033c9347` |
| `urban_lights_in_motion` | `wallpaper` | Urban Avenue Light Motion | `city_night` | `4K` | `CC0-1.0` | `801cd9a79a17` |
| `violet_city_dusk_sky` | `wallpaper` | Violet Dusk City Skyline | `city_night` | `4K` | `CC0-1.0` | `203b6a1d65f0` |
| `pudong_huangpu_panorama` | `wallpaper` | Pudong Huangpu Night Panorama | `city_night` | `4K` | `CC0-1.0` | `8f8e3f708113` |
| `shanghai_river_reflections` | `wallpaper` | Shanghai Riverfront Neon | `city_night` | `4K` | `CC0-1.0` | `ce60d1559826` |
| `pudong_cobalt_towers` | `wallpaper` | Pudong Cobalt Towers Night | `city_night` | `4K` | `CC0-1.0` | `e109a321c8c6` |
| `interchange_night_trails` | `wallpaper` | Nocturnal Highway Interchange | `automotive` | `4K` | `CC0-1.0` | `04b41d12cd6d` |
| `retromobile_classic_gt` | `wallpaper` | Paris Classic Grand Tourer | `automotive` | `4K` | `CC0-1.0` | `5982fb425fc5` |
| `retromobile_vintage_coupe` | `wallpaper` | Heritage Sports Coupe | `automotive` | `4K` | `CC0-1.0` | `45d9a35d2262` |
| `aurora_borealis_pines` | `wallpaper` | Polar Lights Over Pines | `space_aurora` | `4K` | `CC0-1.0` | `ec9b6034eb40` |
| `silverthorne_milky_way` | `wallpaper` | Silverthorne Milky Way Arch | `space_aurora` | `4K` | `CC0-1.0` | `c5b83369b66b` |
| `glacier_point_starfield` | `wallpaper` | Glacier Point Starry Night | `space_aurora` | `4K` | `CC0-1.0` | `de87295744aa` |
| `emerald_crimson_aurora` | `wallpaper` | Emerald & Crimson Aurora | `space_aurora` | `4K` | `CC0-1.0` | `7836ee99ce07` |
| `lofoten_arctic_twilight` | `wallpaper` | Lofoten Arctic Starlight | `space_aurora` | `4K` | `CC0-1.0` | `3bccf7c95c7e` |
| `alpine_milky_way_core` | `wallpaper` | Alpine Milky Way Core | `space_aurora` | `4K` | `CC0-1.0` | `ed1fb77f3853` |
| `golden_horizon_galaxy` | `wallpaper` | Golden Horizon Milky Way | `space_aurora` | `4K` | `CC0-1.0` | `79698451b686` |
| `streaky_bay_cosmos` | `wallpaper` | Streaky Bay Coastal Cosmos | `space_aurora` | `4K` | `CC0-1.0` | `2c85637ed61e` |
| `minimal_urban_geometry` | `wallpaper` | Nordic Architectural Geometry | `architecture` | `4K` | `CC0-1.0` | `bc82f7808828` |
| `sunlit_curved_tower` | `wallpaper` | Sunlit Curved Glass Tower | `architecture` | `4K` | `CC0-1.0` | `3ea5ca23714c` |
| `jagged_facade_monochrome` | `wallpaper` | Angular Monochrome Facade | `architecture` | `4K` | `CC0-1.0` | `2e40c06609b2` |
| `twin_glass_monoliths` | `wallpaper` | Twin Glass Monoliths | `architecture` | `4K` | `CC0-1.0` | `ce8f82ffb63d` |
| `slate_skyscraper_grid` | `wallpaper` | Slate Skyscraper Facade Grid | `architecture` | `4K` | `CC0-1.0` | `66458d8134c1` |
| `chicago_willis_silhouette` | `wallpaper` | Obsidian Tower Silhouette | `architecture` | `4K` | `CC0-1.0` | `2083bfe865e9` |
| `tiled_mirror_highrise` | `wallpaper` | Geometric Mirror Highrise | `architecture` | `4K` | `CC0-1.0` | `3060dcbda5c6` |
| `cloud_mirror_facade` | `wallpaper` | Clouds in Glass Facade | `architecture` | `4K` | `CC0-1.0` | `9d7ec3c68955` |
| `clear_desert_starlight` | `wallpaper` | Clear Desert Night Horizon | `minimal` | `4K` | `CC0-1.0` | `5e5efebf464f` |
| `desert_pastel_skies` | `wallpaper` | Minimalist Desert Pastel Sky | `minimal` | `4K` | `CC0-1.0` | `6103758365ad` |
| `sculpted_sand_ripples` | `wallpaper` | Sculpted Desert Sand Ripples | `minimal` | `4K` | `CC0-1.0` | `79f441cb9b1f` |
| `saharan_ridge_shadow` | `wallpaper` | Saharan Dune Ridge Shadow | `minimal` | `4K` | `CC0-1.0` | `b6db75e833da` |
| `minimal_dune_crest` | `wallpaper` | Minimalist Golden Dune Crest | `minimal` | `4K` | `CC0-1.0` | `c413d4f5ab60` |
| `deep_cobalt_starfield` | `wallpaper` | Deep Cobalt OLED Starfield | `dark_oled` | `4K` | `CC0-1.0` | `9bec7792c31e` |
| `maastricht_crescent_clouds` | `wallpaper` | Crescent Moon Cloud Veil | `dark_oled` | `4K` | `CC0-1.0` | `eba555208345` |
| `monochrome_lunar_void` | `wallpaper` | Monochrome Lunar OLED Void | `dark_oled` | `4K` | `CC0-1.0` | `7bdf3a1afb7b` |
| `amethyst_night_sky_oled` | `wallpaper` | Amethyst Deep Night Sky | `dark_oled` | `4K` | `CC0-1.0` | `277ce98ac7b7` |
| `eagle_omega_nebula_field` | `wallpaper` | Eagle & Omega Nebula Field | `dark_oled` | `4K` | `CC0-1.0` | `47c8c23fd65b` |
| `grand_canyon_crimson_sunset` | `wallpaper` | Grand Canyon Crimson Sunset | `warm_aesthetic` | `4K` | `CC0-1.0` | `01b8fd7891d3` |
| `canyon_amber_afterglow` | `wallpaper` | Canyon Amber Afterglow | `warm_aesthetic` | `4K` | `CC0-1.0` | `6113edbd2966` |
| `mather_point_golden_rim` | `wallpaper` | Mather Point Golden Rim | `warm_aesthetic` | `4K` | `CC0-1.0` | `eb985c0f3f9e` |
| `mangrove_golden_hour` | `wallpaper` | Mangrove Golden Hour Glow | `warm_aesthetic` | `4K` | `CC0-1.0` | `3051b01d7877` |
| `glen_canyon_ochre_walls` | `wallpaper` | Glen Canyon Ochre Cliffs | `warm_aesthetic` | `4K` | `CC0-1.0` | `0533f132d432` |
| `calm_lake_gold_silhouette` | `wallpaper` | Golden Lake Dusk Calm | `warm_aesthetic` | `4K` | `CC0-1.0` | `52b969247679` |
| `nasa_sdo_year3_corona` | `live_wallpaper` | Solar Eclipse Corona Loop | `live_wallpapers` | `Live` | `Public-Domain` | `7507322c301c` |
| `nasa_lro_lunar_libration` | `live_wallpaper` | Lunar Libration OLED Orbit | `live_wallpapers` | `Live` | `Public-Domain` | `44faa990b549` |
| `nasa_lro_earth_corona_eclipse` | `live_wallpaper` | Earth & Solar Corona Eclipse | `live_wallpapers` | `Live` | `Public-Domain` | `9d31c51ea97b` |
| `nasa_lro_full_moon_oled` | `live_wallpaper` | Full Moon OLED Shadow | `live_wallpapers` | `Live` | `Public-Domain` | `7df4a8ccb2f8` |
| `nasa_jupiter_milky_way` | `live_wallpaper` | Jupiter & Milky Way Drift | `live_wallpapers` | `Live` | `Public-Domain` | `c988ab828c95` |
| `nasa_saturn_rings_sunlight` | `live_wallpaper` | Saturn Rings Sunlit Orbit | `live_wallpapers` | `Live` | `Public-Domain` | `6b2a1fd8cc55` |
| `googledot_red` | `cursor_pack` | GoogleDot Crimson Red | `cursors` | `HD` | `GPL-3.0` | `650736629eec` |
| `bibata_modern_dodgerblue` | `cursor_pack` | Bibata Modern Dodger Blue | `cursors` | `HD` | `GPL-3.0` | `840aa39672ba` |
| `bibata_modern_turquoise` | `cursor_pack` | Bibata Modern Turquoise | `cursors` | `HD` | `GPL-3.0` | `8327537896e9` |
| `bibata_modern_darkred` | `cursor_pack` | Bibata Modern Crimson | `cursors` | `HD` | `GPL-3.0` | `3f9e8ab64b4e` |
| `bibata_modern_pink` | `cursor_pack` | Bibata Modern Rose Pink | `cursors` | `HD` | `GPL-3.0` | `155670c39fdb` |
| `bibata_original_dodgerblue` | `cursor_pack` | Bibata Sharp Dodger Blue | `cursors` | `HD` | `GPL-3.0` | `50ecd1733081` |
| `nordzy_dark` | `cursor_pack` | Nordzy Polar Dark | `cursors` | `HD` | `GPL-3.0` | `1396ed4e6777` |
| `nordzy_white` | `cursor_pack` | Nordzy Frost White | `cursors` | `HD` | `GPL-3.0` | `83b9f9bb2288` |
