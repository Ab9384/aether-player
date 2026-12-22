#!/usr/bin/env python3
from __future__ import annotations
"""
Packages Aether Player into a 100% standalone macOS .app bundle with all
non-system dynamic libraries bundled inside Contents/Frameworks/, all
install names & rpaths rewritten, a Liquid Glass .icns app icon, Info.plist,
and Apple Silicon ad-hoc code signatures.
"""

import math
import os
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import zlib
from collections import deque
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINARY_SRC = ROOT / "target" / "release" / "aether"
DIST_DIR = ROOT / "dist"
APP_NAME = "Aether Player.app"
APP_DIR = DIST_DIR / APP_NAME
CONTENTS_DIR = APP_DIR / "Contents"
MACOS_DIR = CONTENTS_DIR / "MacOS"
FRAMEWORKS_DIR = CONTENTS_DIR / "Frameworks"
RESOURCES_DIR = CONTENTS_DIR / "Resources"

SEARCH_DIRS = [
    Path("/opt/homebrew/lib"),
    Path("/opt/homebrew/opt/mpv/lib"),
    Path("/opt/homebrew/opt/ffmpeg/lib"),
    Path("/usr/local/lib"),
]


def run(cmd: list[str], check: bool = True) -> str:
    res = subprocess.run(cmd, capture_output=True, text=True)
    if check and res.returncode != 0:
        raise RuntimeError(
            f"Command failed ({res.returncode}): {' '.join(cmd)}\n"
            f"stdout: {res.stdout}\nstderr: {res.stderr}"
        )
    return res.stdout


def is_system_lib(path: str) -> bool:
    return (
        path.startswith("/System/Library/")
        or path.startswith("/usr/lib/")
        or path.startswith("/Library/Apple/")
    )


def get_dylib_deps(macho: Path) -> list[str]:
    out = run(["otool", "-L", str(macho)])
    deps = []
    lines = out.splitlines()[1:]  # skip header
    for line in lines:
        line = line.strip()
        if not line:
            continue
        dep = line.split(" (compatibility version", 1)[0].strip()
        # Skip self ID if present as first entry in dylibs
        if dep:
            deps.append(dep)
    return deps


def get_rpaths(macho: Path) -> list[str]:
    out = run(["otool", "-l", str(macho)])
    rpaths = []
    lines = out.splitlines()
    for i, line in enumerate(lines):
        if "cmd LC_RPATH" in line:
            for j in range(i + 1, min(i + 6, len(lines))):
                if "path " in lines[j]:
                    rp = lines[j].strip().split("path ", 1)[1].split(" (offset", 1)[0].strip()
                    rpaths.append(rp)
                    break
    return rpaths


def resolve_dep(dep: str, referrer_orig_path: Path, referrer_rpaths: list[str]) -> Path | None:
    if dep.startswith("/"):
        p = Path(dep)
        if p.exists():
            return p
        return None

    if dep.startswith("@loader_path/"):
        rel = dep[len("@loader_path/") :]
        cand = referrer_orig_path.parent / rel
        if cand.exists():
            return cand

    if dep.startswith("@executable_path/"):
        rel = dep[len("@executable_path/") :]
        cand = BINARY_SRC.parent / rel
        if cand.exists():
            return cand

    if dep.startswith("@rpath/"):
        rel = dep[len("@rpath/") :]
        for rp in referrer_rpaths:
            if rp.startswith("@loader_path"):
                base = referrer_orig_path.parent / rp[len("@loader_path") :].lstrip("/")
            elif rp.startswith("@executable_path"):
                base = BINARY_SRC.parent / rp[len("@executable_path") :].lstrip("/")
            else:
                base = Path(rp)
            cand = base / rel
            if cand.exists():
                return cand
        for d in SEARCH_DIRS:
            cand = d / rel
            if cand.exists():
                return cand

    # Fallback by basename in known Homebrew library folders
    name = Path(dep).name
    for d in SEARCH_DIRS:
        cand = d / name
        if cand.exists():
            return cand
    return None


def make_writable(path: Path) -> None:
    mode = path.stat().st_mode
    path.chmod(mode | stat.S_IWUSR | stat.S_IRUSR | stat.S_IXUSR)


def write_png_rgba(path: Path, width: int, height: int, pixels: bytes) -> None:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(pixels[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def render_liquid_glass_icon_png(path: Path, size: int = 512) -> None:
    """Renders a macOS squircle Liquid Glass play-triangle app icon."""
    buf = bytearray(size * size * 4)
    cx = cy = (size - 1) * 0.5
    half = size * 0.42
    radius = size * 0.11

    for y in range(size):
        ny = (y - cy) / half
        for x in range(size):
            nx = (x - cx) / half
            # Rounded-square SDF for macOS icon silhouette
            qx = abs(x - cx) - (half - radius)
            qy = abs(y - cy) - (half - radius)
            dist = math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - radius
            alpha = max(0.0, min(1.0, 0.5 - dist * 0.75))
            if alpha <= 0.001:
                continue

            # Rich refractive dark-blue / violet / cyan Liquid Glass gradient
            u = (x / size)
            v = (y / size)
            r = 0.08 + 0.18 * (1.0 - v) + 0.22 * max(0.0, 1.0 - math.hypot(u - 0.28, v - 0.25) * 1.4)
            g = 0.11 + 0.24 * (1.0 - v) + 0.36 * max(0.0, 1.0 - math.hypot(u - 0.32, v - 0.28) * 1.35)
            b = 0.22 + 0.44 * (1.0 - v * 0.6) + 0.45 * max(0.0, 1.0 - math.hypot(u - 0.72, v - 0.72) * 1.3)

            # Top-left specular inner rim
            if -4.5 < dist < 0.5:
                spec = max(0.0, min(1.0, (-nx * 0.7 - ny * 0.7) * 0.5 + 0.5))
                rim = (1.0 - abs(dist + 2.0) / 2.5) * (0.18 + 0.55 * spec)
                r += rim
                g += rim
                b += rim

            # Frosted white play triangle centered slightly right
            px = nx - 0.05
            py = ny
            in_tri = (
                px >= -0.32
                and px <= 0.42
                and abs(py) <= (0.42 - px) * 0.62
            )
            if in_tri:
                sheen = 0.88 + 0.12 * (1.0 - (py + 0.45))
                r = r * 0.15 + sheen * 0.85
                g = g * 0.15 + sheen * 0.88
                b = b * 0.15 + sheen * 0.94

            idx = (y * size + x) * 4
            buf[idx] = int(max(0.0, min(1.0, r)) * 255)
            buf[idx + 1] = int(max(0.0, min(1.0, g)) * 255)
            buf[idx + 2] = int(max(0.0, min(1.0, b)) * 255)
            buf[idx + 3] = int(alpha * 255)

    write_png_rgba(path, size, size, bytes(buf))


def build_icns(dest_icns: Path) -> None:
    """Packs standard PNG chunks (128, 256, 512) into a valid macOS .icns container."""
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        base_png = tmp_path / "icon_512.png"
        render_liquid_glass_icon_png(base_png, 512)
        chunks = bytearray()
        for tag, sz in [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512)]:
            if sz == 512:
                data = base_png.read_bytes()
            else:
                out_png = tmp_path / f"icon_{sz}.png"
                run(["sips", "-z", str(sz), str(sz), str(base_png), "--out", str(out_png)])
                data = out_png.read_bytes()
            chunks.extend(tag)
            chunks.extend(struct.pack(">I", len(data) + 8))
            chunks.extend(data)
        header = b"icns" + struct.pack(">I", len(chunks) + 8)
        dest_icns.write_bytes(header + bytes(chunks))


def write_info_plist(dest: Path) -> None:
    plist = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Aether Player</string>
    <key>CFBundleExecutable</key>
    <string>aether</string>
    <key>CFBundleIconFile</key>
    <string>AetherPlayer.icns</string>
    <key>CFBundleIdentifier</key>
    <string>io.aether.player</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Aether Player</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Media File</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>CFBundleTypeExtensions</key>
            <array>
                <string>mkv</string>
                <string>mp4</string>
                <string>mov</string>
                <string>avi</string>
                <string>webm</string>
                <string>m4v</string>
                <string>flv</string>
                <string>ts</string>
                <string>mp3</string>
                <string>flac</string>
                <string>opus</string>
                <string>ogg</string>
                <string>wav</string>
                <string>m3u</string>
                <string>m3u8</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
"""
    dest.write_text(plist, encoding="utf-8")


def main() -> None:
    if not BINARY_SRC.exists():
        print(f"ERROR: Release binary not found at {BINARY_SRC}", file=sys.stderr)
        sys.exit(1)

    if APP_DIR.exists():
        shutil.rmtree(APP_DIR)
    MACOS_DIR.mkdir(parents=True)
    FRAMEWORKS_DIR.mkdir(parents=True)
    RESOURCES_DIR.mkdir(parents=True)

    main_bin = MACOS_DIR / "aether"
    shutil.copy2(BINARY_SRC, main_bin)
    make_writable(main_bin)

    # Map bundled filename -> original resolved path on disk
    bundled: dict[str, Path] = {}
    # Queue items: (bundled_path, original_path, is_main_binary)
    queue: deque[tuple[Path, Path, bool]] = deque([(main_bin, BINARY_SRC, True)])
    processed: set[Path] = set()

    print("==> Recursively collecting non-system dylibs...")
    while queue:
        curr_bundled, curr_orig, is_main = queue.popleft()
        if curr_bundled in processed:
            continue
        processed.add(curr_bundled)

        rpaths = get_rpaths(curr_orig)
        deps = get_dylib_deps(curr_orig)
        # For dylibs, the first entry from `otool -L` is the library's own install name
        if not is_main and deps:
            deps = deps[1:]

        rewrites: list[tuple[str, str]] = []
        for dep in deps:
            if is_system_lib(dep):
                continue

            resolved = resolve_dep(dep, curr_orig, rpaths)
            if resolved is None:
                raise RuntimeError(
                    f"Unable to resolve dependency '{dep}' referenced by {curr_orig}"
                )

            # Use the referenced basename (e.g. libmpv.2.dylib) so sonames stay exact
            target_name = Path(dep).name
            dest_dylib = FRAMEWORKS_DIR / target_name
            if target_name not in bundled:
                real_src = resolved.resolve()
                shutil.copy2(real_src, dest_dylib)
                make_writable(dest_dylib)
                bundled[target_name] = real_src
                queue.append((dest_dylib, real_src, False))

            new_ref = (
                f"@executable_path/../Frameworks/{target_name}"
                if is_main
                else f"@loader_path/{target_name}"
            )
            if dep != new_ref:
                rewrites.append((dep, new_ref))

        # Remove external rpaths (such as /opt/homebrew/lib)
        for rp in get_rpaths(curr_bundled):
            if not rp.startswith("@"):
                run(["install_name_tool", "-delete_rpath", rp, str(curr_bundled)], check=False)

        # Update own install ID for dylibs
        if not is_main:
            run(["install_name_tool", "-id", f"@loader_path/{curr_bundled.name}", str(curr_bundled)])

        # Apply dependency rewrites
        for old_dep, new_dep in rewrites:
            run(["install_name_tool", "-change", old_dep, new_dep, str(curr_bundled)])

    # Add bundle-local rpath to main executable
    run(["install_name_tool", "-add_rpath", "@executable_path/../Frameworks", str(main_bin)], check=False)

    print(f"==> Bundled {len(bundled)} dynamic libraries into Contents/Frameworks/")

    print("==> Generating Info.plist and Liquid Glass .icns app icon...")
    write_info_plist(CONTENTS_DIR / "Info.plist")
    build_icns(RESOURCES_DIR / "AetherPlayer.icns")

    sign_identity = os.environ.get("CODESIGN_IDENTITY", "-")
    is_dev_id = sign_identity != "-"
    sign_flags = ["--force", "--sign", sign_identity]
    if is_dev_id:
        sign_flags.extend(["--options", "runtime", "--timestamp"])
    else:
        sign_flags.append("--timestamp=none")

    print(f"==> Code signing Frameworks and App bundle with identity: {sign_identity}...")
    for dylib in sorted(FRAMEWORKS_DIR.glob("*.dylib")):
        run(["codesign", *sign_flags, str(dylib)])
    run(["codesign", *sign_flags, str(main_bin)])
    run(["codesign", *sign_flags, str(APP_DIR)])

    print("==> Verifying ZERO Homebrew / external dependencies across entire bundle...")
    all_machos = [main_bin] + sorted(FRAMEWORKS_DIR.glob("*.dylib"))
    violations = []
    for macho in all_machos:
        is_main = macho == main_bin
        deps = get_dylib_deps(macho)
        if not is_main and deps:
            deps = deps[1:]
        for dep in deps:
            if is_system_lib(dep):
                continue
            if dep.startswith("@executable_path/../Frameworks/"):
                expected = FRAMEWORKS_DIR / dep.split("/")[-1]
                if not expected.exists():
                    violations.append(f"{macho.name}: missing bundled lib {dep}")
            elif dep.startswith("@loader_path/"):
                expected = FRAMEWORKS_DIR / dep.split("/")[-1]
                if not expected.exists():
                    violations.append(f"{macho.name}: missing bundled lib {dep}")
            else:
                violations.append(f"{macho.name}: external reference {dep}")
        for rp in get_rpaths(macho):
            if not rp.startswith("@"):
                violations.append(f"{macho.name}: external LC_RPATH {rp}")

    if violations:
        print("VERIFICATION FAILED:", file=sys.stderr)
        for v in violations:
            print(f"  - {v}", file=sys.stderr)
        sys.exit(1)

    print("==> Verification PASSED: 0 external/Homebrew dependencies!")
    print(f"==> Standalone macOS app ready at: {APP_DIR}")


if __name__ == "__main__":
    main()
