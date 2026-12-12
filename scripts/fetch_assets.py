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
import re
import shutil
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
import zipfile
from pathlib import Path
from typing import Any

from PIL import Image, ImageOps

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from asset_catalog_specs import (  # noqa: E402
    BIBATA_LICENSE_URL,
    BIBATA_TAG,
    CURSOR_PACK_SPECS,
    FUL1E5_ROLE_CANDIDATES,
    LIVE_WALLPAPER_SPECS,
    ONLINE_CATALOG_SPECS,
    PURGED_WALLPAPERS,
    THEME_SPECS,
    WALLPAPER_SPECS,
)

REPO_ROOT = SCRIPT_DIR.parent
ASSETS_DIR = REPO_ROOT / "assets"
CACHE_DIR = REPO_ROOT / "target" / "asset_fetch_cache"
PINS_RS = REPO_ROOT / "crates" / "core" / "src" / "asset_pins.rs"

USER_AGENT = "DeskrAssetFetcher/2.0 (+https://github.com/mohamedx500/deskr)"
CATALOG_VERSION = 2
PUBLISHED_AT_EPOCH = 1764633600  # 2025-12-02T00:00:00Z deterministic stamp

DROPPED_CURSOR_PACKS = [
    "modern_v2_dark",
    "modern_v2_light",
    "modern_inverted_notail",
    "modern_inverted_detached",
]
PREVIEW_ROLES = ["arrow", "hand", "ibeam", "wait", "crosshair", "size_nwse"]
MAX_IMAGE_FILE_BYTES = 24 * 1024 * 1024
MAX_LIVE_VIDEO_BYTES = 50 * 1024 * 1024


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def quality_tier_for_dims(width: int, height: int) -> str:
    if width >= 3840 or height >= 2160:
        return "4K"
    if width >= 2560 or height >= 1440:
        return "1440p"
    return "1080p"


def fetch_cached_path(url: str, cache_rel: str) -> Path:
    cached = CACHE_DIR / cache_rel
    cached.parent.mkdir(parents=True, exist_ok=True)
    if cached.is_file() and cached.stat().st_size > 0:
        return cached
    last_err: Exception | None = None
    for attempt in range(6):
        try:
            if "wikimedia.org" in url:
                time.sleep(0.25)
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=90) as resp:
                status = getattr(resp, "status", 200)
                if status != 200:
                    raise RuntimeError(f"HTTP {status}")
                tmp = cached.with_suffix(cached.suffix + ".part")
                with tmp.open("wb") as out:
                    shutil.copyfileobj(resp, out, length=65536)
                tmp.replace(cached)
            return cached
        except urllib.error.HTTPError as exc:
            last_err = exc
            retry_after = exc.headers.get("Retry-After") if exc.headers else None
            if retry_after and retry_after.isdigit():
                wait = min(60.0, float(int(retry_after)) + 1.0)
            elif exc.code == 429:
                wait = min(45.0, 5.0 * (2**attempt))
            else:
                wait = 2.0 * (attempt + 1)
            print(f"  retry {attempt + 1} for {cache_rel} ({exc}); sleeping {wait:.0f}s")
            time.sleep(wait)
        except (urllib.error.URLError, TimeoutError, RuntimeError) as exc:
            last_err = exc
            wait = 2.0 * (attempt + 1)
            print(f"  retry {attempt + 1} for {cache_rel} ({exc}); sleeping {wait:.0f}s")
            time.sleep(wait)
    raise RuntimeError(f"Failed to fetch {url}: {last_err}")


def fetch_cached(url: str, cache_rel: str) -> bytes:
    return fetch_cached_path(url, cache_rel).read_bytes()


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
        user32.DrawIconEx(dc, 0, 0, hcur, size, size, 0, None, 0x0003)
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
    canvas = Image.new("RGBA", (w, h), (19, 22, 28, 255))
    light_half = Image.new("RGBA", (w // 2, h), (236, 240, 245, 255))
    canvas.paste(light_half, (w // 2, 0))
    divider = Image.new("RGBA", (1, h), (120, 130, 145, 110))
    canvas.alpha_composite(divider, (w // 2, 0))

    slot_w = w // len(PREVIEW_ROLES)
    for idx, role in enumerate(PREVIEW_ROLES):
        rel = roles[role]
        sprite = render_win32_cursor_rgba(pack_dir / rel, 48)
        cx = idx * slot_w + (slot_w - 48) // 2
        cy = (h - 48) // 2
        canvas.alpha_composite(sprite, (cx, cy))

    out_webp.parent.mkdir(parents=True, exist_ok=True)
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
    cc0_dst = lic_dir / "CC0-1.0.txt"
    if not cc0_dst.is_file():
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

    keep_files = {f"{s.id}.webp" for s in WALLPAPER_SPECS}
    for slop in PURGED_WALLPAPERS:
        for candidate in (wp_dir / slop, thumbs_dir / slop):
            if candidate.is_file():
                candidate.unlink()
    for existing in list(wp_dir.glob("*.webp")):
        if existing.name not in keep_files:
            existing.unlink()
    for existing in list(thumbs_dir.glob("*.webp")):
        if existing.name not in keep_files:
            existing.unlink()

    entries: list[dict[str, Any]] = []
    for spec in WALLPAPER_SPECS:
        print(f"[wallpaper] {spec.id} ({spec.target_size[0]}x{spec.target_size[1]}, {spec.category})...")
        ext = ".png" if spec.upload_url.lower().endswith(".png") else ".jpg"
        raw_path = fetch_cached_path(spec.upload_url, f"wp_{spec.id}{ext}")
        with Image.open(raw_path) as img:
            img = ImageOps.exif_transpose(img).convert("RGB")
            # Never upscale beyond source resolution; clamp to target 16:9 tier
            tw, th = spec.target_size
            if img.width < tw:
                tw, th = (2560, 1440) if img.width >= 2560 else (1920, 1080)
            fitted = ImageOps.fit(img, (tw, th), method=Image.Resampling.LANCZOS)
            out_file = wp_dir / f"{spec.id}.webp"
            fitted.save(out_file, format="WEBP", quality=92, method=6)
            thumb = ImageOps.fit(fitted, (480, 270), method=Image.Resampling.LANCZOS)
            out_thumb = thumbs_dir / f"{spec.id}.webp"
            thumb.save(out_thumb, format="WEBP", quality=86, method=6)
            w, h = fitted.size

        entries.append(
            {
                "id": spec.id,
                "title": spec.title,
                "file": f"{spec.id}.webp",
                "thumb": f"thumbs/{spec.id}.webp",
                "source_url": spec.source_url,
                "author": spec.author,
                "license": spec.license,
                "license_url": spec.license_url,
                "attribution": f"{spec.title} by {spec.author} ({spec.license})",
                "sha256": sha256_file(out_file),
                "thumb_sha256": sha256_file(out_thumb),
                "width": w,
                "height": h,
                "tone": spec.tone,
                "category": spec.category,
                "quality_tier": quality_tier_for_dims(w, h),
                "pair_id": spec.pair_id,
            }
        )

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
        newline="\n",
    )
    return entries


def probe_video_duration(path: Path) -> float:
    out = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(path),
        ],
        text=True,
    ).strip()
    return float(out)


def transcode_seamless_loop(
    src: Path, dst_mp4: Path, start_sec: float, clip_secs: float, fade_secs: float, crf: int
) -> tuple[int, int, int, int]:
    """Transcodes a hardware-friendly 1920x1080 30fps H.264 seamless crossfaded loop with zero audio."""
    dur = probe_video_duration(src)
    safe_start = min(start_sec, max(0.0, dur - 4.0))
    avail = max(3.5, dur - safe_start)
    seg = min(clip_secs, avail)
    fade = min(fade_secs, max(0.5, seg * 0.2))
    body_dur = max(2.0, seg - fade)

    # Seamless crossfade loop: split [0..seg] into head [0..fade] and main [fade..seg],
    # then crossfade tail of main into head so frame 0 == frame N seamlessly!
    scale = (
        "scale=1920:1080:force_original_aspect_ratio=increase,"
        "crop=1920:1080,fps=30,format=yuv420p"
    )
    filt = (
        f"[0:v]{scale},split=2[v1][v2];"
        f"[v1]trim=start=0:duration={fade:.3f},setpts=PTS-STARTPTS[head];"
        f"[v2]trim=start={fade:.3f}:duration={body_dur:.3f},setpts=PTS-STARTPTS[body];"
        f"[body][head]xfade=transition=fade:duration={fade:.3f}:offset={body_dur - fade:.3f},format=yuv420p[out]"
    )
    cmd = [
        "ffmpeg",
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        f"{safe_start:.3f}",
        "-t",
        f"{seg + 0.5:.3f}",
        "-i",
        str(src),
        "-filter_complex",
        filt,
        "-map",
        "[out]",
        "-an",
        "-c:v",
        "libx264",
        "-profile:v",
        "high",
        "-level:v",
        "4.1",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        str(crf),
        "-preset",
        "slow",
        "-g",
        "60",
        "-movflags",
        "+faststart",
        str(dst_mp4),
    ]
    subprocess.run(cmd, check=True)
    final_ms = int(round(probe_video_duration(dst_mp4) * 1000))
    return 1920, 1080, 30, final_ms


def fetch_live_wallpapers() -> list[dict[str, Any]]:
    live_dir = ASSETS_DIR / "live_wallpapers"
    posters_dir = live_dir / "posters"
    thumbs_dir = live_dir / "thumbs"
    live_dir.mkdir(parents=True, exist_ok=True)
    posters_dir.mkdir(parents=True, exist_ok=True)
    thumbs_dir.mkdir(parents=True, exist_ok=True)

    keep_mp4s = {f"{s.id}.mp4" for s in LIVE_WALLPAPER_SPECS}
    for existing in list(live_dir.glob("*.mp4")):
        if existing.name not in keep_mp4s:
            existing.unlink()

    entries: list[dict[str, Any]] = []
    for spec in LIVE_WALLPAPER_SPECS:
        print(f"[live] {spec.id} ({spec.title})...")
        ext = Path(spec.download_url.split("?")[0]).suffix or ".mp4"
        src_path = fetch_cached_path(spec.download_url, f"live_src_{spec.id}{ext}")
        dst_mp4 = live_dir / f"{spec.id}.mp4"
        w, h, fps, dur_ms = transcode_seamless_loop(
            src_path, dst_mp4, spec.start_sec, spec.clip_secs, spec.fade_secs, spec.crf
        )
        # Extract crisp midpoint poster frame from transcoded MP4
        poster_png = CACHE_DIR / f"live_poster_{spec.id}.png"
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                f"{(dur_ms / 1000.0) * 0.35:.3f}",
                "-i",
                str(dst_mp4),
                "-frames:v",
                "1",
                str(poster_png),
            ],
            check=True,
        )
        poster_webp = posters_dir / f"{spec.id}.webp"
        thumb_webp = thumbs_dir / f"{spec.id}.webp"
        with Image.open(poster_png) as pim:
            rgb = pim.convert("RGB")
            rgb.save(poster_webp, format="WEBP", quality=92, method=6)
            ImageOps.fit(rgb, (480, 270), method=Image.Resampling.LANCZOS).save(
                thumb_webp, format="WEBP", quality=86, method=6
            )

        entries.append(
            {
                "id": spec.id,
                "title": spec.title,
                "video_file": f"{spec.id}.mp4",
                "poster": f"posters/{spec.id}.webp",
                "thumb": f"thumbs/{spec.id}.webp",
                "source_url": spec.source_url,
                "author": spec.author,
                "license": spec.license,
                "license_url": spec.license_url,
                "attribution": f"{spec.title} by {spec.author} ({spec.license})",
                "sha256": sha256_file(dst_mp4),
                "poster_sha256": sha256_file(poster_webp),
                "thumb_sha256": sha256_file(thumb_webp),
                "width": w,
                "height": h,
                "fps": fps,
                "duration_ms": dur_ms,
                "file_size_bytes": dst_mp4.stat().st_size,
                "category": spec.category,
                "tone": spec.tone,
                "quality_tier": "Live",
            }
        )

    manifest = {
        "schema_version": 1,
        "category": "live_wallpapers",
        "catalog_version": CATALOG_VERSION,
        "published_at_epoch": PUBLISHED_AT_EPOCH,
        "entries": entries,
    }
    (live_dir / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return entries


def extract_ful1e5_cursor_zip(zip_bytes: bytes, prefix: str, pack_dir: Path) -> dict[str, str]:
    roles: dict[str, str] = {}
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        names = set(zf.namelist())
        for role, (candidates, dst_name) in FUL1E5_ROLE_CANDIDATES.items():
            matched = next((prefix + c for c in candidates if (prefix + c) in names), None)
            if matched is None:
                raise RuntimeError(f"Missing cursor role '{role}' ({candidates}) under '{prefix}'")
            (pack_dir / dst_name).write_bytes(zf.read(matched))
            roles[role] = dst_name
    return roles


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
    (pack_dir / "pack.toml").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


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
        if "zip_prefix" in spec:
            print(f"[cursor] fetching {spec['id']}...")
            zip_bytes = fetch_cached(spec["source_url"], f"cursor_{spec['id']}.zip")
            if pack_dir.is_dir():
                shutil.rmtree(pack_dir)
            pack_dir.mkdir(parents=True, exist_ok=True)
            roles = extract_ful1e5_cursor_zip(zip_bytes, spec["zip_prefix"], pack_dir)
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
        newline="\n",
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
            zi = zipfile.ZipInfo(filename=rel, date_time=(2025, 12, 2, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_STORED
            zi.external_attr = 0
            zf.writestr(zi, files[rel])


def build_themes() -> list[dict[str, Any]]:
    themes_dir = ASSETS_DIR / "themes"
    thumbs_dir = themes_dir / "thumbs"
    themes_dir.mkdir(parents=True, exist_ok=True)
    thumbs_dir.mkdir(parents=True, exist_ok=True)

    keep_bundles = {f"{s['id']}.deskrtheme" for s in THEME_SPECS}
    keep_thumbs = {f"{s['id']}.webp" for s in THEME_SPECS}
    for old in list(themes_dir.glob("*.deskrtheme")):
        if old.name not in keep_bundles:
            old.unlink()
    for old in list(thumbs_dir.glob("*.webp")):
        if old.name not in keep_thumbs:
            old.unlink()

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
                "attribution": f"Pairs {wp_id} with external cursor pack {spec['cursor_pack_id']}",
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
        newline="\n",
    )
    return entries


def build_online_catalog() -> list[dict[str, Any]]:
    cat_dir = ASSETS_DIR / "catalog"
    prev_dir = cat_dir / "previews"
    cat_dir.mkdir(parents=True, exist_ok=True)
    prev_dir.mkdir(parents=True, exist_ok=True)

    entries: list[dict[str, Any]] = []
    for spec in ONLINE_CATALOG_SPECS:
        cid = spec["id"]
        kind = spec["kind"]
        print(f"[online] verifying HTTP-200 & SHA-256 for {cid} ({kind})...")
        cached = fetch_cached_path(spec["download_url"], f"online/{spec['file_name']}")
        fsize = cached.stat().st_size
        digest = sha256_file(cached)
        local_preview: str | None = None

        if kind == "wallpaper":
            if fsize > MAX_IMAGE_FILE_BYTES:
                raise RuntimeError(f"Online wallpaper {cid} exceeds 24 MiB ({fsize} bytes)")
            with Image.open(cached) as im:
                w, h = im.size
                if w > 8192 or h > 8192 or w * h > 64_000_000:
                    raise RuntimeError(f"Online wallpaper {cid} exceeds 8192px/64MP cap: {w}x{h}")
                thumb = ImageOps.fit(ImageOps.exif_transpose(im).convert("RGB"), (480, 270), method=Image.Resampling.LANCZOS)
                pout = prev_dir / f"{cid}.webp"
                thumb.save(pout, format="WEBP", quality=80, method=6)
                local_preview = f"previews/{cid}.webp"
            tier = quality_tier_for_dims(w, h)
        elif kind == "live_wallpaper":
            if fsize > MAX_LIVE_VIDEO_BYTES:
                raise RuntimeError(f"Online live wallpaper {cid} exceeds 50 MiB ({fsize} bytes)")
            verify_mp4_header(cached)
            w, h = spec.get("width", 1280), spec.get("height", 720)
            tier = "Live"
            # Extract crisp midpoint frame directly from verified MP4 so preview is never black
            dur_s = probe_video_duration(cached)
            frame_png = CACHE_DIR / f"online_live_frame_{cid}.png"
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-ss",
                    f"{dur_s * 0.35:.3f}",
                    "-i",
                    str(cached),
                    "-frames:v",
                    "1",
                    str(frame_png),
                ],
                check=True,
            )
            with Image.open(frame_png) as im:
                pout = prev_dir / f"{cid}.webp"
                ImageOps.fit(im.convert("RGB"), (480, 270), method=Image.Resampling.LANCZOS).save(
                    pout, format="WEBP", quality=84, method=6
                )
                local_preview = f"previews/{cid}.webp"
        elif kind == "cursor_pack":
            if fsize > 16 * 1024 * 1024:
                raise RuntimeError(f"Online cursor pack {cid} exceeds 16 MiB ({fsize} bytes)")
            tmp_dir = CACHE_DIR / f"online_cur_tmp_{cid}"
            if tmp_dir.is_dir():
                shutil.rmtree(tmp_dir)
            tmp_dir.mkdir(parents=True, exist_ok=True)
            roles = extract_ful1e5_cursor_zip(cached.read_bytes(), spec["cursor_zip_prefix"], tmp_dir)
            for rel in roles.values():
                verify_cursor_binary(tmp_dir / rel)
            pout = prev_dir / f"{cid}.webp"
            build_cursor_preview_strip(tmp_dir, roles, pout)
            shutil.rmtree(tmp_dir, ignore_errors=True)
            local_preview = f"previews/{cid}.webp"
            w, h = 480, 96
            tier = "HD"
        else:
            raise ValueError(f"Unknown online catalog kind: {kind}")

        entries.append(
            {
                "id": cid,
                "kind": kind,
                "title": spec["title"],
                "category": spec["category"],
                "quality_tier": tier,
                "download_url": spec["download_url"],
                "preview_url": spec["preview_url"],
                "local_preview": local_preview,
                "file_name": spec["file_name"],
                "file_size_bytes": fsize,
                "sha256": digest,
                "width": w,
                "height": h,
                "tone": spec["tone"],
                "author": spec["author"],
                "license": spec["license"],
                "license_url": spec["license_url"],
                "source_url": spec["source_url"],
                "attribution": f"{spec['title']} by {spec['author']} ({spec['license']})",
                "cursor_zip_prefix": spec.get("cursor_zip_prefix"),
            }
        )

    catalog = {
        "schema_version": 1,
        "category": "online_catalog",
        "catalog_version": CATALOG_VERSION,
        "published_at_epoch": PUBLISHED_AT_EPOCH,
        "entries": entries,
    }
    (cat_dir / "online_catalog.json").write_text(
        json.dumps(catalog, indent=2, ensure_ascii=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return entries


def write_third_party_md(
    wallpapers: list[dict[str, Any]],
    live_wallpapers: list[dict[str, Any]],
    cursors: list[dict[str, Any]],
    themes: list[dict[str, Any]],
    online: list[dict[str, Any]],
) -> None:
    lines = [
        "# Third-Party Open-Source Assets Attribution",
        "",
        "All bundled starter visual assets live in the external read-only `assets/` directory beside `deskr.exe` (never embedded in the binary). Writable user imports and on-demand catalog downloads are stored separately in `%LOCALAPPDATA%\\deskr\\assets\\` (or `<exe_dir>\\data\\assets\\` in portable mode).",
        "",
        "Full SPDX license texts are preserved in `assets/licenses/` (`CC0-1.0.txt`, `MIT.txt`, `GPL-3.0.txt`).",
        "",
        f"## 1. Cursor Packs (`assets/cursors/`, {len(cursors)} packs)",
        "",
        "- **MIT packs** (`aero_modern_dark`, `aero_modern_light`, `modern_inverted`, `mini_compact`) are permissively licensed.",
        "- **GPL-3.0 packs** (Bibata, Apple Cursor, BreezeX, GoogleDot by `ful1e5`) are distributed strictly as standalone external data packs (mere aggregation alongside `deskr.exe`, never linked into or embedded inside `deskr.exe`), preserving the verbatim upstream `LICENSE`.",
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
            f"## 2. High-Resolution Wallpapers (`assets/wallpapers/`, {len(wallpapers)} assets)",
            "",
            "| ID | Title | Category | Tier | Resolution | License | Source |",
            "|---|---|---|---|---|---|---|",
        ]
    )
    for w in wallpapers:
        lines.append(
            f"| `{w['id']}` | {w['title']} | `{w['category']}` | `{w['quality_tier']}` | `{w['width']}x{w['height']}` | `{w['license']}` | {w['source_url']} |"
        )
    lines.extend(
        [
            "",
            f"## 3. Seamless Live Wallpapers (`assets/live_wallpapers/`, {len(live_wallpapers)} loops)",
            "",
            "| ID | Title | Category | Resolution | Duration | License | Source |",
            "|---|---|---|---|---|---|---|",
        ]
    )
    for lv in live_wallpapers:
        lines.append(
            f"| `{lv['id']}` | {lv['title']} | `{lv['category']}` | `{lv['width']}x{lv['height']}@{lv['fps']}fps` | `{lv['duration_ms'] / 1000:.1f}s` | `{lv['license']}` | {lv['source_url']} |"
        )
    lines.extend(
        [
            "",
            f"## 4. Curated Starter Theme Bundles (`assets/themes/`, {len(themes)} themes)",
            "",
            "| Theme ID | Display Name | Mode | Wallpaper | Cursor Pack | License |",
            "|---|---|---|---|---|---|",
        ]
    )
    for t in themes:
        lines.append(
            f"| `{t['id']}` | {t['name']} | `{t['theme_mode']}` | `{t['wallpaper_id']}` | `{t['cursor_pack_id']}` | `{t['license']}` |"
        )
    lines.extend(
        [
            "",
            f"## 5. On-Demand Online Catalog (`assets/catalog/online_catalog.json`, {len(online)} verified items)",
            "",
            "Every online catalog entry is pre-verified HTTP-200 with computed SHA-256 and streamed on-demand via WinHTTP TLS 1.2/1.3 into `%LOCALAPPDATA%\\deskr\\assets\\`.",
            "",
            "| ID | Kind | Title | Category | Tier | License | SHA-256 (prefix) |",
            "|---|---|---|---|---|---|---|",
        ]
    )
    for o in online:
        lines.append(
            f"| `{o['id']}` | `{o['kind']}` | {o['title']} | `{o['category']}` | `{o['quality_tier']}` | `{o['license']}` | `{o['sha256'][:12]}` |"
        )
    (ASSETS_DIR / "THIRD_PARTY_ASSETS.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def write_pins() -> dict[str, str]:
    pins = {
        "STARTER_WALLPAPER_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "wallpapers" / "manifest.json"),
        "STARTER_CURSOR_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "cursors" / "manifest.json"),
        "STARTER_THEME_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "themes" / "manifest.json"),
        "STARTER_LIVE_WALLPAPER_MANIFEST_SHA256": sha256_file(ASSETS_DIR / "live_wallpapers" / "manifest.json"),
        "STARTER_ONLINE_CATALOG_SHA256": sha256_file(ASSETS_DIR / "catalog" / "online_catalog.json"),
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


def verify_mp4_header(path: Path) -> None:
    with path.open("rb") as f:
        head = f.read(64)
    if len(head) < 12 or head[4:8] != b"ftyp":
        raise ValueError(f"{path}: missing ISO-BMFF MP4 ftyp header")


def verify_all() -> None:
    pins_text = PINS_RS.read_text(encoding="utf-8")
    pin_targets = [
        (ASSETS_DIR / "wallpapers" / "manifest.json", "STARTER_WALLPAPER_MANIFEST_SHA256"),
        (ASSETS_DIR / "cursors" / "manifest.json", "STARTER_CURSOR_MANIFEST_SHA256"),
        (ASSETS_DIR / "themes" / "manifest.json", "STARTER_THEME_MANIFEST_SHA256"),
        (ASSETS_DIR / "live_wallpapers" / "manifest.json", "STARTER_LIVE_WALLPAPER_MANIFEST_SHA256"),
        (ASSETS_DIR / "catalog" / "online_catalog.json", "STARTER_ONLINE_CATALOG_SHA256"),
    ]
    for mpath, const_name in pin_targets:
        actual = sha256_file(mpath)
        m = re.search(rf'pub const {const_name}: &str =\s*\n\s*"([0-9a-fA-F]{{64}})";', pins_text)
        if not m or m.group(1).lower() != actual:
            raise RuntimeError(f"Pin mismatch for {mpath.name}: expected {m.group(1) if m else None}, got {actual}")

    # Verify static wallpapers
    wp_manifest = json.loads((ASSETS_DIR / "wallpapers" / "manifest.json").read_text(encoding="utf-8"))
    for e in wp_manifest["entries"]:
        fp = ASSETS_DIR / "wallpapers" / e["file"]
        tp = ASSETS_DIR / "wallpapers" / e["thumb"]
        assert sha256_file(fp) == e["sha256"], f"wallpaper hash mismatch: {e['id']}"
        assert sha256_file(tp) == e["thumb_sha256"], f"thumb hash mismatch: {e['id']}"
        assert fp.stat().st_size <= MAX_IMAGE_FILE_BYTES
        with Image.open(fp) as im:
            assert im.format == "WEBP" and im.size == (e["width"], e["height"])
            assert im.width <= 8192 and im.height <= 8192 and im.width * im.height <= 64_000_000
        with Image.open(tp) as im:
            assert im.format == "WEBP" and im.size == (480, 270)

    # Verify live wallpapers
    lv_manifest = json.loads((ASSETS_DIR / "live_wallpapers" / "manifest.json").read_text(encoding="utf-8"))
    for e in lv_manifest["entries"]:
        vp = ASSETS_DIR / "live_wallpapers" / e["video_file"]
        pp = ASSETS_DIR / "live_wallpapers" / e["poster"]
        tp = ASSETS_DIR / "live_wallpapers" / e["thumb"]
        verify_mp4_header(vp)
        assert sha256_file(vp) == e["sha256"], f"live video hash mismatch: {e['id']}"
        assert sha256_file(pp) == e["poster_sha256"], f"live poster hash mismatch: {e['id']}"
        assert sha256_file(tp) == e["thumb_sha256"], f"live thumb hash mismatch: {e['id']}"
        assert vp.stat().st_size == e["file_size_bytes"] <= MAX_LIVE_VIDEO_BYTES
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

    # Verify online catalog schema, hashes, previews, and HTTPS allowlist
    oc_manifest = json.loads((ASSETS_DIR / "catalog" / "online_catalog.json").read_text(encoding="utf-8"))
    allowed_hosts = (
        "https://upload.wikimedia.org/",
        "https://images-assets.nasa.gov/",
        "https://github.com/",
        "https://raw.githubusercontent.com/",
        "https://objects.githubusercontent.com/",
    )
    for e in oc_manifest["entries"]:
        assert re.fullmatch(r"[0-9a-f]{64}", e["sha256"]), f"invalid sha256 for {e['id']}"
        assert e["sha256"] != "0" * 64, f"placeholder sha256 for {e['id']}"
        assert e["download_url"].startswith(allowed_hosts), f"untrusted host for {e['id']}"
        assert e["file_size_bytes"] > 0
        if e.get("local_preview"):
            lp = ASSETS_DIR / "catalog" / e["local_preview"]
            assert lp.is_file(), f"missing online preview {lp}"
            with Image.open(lp) as im:
                assert im.format == "WEBP"

    for lic in ["CC0-1.0.txt", "MIT.txt", "GPL-3.0.txt"]:
        assert (ASSETS_DIR / "licenses" / lic).is_file(), f"missing license {lic}"

    total_bytes = sum(p.stat().st_size for p in ASSETS_DIR.rglob("*") if p.is_file())
    print(
        f"[verify] OK: {len(wp_manifest['entries'])} wallpapers, "
        f"{len(lv_manifest['entries'])} live wallpapers, "
        f"{len(cur_manifest['entries'])} cursor packs, "
        f"{len(th_manifest['entries'])} themes, "
        f"{len(oc_manifest['entries'])} online catalog items, "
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
        live_wallpapers = fetch_live_wallpapers()
        cursors = fetch_cursors(gpl)
        themes = build_themes()
        online = build_online_catalog()
        write_third_party_md(wallpapers, live_wallpapers, cursors, themes, online)
    if args.write_pins:
        write_pins()
    if args.verify:
        verify_all()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
