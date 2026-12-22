# Aether Player

**Aether Player** is an ultra-fast, hardware-accelerated media player written in Rust featuring a GPU-native **Liquid Glass** interface (real-time Dual-Kawase backdrop blur, refractive chromatic edge dispersion, directional 1px specular borders, and adaptive ambient accenting).

## Features

- **Hardware-Accelerated Engine (`libmpv2`)**: Zero-blocking actor architecture (`tokio` channels) with `hwdec=auto-safe` (VideoToolbox / NVDEC / VAAPI / D3D11VA), wide codec/container support (MKV, MP4, MOV, WebM, AVI, FLAC, Opus), and network streams (HTTP/S, RTSP, RTMP, HLS `.m3u8`, DASH, YouTube via `yt-dlp`).
- **GPU-Native Liquid Glass UI (`iced` + `wgpu` WGSL)**:
  - Multi-pass Dual-Kawase backdrop blur sampling live video frames.
  - Translucent frosted glass with chromatic dispersion, directional specular inner highlights, and anti-banding film grain.
  - Spring-interpolated auto-hiding floating HUD (2.5s inactivity fade) and adaptive ambient accent color extracted from live video (~2Hz).
  - Frameless window chrome with PiP / Always-on-Top mode.
- **VLC-Class Power Features**:
  - Frame-accurate stepping (`.` / `,`), speed control (`0.25x–4.0x` pitch-corrected), A-B loop, exact timeline scrubbing.
  - 10-band Graphic Equalizer (`lavfi`) with presets (Flat, Cinema, Vocal Boost, Bass, Late Night) + preamp + **200% volume boost** warning.
  - Multi-track audio & subtitle switcher + drag-and-drop external `.srt`/`.ass` loading + audio/subtitle sync delay (`J`/`K`, `G`/`H`).
  - Video adjustments (Brightness, Contrast, Saturation, Gamma, Deinterlace, Aspect Ratio, Rotation) and frame-exact PNG snapshots (`S`).
  - Collapsible Playlist Drawer (search/filter, shuffle, repeat, M3U8 export), Nerd Stats HUD (`I`), SQLite WAL resume history, TOML config, CLI flags, and single-instance IPC.

## Architecture

```text
aether-player/
├── assets/shaders/liquid_glass.wgsl   # Multi-pass Dual-Kawase blur + Liquid Glass WGSL shader
├── crates/
│   ├── aether-core/                   # Domain types, TOML config, SQLite history store
│   ├── aether-engine/                 # Async libmpv2 actor + SW render-context frame bridge
│   ├── aether-ui/                     # iced + wgpu shader viewport, HUD, EQ, playlist & popovers
│   └── aether-app/                    # `aether` CLI binary + single-instance Unix IPC
└── scripts/bundle_macos.py            # Self-contained macOS .app bundler & codesign verifier
```

## Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `Space` | Play / Pause |
| `F` | Toggle Fullscreen |
| `M` | Mute / Unmute |
| `Left` / `Right` | Seek `-5s` / `+5s` |
| `Up` / `Down` | Volume `+5%` / `-5%` |
| `.` / `,` | Frame-step forward / backward |
| `[` / `]` | Decrease / increase speed |
| `J` / `K` | Audio delay `-50ms` / `+50ms` |
| `G` / `H` | Subtitle delay `-50ms` / `+50ms` |
| `Ctrl/Cmd + O` | Open local media file(s) |
| `Ctrl/Cmd + N` | Open network stream URL |
| `P` | Toggle Playlist Drawer |
| `E` | Toggle 10-Band Equalizer |
| `V` | Toggle Video & Subtitle panel |
| `I` | Toggle Codec & Performance HUD |
| `S` | Capture PNG snapshot |

## Building from Source (macOS)

```bash
brew install mpv pkg-config
cargo build --release
```

### Packaging Standalone macOS `.app` (No Homebrew Required at Runtime)

```bash
python3 scripts/bundle_macos.py
open "dist/Aether Player.app"
```

## License

MIT License — see [LICENSE](LICENSE).
