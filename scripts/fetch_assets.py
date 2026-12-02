#!/usr/bin/env python3
"""Reproducible open-source external asset fetcher, transcoder, pin writer, and verifier for Deskr.

Usage:
    python scripts/fetch_assets.py --fetch --write-pins --verify
    python scripts/fetch_assets.py --verify
"""

from __future__ import annotations

import argparse
import ctypes
import hashlib
import io
import json
import os
import re
import shutil
import struct
import sys
import time
import urllib.error
import urllib.request
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from PIL import Image, ImageOps

REPO_ROOT = Path(__file__).resolve().parent.parent
ASSETS_DIR = REPO_ROOT / "assets"
CACHE_DIR = REPO_ROOT / "target" / "asset_fetch_cache"
PINS_RS = REPO_ROOT / "crates" / "core" / "src" / "asset_pins.rs"

USER_AGENT = "DeskrAssetFetcher/1.0 (+https://github.com/mohamedx500/deskr)"
CATALOG_VERSION = 1
PUBLISHED_AT_EPOCH = 1764547200  # 2025-12-01T00:00:00Z deterministic stamp

CC0_URL = "https://creativecommons.org/publicdomain/zero/1.0/"
MIT_URL = "https://opensource.org/license/mit"
GPL3_URL = "https://www.gnu.org/licenses/gpl-3.0.en.html"
BIBATA_TAG = "v2.0.7"
BIBATA_RELEASE_URL = f"https://github.com/ful1e5/Bibata_Cursor/releases/tag/{BIBATA_TAG}"
BIBATA_LICENSE_URL = f"https://raw.githubusercontent.com/ful1e5/Bibata_Cursor/{BIBATA_TAG}/LICENSE"

LEGACY_SLOP_WALLPAPERS = [
    "alpine_day.jpg",
    "alpine_night.jpg",
    "alpine_twilight.jpg",
    "coastal_shore.jpg",
    "concrete_architecture.webp",
    "iceberg_day.png",
    "iceberg_midnight.png",
    "iceberg_night.png",
    "labyrinth_dark.png",
    "LICENSE-CC0-1.0.txt",
    "minimal_geometry.png",
    "nature_valley.jpg",
    "n_cubed_dawn.png",
    "n_cubed_moon.png",
    "rose_wave_dawn.png",
    "rose_wave_moon.png",
    "skyline_dusk.jpg",
    "topo_pine.jpg",
    "tower_horizon.jpg",
]

DROPPED_CURSOR_PACKS = [
    "modern_v2_dark",
    "modern_v2_light",
    "modern_inverted_notail",
    "modern_inverted_detached",
]


@dataclass(frozen=True)
class WallpaperSpec:
    id: str
    title: str
    author: str
    tone: str
    commons_file: str
    upload_url: str
    pair_id: str | None = None
    target_size: tuple[int, int] = (2560, 1440)


WALLPAPER_SPECS: list[WallpaperSpec] = [
    WallpaperSpec(
        id="abyfjorden_milky_way",
        title="Abyfjorden Milky Way",
        author="W.carter",
        tone="dark",
        commons_file="File:Stars_and_Milky_Way_over_Åbyfjorden_1.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/d/d0/Stars_and_Milky_Way_over_%C3%85byfjorden_1.jpg",
    ),
    WallpaperSpec(
        id="brofjorden_moon",
        title="Brofjorden Waxing Moon",
        author="W.carter",
        tone="dark",
        commons_file="File:Waxing_half_moon_over_Brofjorden_1.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/d/d9/Waxing_half_moon_over_Brofjorden_1.jpg",
    ),
    WallpaperSpec(
        id="katterjakk_aurora",
        title="Katterjakk Arctic Aurora",
        author="Leonhard Lenz",
        tone="dark",
        commons_file="File:Aurora_near_E10_at_Katterjåkk_2022-09-03_03.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/5/5b/Aurora_near_E10_at_Katterj%C3%A5kk_2022-09-03_03.jpg",
    ),
    WallpaperSpec(
        id="katterjakk_aurora_river",
        title="Katterjakk Aurora Reflection",
        author="Leonhard Lenz",
        tone="dark",
        commons_file="File:Katterjåkk_river_with_aurora_2022-09-03_08.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/0/00/Katterj%C3%A5kk_river_with_aurora_2022-09-03_08.jpg",
    ),
    WallpaperSpec(
        id="quebec_dusk",
        title="Quebec Frontenac Dusk",
        author="Wilfredor",
        tone="dusk",
        commons_file="File:Chateau_Frontenac_at_dusk_in_Quebec_City.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/2/2a/Chateau_Frontenac_at_dusk_in_Quebec_City.jpg",
        pair_id="quebec_night",
    ),
    WallpaperSpec(
        id="quebec_night",
        title="Quebec Frontenac Night",
        author="Wilfredor",
        tone="dark",
        commons_file="File:Chateau_Frontenac_illuminated_at_night_in_Quebec_City.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/d/d9/Chateau_Frontenac_illuminated_at_night_in_Quebec_City.jpg",
        pair_id="quebec_dusk",
    ),
    WallpaperSpec(
        id="jacques_cartier_dusk",
        title="Jacques-Cartier Valley Dusk",
        author="Wilfredor",
        tone="dark",
        commons_file="File:Jacques-Cartier_River_at_dusk_between_forested_slopes.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/9/9c/Jacques-Cartier_River_at_dusk_between_forested_slopes.jpg",
    ),
    WallpaperSpec(
        id="budapest_bridge_night",
        title="Budapest Chain Bridge Night",
        author="Wilfredor",
        tone="dark",
        commons_file="File:Széchenyi_Chain_Bridge_in_Budapest_at_night.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/f/fd/Sz%C3%A9chenyi_Chain_Bridge_in_Budapest_at_night.jpg",
    ),
    WallpaperSpec(
        id="winter_fog",
        title="Deep Winter Fog",
        author="Ted Moravec",
        tone="light",
        commons_file="File:Deep_winter_fog_(51854946690).jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/9/91/Deep_winter_fog_%2851854946690%29.jpg",
    ),
    WallpaperSpec(
        id="forest_mist",
        title="Misty Pine Forest",
        author="Jaymantri",
        tone="neutral",
        commons_file="File:Nature-forest-trees-fog.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/4/4f/Nature-forest-trees-fog.jpg",
    ),
    WallpaperSpec(
        id="gullmarsskogen_beech",
        title="Gullmarsskogen Beech Canopy",
        author="W.carter",
        tone="light",
        commons_file="File:Beech_and_ferns_in_Gullmarsskogen.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/b/bb/Beech_and_ferns_in_Gullmarsskogen.jpg",
    ),
    WallpaperSpec(
        id="little_cottonwood",
        title="Little Cottonwood Canyon",
        author="Jstuby",
        tone="light",
        commons_file="File:Little_Cottonwood_Canyon_from_Grizzly_Gulch.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/8/80/Little_Cottonwood_Canyon_from_Grizzly_Gulch.jpg",
    ),
    WallpaperSpec(
        id="phaistos_mountains",
        title="Phaistos Mountain Ridge",
        author="Jebulon",
        tone="warm",
        commons_file="File:Landscape_mountains_Phaistos.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/1/15/Landscape_mountains_Phaistos.jpg",
    ),
    WallpaperSpec(
        id="taroko_gorge",
        title="Taroko Marble Gorge",
        author="Balon Greyjoy",
        tone="neutral",
        commons_file="File:20190417_Taroko_Gorge-25.jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/5/57/20190417_Taroko_Gorge-25.jpg",
    ),
    WallpaperSpec(
        id="house_in_fog",
        title="Cabin in Winter Fog",
        author="Ted Moravec",
        tone="light",
        commons_file="File:House_in_fog_(51903876743).jpg",
        upload_url="https://upload.wikimedia.org/wikipedia/commons/a/ac/House_in_fog_%2851903876743%29.jpg",
    ),
]


CURSOR_PACK_SPECS: list[dict[str, Any]] = [
    {
        "id": "bibata_modern_classic",
        "name": "Bibata Modern Classic",
        "author": "Abdulkaiz Khatri (ful1e5)",
        "license": "GPL-3.0",
        "license_url": GPL3_URL,
        "source_url": f"https://github.com/ful1e5/Bibata_Cursor/releases/download/{BIBATA_TAG}/Bibata-Modern-Classic-Windows.zip",
        "attribution": f"Bibata Cursor {BIBATA_TAG} by ful1e5 (GPL-3.0 external data pack, mere aggregation; source: {BIBATA_RELEASE_URL})",
        "bibata_prefix": "Bibata-Modern-Classic-Regular-Windows/",
    },
    {
        "id": "bibata_modern_ice",
        "name": "Bibata Modern Ice",
        "author": "Abdulkaiz Khatri (ful1e5)",
        "license": "GPL-3.0",
        "license_url": GPL3_URL,
        "source_url": f"https://github.com/ful1e5/Bibata_Cursor/releases/download/{BIBATA_TAG}/Bibata-Modern-Ice-Windows.zip",
        "attribution": f"Bibata Cursor {BIBATA_TAG} by ful1e5 (GPL-3.0 external data pack, mere aggregation; source: {BIBATA_RELEASE_URL})",
        "bibata_prefix": "Bibata-Modern-Ice-Regular-Windows/",
    },
    {
        "id": "aero_modern_dark",
        "name": "Aero Modern Dark",
        "author": "Nurudin Imsirovic",
        "license": "MIT",
        "license_url": MIT_URL,
        "source_url": "https://github.com/NurudinImsirovic/windows-cursors-modern",
        "attribution": "Copyright (c) Nurudin Imsirovic (MIT)",
    },
    {
        "id": "aero_modern_light",
        "name": "Aero Modern Light",
        "author": "Nurudin Imsirovic",
        "license": "MIT",
        "license_url": MIT_URL,
        "source_url": "https://github.com/NurudinImsirovic/windows-cursors-modern",
        "attribution": "Copyright (c) Nurudin Imsirovic (MIT)",
    },
    {
        "id": "modern_inverted",
        "name": "Modern Inverted",
        "author": "Max Tsyba (emvaized)",
        "license": "MIT",
        "license_url": MIT_URL,
        "source_url": "https://github.com/emvaized/modern_inverted_mouse_cursors",
        "attribution": "Copyright (c) 2024 emvaized / Max Tsyba (MIT)",
    },
    {
        "id": "mini_compact",
        "name": "Mini Compact",
        "author": "Raghav Govindarajan",
        "license": "MIT",
        "license_url": MIT_URL,
        "source_url": "https://github.com/rghv234/mini.cur",
        "attribution": "Copyright (c) 2024 Raghav Govindarajan (MIT)",
    },
]

BIBATA_ROLE_MAP: dict[str, tuple[str, str]] = {
    "arrow": ("Pointer.cur", "arrow.cur"),
    "help": ("Help.cur", "help.cur"),
    "app_starting": ("Work.ani", "app_starting.ani"),
    "wait": ("Busy.ani", "wait.ani"),
    "crosshair": ("Cross.cur", "crosshair.cur"),
    "ibeam": ("Text.cur", "ibeam.cur"),
    "nw_pen": ("Handwriting.cur", "nw_pen.cur"),
    "no": ("Unavailable.cur", "no.cur"),
    "size_ns": ("Vert.cur", "size_ns.cur"),
    "size_we": ("Horz.cur", "size_we.cur"),
    "size_nwse": ("Dgn1.cur", "size_nwse.cur"),
    "size_nesw": ("Dgn2.cur", "size_nesw.cur"),
    "size_all": ("Move.cur", "size_all.cur"),
    "up_arrow": ("Alternate.cur", "up_arrow.cur"),
    "hand": ("Link.cur", "hand.cur"),
    "pin": ("Pin.cur", "pin.cur"),
    "person": ("Person.cur", "person.cur"),
}

THEME_SPECS: list[dict[str, Any]] = [
    {
        "id": "abyfjorden_night",
        "name": "Abyfjorden Night",
        "theme_mode": "dark",
        "accent_rgb": 0x5B94CE,
        "box_rgb": 0x151922,
        "opacity": 0.86,
        "bg_rgb": 0x0C1018,
        "wallpaper_id": "abyfjorden_milky_way",
        "cursor_pack_id": "bibata_modern_classic",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
    {
        "id": "katterjakk_aurora",
        "name": "Katterjakk Aurora",
        "theme_mode": "dark",
        "accent_rgb": 0x38BDF8,
        "box_rgb": 0x111A22,
        "opacity": 0.85,
        "bg_rgb": 0x0B1319,
        "wallpaper_id": "katterjakk_aurora",
        "cursor_pack_id": "aero_modern_dark",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
    {
        "id": "quebec_dusk",
        "name": "Quebec Dusk",
        "theme_mode": "dark",
        "accent_rgb": 0xD99B52,
        "box_rgb": 0x1C1921,
        "opacity": 0.86,
        "bg_rgb": 0x141219,
        "wallpaper_id": "quebec_dusk",
        "cursor_pack_id": "bibata_modern_classic",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
    {
        "id": "winter_mist",
        "name": "Winter Mist",
        "theme_mode": "light",
        "accent_rgb": 0x2B5E8E,
        "box_rgb": 0xF4F7FA,
        "opacity": 0.90,
        "bg_rgb": 0xE5ECF2,
        "wallpaper_id": "winter_fog",
        "cursor_pack_id": "bibata_modern_ice",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
    {
        "id": "cottonwood_daylight",
        "name": "Cottonwood Daylight",
        "theme_mode": "light",
        "accent_rgb": 0x2563EB,
        "box_rgb": 0xF8FAFC,
        "opacity": 0.88,
        "bg_rgb": 0xE2E8F0,
        "wallpaper_id": "little_cottonwood",
        "cursor_pack_id": "aero_modern_light",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
    {
        "id": "monolith_studio",
        "name": "Monolith Studio",
        "theme_mode": "dark",
        "accent_rgb": 0x94A3B8,
        "box_rgb": 0x18191C,
        "opacity": 0.88,
        "bg_rgb": 0x0E0F12,
        "wallpaper_id": "taroko_gorge",
        "cursor_pack_id": "modern_inverted",
        "license": "CC0-1.0 AND MIT",
        "license_url": MIT_URL,
    },
]

PREVIEW_ROLES = ["arrow", "hand", "ibeam", "wait", "crosshair", "size_nwse"]


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def fetch_cached(url: str, cache_name: str) -> bytes:
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    cached = CACHE_DIR / cache_name
    if cached.is_file() and cached.stat().st_size > 0:
        return cached.read_bytes()
    last_err: Exception | None = None
    for attempt in range(4):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=60) as resp:
                data = resp.read()
            cached.write_bytes(data)
            return data
        except (urllib.error.URLError, TimeoutError) as exc:
            last_err = exc
            wait = 2.0 * (attempt + 1)
            print(f"  retry {attempt + 1} for {cache_name} ({exc}); sleeping {wait:.0f}s")
            time.sleep(wait)
    raise RuntimeError(f"Failed to fetch {url}: {last_err}")


def render_win32_cursor_rgba(cur_path: Path, size: int = 48) -> Image.Image:
    """Renders a real .cur or .ani file via Win32 LoadCursorFromFileW + DrawIconEx."""
    if sys.platform != "win32":
        raise RuntimeError("Cursor preview rendering requires Windows Win32 APIs")

    user32 = ctypes.windll.user32
    gdi32 = ctypes.windll.gdi32
    user32.LoadCursorFromFileW.argtypes = [ctypes.c_wchar_p]
    user32.LoadCursorFromFileW.restype = ctypes.c_void_p
    user32.DrawIconEx.argtypes = [
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_uint,
        ctypes.c_void_p,
        ctypes.c_uint,
    ]
    user32.DrawIconEx.restype = ctypes.c_int
    user32.DestroyCursor.argtypes = [ctypes.c_void_p]
    gdi32.CreateCompatibleDC.argtypes = [ctypes.c_void_p]
    gdi32.CreateCompatibleDC.restype = ctypes.c_void_p
    gdi32.DeleteDC.argtypes = [ctypes.c_void_p]
    gdi32.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    gdi32.SelectObject.restype = ctypes.c_void_p
    gdi32.DeleteObject.argtypes = [ctypes.c_void_p]
    gdi32.CreateDIBSection.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.POINTER(ctypes.c_void_p),
        ctypes.c_void_p,
        ctypes.c_uint,
    ]
    gdi32.CreateDIBSection.restype = ctypes.c_void_p

    class BITMAPINFOHEADER(ctypes.Structure):
        _fields_ = [
            ("biSize", ctypes.c_uint32),
            ("biWidth", ctypes.c_int32),
            ("biHeight", ctypes.c_int32),
            ("biPlanes", ctypes.c_uint16),
            ("biBitCount", ctypes.c_uint16),
            ("biCompression", ctypes.c_uint32),
            ("biSizeImage", ctypes.c_uint32),
            ("biXPelsPerMeter", ctypes.c_int32),
            ("biYPelsPerMeter", ctypes.c_int32),
            ("biClrUsed", ctypes.c_uint32),
            ("biClrImportant", ctypes.c_uint32),
        ]

    hcur = user32.LoadCursorFromFileW(str(cur_path))
    if not hcur:
        raise RuntimeError(f"LoadCursorFromFileW failed for {cur_path}")

    def draw_on(fill: int) -> bytes:
        dc = gdi32.CreateCompatibleDC(None)
        bmi = BITMAPINFOHEADER()
        bmi.biSize = ctypes.sizeof(BITMAPINFOHEADER)
        bmi.biWidth = size
        bmi.biHeight = -size
        bmi.biPlanes = 1
        bmi.biBitCount = 32
        bmi.biCompression = 0
        bits = ctypes.c_void_p()
        hbmp = gdi32.CreateDIBSection(dc, ctypes.byref(bmi), 0, ctypes.byref(bits), None, 0)
        old = gdi32.SelectObject(dc, hbmp)
        nbytes = size * size * 4
        buf = (ctypes.c_ubyte * nbytes).from_address(bits.value)
        row = bytes([fill, fill, fill, 255]) * (size * size)
        ctypes.memmove(bits.value, row, nbytes)
        user32.DrawIconEx(dc, 0, 0, hcur, size, size, 0, None, 0x0003)  # DI_NORMAL
        gdi32.GdiFlush()
        out = bytes(buf)
        gdi32.SelectObject(dc, old)
        gdi32.DeleteObject(hbmp)
        gdi32.DeleteDC(dc)
        return out

    try:
        blk = draw_on(0)
        wht = draw_on(255)
    finally:
        user32.DestroyCursor(hcur)

    rgba = bytearray(size * size * 4)
    for i in range(0, size * size * 4, 4):
        db = wht[i] - blk[i]
        dg = wht[i + 1] - blk[i + 1]
        dr = wht[i + 2] - blk[i + 2]
        if db < -32 and dg < -32 and dr < -32:
            rgba[i] = 225
            rgba[i + 1] = 232
            rgba[i + 2] = 240
            rgba[i + 3] = 240
        else:
            alpha = max(0, min(255, 255 - max(0, min(255, min(db, dg, dr)))))
            if alpha > 0:
                r = min(255, round(blk[i + 2] * 255 / alpha))
                g = min(255, round(blk[i + 1] * 255 / alpha))
                b = min(255, round(blk[i] * 255 / alpha))
            else:
                r = g = b = 0
            rgba[i] = r
            rgba[i + 1] = g
            rgba[i + 2] = b
            rgba[i + 3] = alpha
    return Image.frombytes("RGBA", (size, size), bytes(rgba))


def build_cursor_preview_strip(pack_dir: Path, roles: dict[str, str], out_webp: Path) -> None:
    """Composites 6 real rendered cursor roles onto a clean dual-tone preview strip (480x96)."""
    w, h = 480, 96
    canvas = Image.new("RGBA", (w, h), (25, 28, 34, 255))
    # Right half light neutral surface so both dark and light cursor packs remain crisp
    light_half = Image.new("RGBA", (w // 2, h), (236, 240, 245, 255))
    canvas.paste(light_half, (w // 2, 0))
    # 1px architectural divider between dark and light preview halves
    divider = Image.new("RGBA", (1, h), (120, 130, 145, 110))
    canvas.alpha_composite(divider, (w // 2, 0))

    slot_w = w // len(PREVIEW_ROLES)
    for idx, role in enumerate(PREVIEW_ROLES):
        rel = roles[role]
        sprite = render_win32_cursor_rgba(pack_dir / rel, 48)
        cx = idx * slot_w + (slot_w - 48) // 2
        cy = (h - 48) // 2
        canvas.alpha_composite(sprite, (cx, cy))

    canvas.convert("RGB").save(out_webp, format="WEBP", quality=90, method=6)


def parse_pack_toml_roles(pack_toml: Path) -> dict[str, str]:
    roles: dict[str, str] = {}
    in_roles = False
    for raw_line in pack_toml.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line == "[roles]":
            in_roles = True
            continue
        if line.startswith("["):
            in_roles = False
            continue
        if in_roles and "=" in line:
            k, v = line.split("=", 1)
            roles[k.strip()] = v.strip().strip('"')
    return roles


def compute_cursor_pack_digest(pack_dir: Path, roles: dict[str, str]) -> str:
    """Matches Rust `asset_library_verify::compute_cursor_pack_digest` byte-for-byte."""
    rel_files = {"pack.toml"}
    if (pack_dir / "LICENSE").is_file():
        rel_files.add("LICENSE")
    rel_files.update(roles.values())
    buf = bytearray()
    for rel in sorted(rel_files):
        data = (pack_dir / rel).read_bytes()
        buf.extend(rel.encode("utf-8"))
        buf.append(0x0A)
        buf.extend(str(len(data)).encode("ascii"))
        buf.append(0x0A)
        buf.extend(data)
        buf.append(0x0A)
    return sha256_bytes(bytes(buf))


def ensure_licenses() -> bytes:
    lic_dir = ASSETS_DIR / "licenses"
    lic_dir.mkdir(parents=True, exist_ok=True)
    old_cc0 = ASSETS_DIR / "wallpapers" / "LICENSE-CC0-1.0.txt"
    cc0_dst = lic_dir / "CC0-1.0.txt"
    if old_cc0.is_file() and not cc0_dst.is_file():
        shutil.copy2(old_cc0, cc0_dst)
    elif not cc0_dst.is_file():
        cc0_text = fetch_cached(
            "https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt",
            "CC0-1.0.txt",
        )
        cc0_dst.write_bytes(cc0_text)

    mit_src = REPO_ROOT / "LICENSE-MIT"
    mit_dst = lic_dir / "MIT.txt"
    if mit_src.is_file():
        shutil.copy2(mit_src, mit_dst)

    gpl_bytes = fetch_cached(BIBATA_LICENSE_URL, f"Bibata-{BIBATA_TAG}-LICENSE.txt")
    (lic_dir / "GPL-3.0.txt").write_bytes(gpl_bytes)
    return gpl_bytes


def fetch_wallpapers() -> list[dict[str, Any]]:
    wp_dir = ASSETS_DIR / "wallpapers"
    thumbs_dir = wp_dir / "thumbs"
    wp_dir.mkdir(parents=True, exist_ok=True)
    thumbs_dir.mkdir(parents=True, exist_ok=True)

    for slop in LEGACY_SLOP_WALLPAPERS:
        p = wp_dir / slop
        if p.is_file():
            p.unlink()

    entries: list[dict[str, Any]] = []
    for spec in WALLPAPER_SPECS:
        print(f"[wallpaper] {spec.id} ({spec.author})...")
        raw = fetch_cached(spec.upload_url, f"wp_{spec.id}.jpg")
        with Image.open(io.BytesIO(raw)) as img:
            img = ImageOps.exif_transpose(img).convert("RGB")
            fitted = ImageOps.fit(img, spec.target_size, method=Image.Resampling.LANCZOS)
            out_file = wp_dir / f"{spec.id}.webp"
            fitted.save(out_file, format="WEBP", quality=84, method=6)
            thumb = ImageOps.fit(fitted, (480, 270), method=Image.Resampling.LANCZOS)
            out_thumb = thumbs_dir / f"{spec.id}.webp"
            thumb.save(out_thumb, format="WEBP", quality=82, method=6)
            w, h = fitted.size

        entry: dict[str, Any] = {
            "id": spec.id,
            "title": spec.title,
            "file": f"{spec.id}.webp",
            "thumb": f"thumbs/{spec.id}.webp",
            "source_url": f"https://commons.wikimedia.org/wiki/{spec.commons_file}",
            "author": spec.author,
            "license": "CC0-1.0",
            "license_url": CC0_URL,
            "attribution": f"{spec.title} by {spec.author}, Wikimedia Commons (CC0-1.0)",
            "sha256": sha256_file(out_file),
            "thumb_sha256": sha256_file(out_thumb),
            "width": w,
            "height": h,
            "tone": spec.tone,
            "pair_id": spec.pair_id,
        }
        entries.append(entry)

    manifest = {
        "schema_version": 1,
        "category": "wallpapers",
        "catalog_version": CATALOG_VERSION,
        "published_at_epoch": PUBLISHED_AT_EPOCH,
        "entries": entries,
    }
    (wp_dir / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=True) + "\n",
        encoding="utf-8",
    )
    return entries


def write_pack_toml(pack_dir: Path, spec: dict[str, Any], roles: dict[str, str]) -> None:
    lines = [
        "schema_version = 1",
        f'id = "{spec["id"]}"',
        f'name = "{spec["name"]}"',
        f'author = "{spec["author"]}"',
        f'license = "{spec["license"]}"',
        "",
        "[roles]",
    ]
    for role in sorted(roles):
        lines.append(f'{role} = "{roles[role]}"')
    (pack_dir / "pack.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")


def fetch_cursors(gpl_license_bytes: bytes) -> list[dict[str, Any]]:
    cur_root = ASSETS_DIR / "cursors"
    cur_root.mkdir(parents=True, exist_ok=True)
    for dropped in DROPPED_CURSOR_PACKS:
        d = cur_root / dropped
        if d.is_dir():
            shutil.rmtree(d)

    entries: list[dict[str, Any]] = []
    for spec in CURSOR_PACK_SPECS:
        pack_dir = cur_root / spec["id"]
        if "bibata_prefix" in spec:
            print(f"[cursor] fetching {spec['id']} ({BIBATA_TAG})...")
            zip_bytes = fetch_cached(spec["source_url"], f"{spec['id']}_{BIBATA_TAG}.zip")
            if pack_dir.is_dir():
                shutil.rmtree(pack_dir)
            pack_dir.mkdir(parents=True, exist_ok=True)
            prefix = spec["bibata_prefix"]
            roles: dict[str, str] = {}
            with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
                for role, (upstream_name, dst_name) in BIBATA_ROLE_MAP.items():
                    data = zf.read(prefix + upstream_name)
                    (pack_dir / dst_name).write_bytes(data)
                    roles[role] = dst_name
            (pack_dir / "LICENSE").write_bytes(gpl_license_bytes)
            write_pack_toml(pack_dir, spec, roles)
        else:
            print(f"[cursor] verifying MIT pack {spec['id']}...")
            roles = parse_pack_toml_roles(pack_dir / "pack.toml")

        preview_file = pack_dir / "preview.webp"
        build_cursor_preview_strip(pack_dir, roles, preview_file)
        digest = compute_cursor_pack_digest(pack_dir, roles)
        entries.append(
            {
                "id": spec["id"],
                "name": spec["name"],
                "dir": spec["id"],
                "preview": f"{spec['id']}/preview.webp",
                "source_url": spec["source_url"],
                "author": spec["author"],
                "license": spec["license"],
                "license_url": spec["license_url"],
                "attribution": spec["attribution"],
                "sha256": digest,
                "preview_sha256": sha256_file(preview_file),
                "role_count": len(roles),
            }
        )

    manifest = {
        "schema_version": 1,
        "category": "cursors",
        "catalog_version": CATALOG_VERSION,
        "published_at_epoch": PUBLISHED_AT_EPOCH,
        "entries": entries,
    }
    (cur_root / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=True) + "\n",
        encoding="utf-8",
    )
    return entries


def build_theme_manifest_toml(spec: dict[str, Any], wp_rel: str) -> str:
    lines = [
        "schema_version = 1",
        f'id = "{spec["id"]}"',
        f'name = "{spec["name"]}"',
        'author = "Deskr Curated Starter Pack"',
        f'license = "{spec["license"]}"',
        f'theme_mode = "{spec["theme_mode"]}"',
        "use_system_accent = false",
        f'accent_rgb = {spec["accent_rgb"]}',
        "frosted_glass_enabled = true",
        'wallpaper_fit = "fill"',
        f'wallpaper_bg_rgb = {spec["bg_rgb"]}',
        f'wallpaper_entry = "{wp_rel}"',
        "cursor_enabled = true",
        f'cursor_pack_id = "{spec["cursor_pack_id"]}"',
        "cursor_size_px = 32",
        "cursor_pack_files = []",
        'preview_entry = "preview.webp"',
        "",
        "[box_appearance]",
        'title_visibility = "Always"',
        f'opacity = {spec["opacity"]}',
        "away_opacity = 0.45",
        f'color_rgb = {spec["box_rgb"]}',
        'title_font_family = "Segoe UI Variable"',
        "title_font_size_dip = 14.0",
    ]
    return "\n".join(lines) + "\n"


def write_deterministic_stored_zip(out_path: Path, files: dict[str, bytes]) -> None:
    with zipfile.ZipFile(out_path, "w", compression=zipfile.ZIP_STORED) as zf:
        for rel in sorted(files):
            zi = zipfile.ZipInfo(filename=rel, date_time=(2025, 12, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_STORED
            zi.external_attr = 0
            zf.writestr(zi, files[rel])


def build_themes() -> list[dict[str, Any]]:
    themes_dir = ASSETS_DIR / "themes"
    thumbs_dir = themes_dir / "thumbs"
    themes_dir.mkdir(parents=True, exist_ok=True)
    thumbs_dir.mkdir(parents=True, exist_ok=True)

    entries: list[dict[str, Any]] = []
    for spec in THEME_SPECS:
        print(f"[theme] building {spec['id']}.deskrtheme...")
        wp_id = spec["wallpaper_id"]
        wp_rel = f"wallpapers/{wp_id}.webp"
        wp_src = ASSETS_DIR / "wallpapers" / f"{wp_id}.webp"
        thumb_src = ASSETS_DIR / "wallpapers" / "thumbs" / f"{wp_id}.webp"
        thumb_dst = thumbs_dir / f"{spec['id']}.webp"
        shutil.copy2(thumb_src, thumb_dst)

        manifest_toml = build_theme_manifest_toml(spec, wp_rel)
        bundle_path = themes_dir / f"{spec['id']}.deskrtheme"
        write_deterministic_stored_zip(
            bundle_path,
            {
                "manifest.toml": manifest_toml.encode("utf-8"),
                "preview.webp": thumb_dst.read_bytes(),
                wp_rel: wp_src.read_bytes(),
            },
        )
        entries.append(
            {
                "id": spec["id"],
                "name": spec["name"],
                "file": f"{spec['id']}.deskrtheme",
                "thumb": f"thumbs/{spec['id']}.webp",
                "source_url": "https://github.com/mohamedx500/deskr",
                "author": "Deskr Curated Starter Pack",
                "license": spec["license"],
                "license_url": spec["license_url"],
                "attribution": f"Pairs CC0-1.0 wallpaper ({wp_id}) with external cursor pack ({spec['cursor_pack_id']})",
                "sha256": sha256_file(bundle_path),
                "thumb_sha256": sha256_file(thumb_dst),
                "wallpaper_id": wp_id,
                "cursor_pack_id": spec["cursor_pack_id"],
                "theme_mode": spec["theme_mode"],
            }
        )

    manifest = {
        "schema_version": 1,
        "category": "themes",
        "catalog_version": CATALOG_VERSION,
        "published_at_epoch": PUBLISHED_AT_EPOCH,
        "entries": entries,
    }
    (themes_dir / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=True) + "\n",
        encoding="utf-8",
    )
    return entries


def write_third_party_md(
    wallpapers: list[dict[str, Any]],
    cursors: list[dict[str, Any]],
    themes: list[dict[str, Any]],
) -> None:
    lines = [
        "# Third-Party Open-Source Assets Attribution",
        "",
        "All bundled starter visual assets live in the external read-only `assets/` directory beside `deskr.exe` (never embedded in the binary). Writable user imports and future downloads are stored separately in `%LOCALAPPDATA%\\deskr\\assets\\` (or `<exe_dir>\\data\\assets\\` in portable mode).",
        "",
        "Full SPDX license texts are preserved in `assets/licenses/` (`CC0-1.0.txt`, `MIT.txt`, `GPL-3.0.txt`).",
        "",
        "## 1. Cursor Packs (`assets/cursors/`)",
        "",
        "- **MIT packs** (`aero_modern_dark`, `aero_modern_light`, `modern_inverted`, `mini_compact`) are permissively licensed.",
        f"- **Bibata Modern Classic & Ice (`{BIBATA_TAG}`)** are licensed under **`GPL-3.0`** and distributed strictly as standalone external data packs (mere aggregation alongside `deskr.exe`, never linked into or embedded inside `deskr.exe`), preserving the verbatim upstream `LICENSE` and source release attribution ({BIBATA_RELEASE_URL}).",
        "",
        "| Pack ID | Display Name | Author | License | Roles | Upstream Source |",
        "|---|---|---|---|---|---|",
    ]
    for c in cursors:
        lines.append(
            f"| `{c['id']}` | {c['name']} | {c['author']} | `{c['license']}` | {c['role_count']} | {c['source_url']} |"
        )
    lines.extend(
        [
            "",
            "## 2. Photographic Wallpapers (`assets/wallpapers/`)",
            "",
            "All starter wallpapers are direct-upload Wikimedia Commons photographs dedicated under **Creative Commons CC0 1.0 Universal (`CC0-1.0`)**, transcoded to 16:9 WebP (`2560x1440`) with pre-generated `480x270` WebP thumbnails.",
            "",
            "| ID | Title | Author | License | Resolution | Upstream Source |",
            "|---|---|---|---|---|---|",
        ]
    )
    for w in wallpapers:
        lines.append(
            f"| `{w['id']}` | {w['title']} | {w['author']} | `{w['license']}` | `{w['width']}x{w['height']}` | {w['source_url']} |"
        )
    lines.extend(
        [
            "",
            "## 3. Curated Starter Theme Bundles (`assets/themes/`)",
            "",
            "| Theme ID | Display Name | Mode | Wallpaper | Cursor Pack | License |",
            "|---|---|---|---|---|---|",
        ]
    )
    for t in themes:
        lines.append(
            f"| `{t['id']}` | {t['name']} | `{t['theme_mode']}` | `{t['wallpaper_id']}` | `{t['cursor_pack_id']}` | `{t['license']}` |"
        )
    (ASSETS_DIR / "THIRD_PARTY_ASSETS.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def write_pins() -> dict[str, str]:
    pins = {
        "STARTER_WALLPAPER_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "wallpapers" / "manifest.json"),
        "STARTER_CURSOR_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "cursors" / "manifest.json"),
        "STARTER_THEME_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "themes" / "manifest.json"),
    }
    text = PINS_RS.read_text(encoding="utf-8")
    for const_name, digest in pins.items():
        pattern = rf'(pub const {const_name}: &str =\s*\n\s*")([0-9a-fA-F]{{64}})(";)'
        updated, count = re.subn(pattern, rf"\g<1>{digest}\g<3>", text)
        if count != 1:
            raise RuntimeError(f"Failed to update {const_name} in {PINS_RS}")
        text = updated
    PINS_RS.write_text(text, encoding="utf-8")
    print("[pins] updated crates/core/src/asset_pins.rs")
    for k, v in pins.items():
        print(f"  {k} = {v}")
    return pins


def verify_cursor_binary(path: Path) -> None:
    raw = path.read_bytes()
    if not (12 <= len(raw) <= 4 * 1024 * 1024):
        raise ValueError(f"{path}: size {len(raw)} out of bounds")
    if raw.startswith(b"RIFF"):
        if raw[8:12] != b"ACON":
            raise ValueError(f"{path}: RIFF file is not ACON .ani")
    else:
        reserved, id_type, count = struct.unpack_from("<HHH", raw, 0)
        if reserved != 0 or id_type != 2 or not (1 <= count <= 64):
            raise ValueError(f"{path}: invalid .cur ICONDIR header")


def verify_all() -> None:
    pins_text = PINS_RS.read_text(encoding="utf-8")
    for category, const_name in [
        ("wallpapers", "STARTER_WALLPAPER_MANIFEST_SHA256"),
        ("cursors", "STARTER_CURSOR_MANIFEST_SHA256"),
        ("themes", "STARTER_THEME_MANIFEST_SHA256"),
    ]:
        mpath = ASSETS_DIR / category / "manifest.json"
        actual = sha256_file(mpath)
        m = re.search(rf'pub const {const_name}: &str =\s*\n\s*"([0-9a-fA-F]{{64}})";', pins_text)
        if not m or m.group(1).lower() != actual:
            raise RuntimeError(f"Pin mismatch for {category}: expected {m.group(1) if m else None}, got {actual}")

    # Verify wallpapers
    wp_manifest = json.loads((ASSETS_DIR / "wallpapers" / "manifest.json").read_text(encoding="utf-8"))
    for e in wp_manifest["entries"]:
        fp = ASSETS_DIR / "wallpapers" / e["file"]
        tp = ASSETS_DIR / "wallpapers" / e["thumb"]
        assert sha256_file(fp) == e["sha256"], f"wallpaper hash mismatch: {e['id']}"
        assert sha256_file(tp) == e["thumb_sha256"], f"thumb hash mismatch: {e['id']}"
        assert fp.stat().st_size <= 12 * 1024 * 1024
        with Image.open(fp) as im:
            assert im.format == "WEBP"
            assert im.size == (e["width"], e["height"])
            assert im.width <= 8192 and im.height <= 8192 and im.width * im.height <= 64_000_000
        with Image.open(tp) as im:
            assert im.format == "WEBP" and im.size == (480, 270)

    # Verify cursors
    cur_manifest = json.loads((ASSETS_DIR / "cursors" / "manifest.json").read_text(encoding="utf-8"))
    for e in cur_manifest["entries"]:
        pdir = ASSETS_DIR / "cursors" / e["dir"]
        assert (pdir / "LICENSE").is_file(), f"missing LICENSE in {e['id']}"
        roles = parse_pack_toml_roles(pdir / "pack.toml")
        assert len(roles) == e["role_count"] == 17, f"expected 17 roles in {e['id']}"
        for rel in roles.values():
            verify_cursor_binary(pdir / rel)
        assert compute_cursor_pack_digest(pdir, roles) == e["sha256"], f"pack digest mismatch: {e['id']}"
        prev = ASSETS_DIR / "cursors" / e["preview"]
        assert sha256_file(prev) == e["preview_sha256"], f"preview hash mismatch: {e['id']}"
        with Image.open(prev) as im:
            assert im.format == "WEBP"

    # Verify themes
    th_manifest = json.loads((ASSETS_DIR / "themes" / "manifest.json").read_text(encoding="utf-8"))
    for e in th_manifest["entries"]:
        bp = ASSETS_DIR / "themes" / e["file"]
        tp = ASSETS_DIR / "themes" / e["thumb"]
        assert sha256_file(bp) == e["sha256"], f"theme hash mismatch: {e['id']}"
        assert sha256_file(tp) == e["thumb_sha256"], f"theme thumb hash mismatch: {e['id']}"
        with zipfile.ZipFile(bp) as zf:
            names = set(zf.namelist())
            assert "manifest.toml" in names and "preview.webp" in names
            for info in zf.infolist():
                assert info.compress_type == zipfile.ZIP_STORED

    for lic in ["CC0-1.0.txt", "MIT.txt", "GPL-3.0.txt"]:
        assert (ASSETS_DIR / "licenses" / lic).is_file(), f"missing license {lic}"

    total_bytes = sum(p.stat().st_size for p in ASSETS_DIR.rglob("*") if p.is_file())
    print(
        f"[verify] OK: {len(wp_manifest['entries'])} wallpapers, "
        f"{len(cur_manifest['entries'])} cursor packs, "
        f"{len(th_manifest['entries'])} themes, "
        f"total assets/ footprint = {total_bytes / (1024 * 1024):.2f} MiB"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Fetch, build, pin, and verify Deskr external assets.")
    parser.add_argument("--fetch", action="store_true", help="Fetch and rebuild external starter assets")
    parser.add_argument("--write-pins", action="store_true", help="Update SHA-256 pins in asset_pins.rs")
    parser.add_argument("--verify", action="store_true", help="Verify all assets, hashes, formats, and pins")
    args = parser.parse_args()
    if not (args.fetch or args.write_pins or args.verify):
        parser.print_help()
        return 2

    if args.fetch:
        gpl = ensure_licenses()
        wallpapers = fetch_wallpapers()
        cursors = fetch_cursors(gpl)
        themes = build_themes()
        write_third_party_md(wallpapers, cursors, themes)
    if args.write_pins:
        write_pins()
    if args.verify:
        verify_all()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
